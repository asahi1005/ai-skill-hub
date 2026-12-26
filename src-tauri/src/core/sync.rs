use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::PathBuf,
};

use serde::Serialize;
use thiserror::Error;

use crate::{
    domain::skill::{DeploymentState, SkillManifest},
    platform::{InstallationTarget, Platform},
    storage::{
        files::snapshot_entries,
        install_files::{InstallRoot, SkillSlot},
        same_deployed_entries, CatalogError, InstallationError, PackageEntry, SkillCatalog,
    },
};

use super::installation::validate_target_skill;

#[derive(Debug, Error)]
pub(crate) enum SyncError {
    #[error("請選擇至少兩個不同的平台。")]
    InvalidTargets,
    #[error("匯入庫中找不到完整的套件，請先匯入 Skill。")]
    MissingPackage,
    #[error("此 Skill 已封存。請先恢復，再部署。")]
    ArchivedSkill,
    #[error("同步目標已變更，請重新預覽。")]
    TargetChanged,
    #[error("匯入庫中的套件已變更，請重新預覽同步。")]
    PackageChanged,
    #[error(transparent)]
    Catalog(#[from] CatalogError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum SyncStatus {
    Ready,
    Current,
    Disabled,
    Conflict,
    Blocked,
    Installed,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct SyncRow {
    pub platform: Platform,
    pub path: PathBuf,
    pub status: SyncStatus,
    pub detail: Option<String>,
}

pub(crate) struct SyncPlan {
    skill_id: i64,
    manifest: SkillManifest,
    entries: Vec<PackageEntry>,
    pub version: Option<i64>,
    pub rows: Vec<SyncRow>,
}

impl SyncPlan {
    pub(crate) fn name(&self) -> &str {
        &self.manifest.name
    }
}

pub(crate) fn preview_sync(
    catalog: &SkillCatalog,
    skill_id: i64,
    targets: &[InstallationTarget<'_>],
) -> Result<SyncPlan, SyncError> {
    if targets.len() < 2 {
        return Err(SyncError::InvalidTargets);
    }
    preview_deployment(catalog, skill_id, targets)
}

pub(crate) fn preview_deployment(
    catalog: &SkillCatalog,
    skill_id: i64,
    targets: &[InstallationTarget<'_>],
) -> Result<SyncPlan, SyncError> {
    if targets.is_empty()
        || targets
            .iter()
            .map(|target| target.platform)
            .collect::<BTreeSet<_>>()
            .len()
            != targets.len()
    {
        return Err(SyncError::InvalidTargets);
    }
    if catalog.is_archived(skill_id)? {
        return Err(SyncError::ArchivedSkill);
    }
    let (manifest, entries, version) = catalog
        .sync_package(skill_id)?
        .ok_or(SyncError::MissingPackage)?;
    if !entries
        .iter()
        .any(|entry| entry.relative_path == "SKILL.md" && entry.contents.is_some())
    {
        return Err(SyncError::MissingPackage);
    }
    let mut plan = SyncPlan {
        skill_id,
        manifest,
        entries,
        version,
        rows: Vec::new(),
    };
    plan.rows = targets
        .iter()
        .map(|target| inspect(catalog, &plan, target))
        .collect();
    let mut destinations = BTreeMap::new();
    for row in &plan.rows {
        *destinations.entry(row.path.clone()).or_insert(0) += 1;
    }
    for row in &mut plan.rows {
        if destinations[&row.path] > 1 {
            row.status = SyncStatus::Conflict;
            row.detail = Some("所選平台指向同一個資料夾。".into());
        }
    }
    Ok(plan)
}

pub(crate) fn apply_sync(
    catalog: &SkillCatalog,
    plan: &SyncPlan,
    targets: &[InstallationTarget<'_>],
) -> Result<Vec<SyncRow>, SyncError> {
    if targets.len() != plan.rows.len()
        || targets
            .iter()
            .zip(&plan.rows)
            .any(|(target, row)| target.platform != row.platform)
    {
        return Err(SyncError::TargetChanged);
    }
    if plan.rows.iter().any(|row| row.status == SyncStatus::Ready)
        && !catalog
            .sync_package(plan.skill_id)?
            .is_some_and(|(manifest, entries, version)| {
                manifest == plan.manifest && entries == plan.entries && version == plan.version
            })
    {
        return Err(SyncError::PackageChanged);
    }
    Ok(targets
        .iter()
        .zip(&plan.rows)
        .map(|(target, row)| {
            if row.status != SyncStatus::Ready {
                return row.clone();
            }
            let mut current = inspect(catalog, plan, target);
            if current.path != row.path {
                current.status = SyncStatus::Blocked;
                current.detail = Some(SyncError::TargetChanged.to_string());
            }
            if current.status != SyncStatus::Ready {
                return current;
            }
            let install = (|| {
                let root = InstallRoot::open(target.base, target.relative_root)?;
                if root.path.join(&plan.manifest.name) != row.path {
                    return Err(InstallationError::RecoveryRequired(row.path.clone()));
                }
                catalog.install_package(
                    plan.skill_id,
                    &plan.manifest,
                    target.platform.key(),
                    &root,
                    Some(&plan.entries),
                )
            })();
            match install {
                Ok(_) => {
                    let verified = inspect(catalog, plan, target);
                    if verified.status == SyncStatus::Current {
                        current.status = SyncStatus::Installed;
                        current.detail = None;
                    } else {
                        return verified;
                    }
                }
                Err(error) => {
                    current.status = match error {
                        InstallationError::DestinationOccupied(_) => SyncStatus::Conflict,
                        _ => SyncStatus::Blocked,
                    };
                    current.detail = Some(error.to_string());
                }
            }
            current
        })
        .collect())
}

fn inspect(catalog: &SkillCatalog, plan: &SyncPlan, target: &InstallationTarget<'_>) -> SyncRow {
    let name = &plan.manifest.name;
    let mut row = SyncRow {
        platform: target.platform,
        path: target.root().join(name),
        status: SyncStatus::Ready,
        detail: None,
    };
    let result = (|| -> Result<(SyncStatus, Option<String>), InstallationError> {
        validate_target_skill(&plan.manifest, target.platform)?;
        let mut path = target.base.canonicalize()?;
        path.extend(target.relative_root.split('/'));
        row.path = path.join(name);
        let root = match InstallRoot::open_existing(target.base, target.relative_root) {
            Ok(root) => {
                row.path = root.path.join(name);
                Some(root)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let location = row
            .path
            .to_str()
            .ok_or(InstallationError::InvalidLocation)?;
        let platform = target.platform.key();
        let deployed = catalog.deployment(platform, location)?;
        let pending = catalog.pending_installation_at(location)?;
        if deployed.is_some_and(|(id, _)| id != plan.skill_id)
            || pending
                .as_ref()
                .is_some_and(|(id, key)| *id != plan.skill_id || key != platform)
        {
            return Ok((SyncStatus::Conflict, Some("此位置已有其他部署。".into())));
        }
        if matches!(deployed, Some((_, DeploymentState::Disabled))) {
            return Ok((SyncStatus::Disabled, None));
        }
        let occupied = root
            .as_ref()
            .map(|root| root.occupied(name))
            .transpose()?
            .unwrap_or(false);
        if deployed.is_none() && pending.is_none() {
            return Ok(if occupied {
                (
                    SyncStatus::Conflict,
                    Some("此位置已有同名檔案或資料夾。".into()),
                )
            } else {
                (SyncStatus::Ready, None)
            });
        }
        if !occupied {
            return Ok(if pending.is_some() {
                (SyncStatus::Ready, Some("可接續上次中斷的安裝。".into()))
            } else {
                (
                    SyncStatus::Conflict,
                    Some("找不到原本的部署資料夾。".into()),
                )
            });
        }
        let root = root.as_ref().ok_or(InstallationError::InvalidLocation)?;
        let actual = snapshot_entries(&root.open_slot(name, &SkillSlot::Live)?, false)?;
        if !same_deployed_entries(&actual, &plan.entries) {
            return Ok((
                SyncStatus::Conflict,
                Some("現有 Skill 檔案與匯入庫的套件不同。".into()),
            ));
        }
        Ok(if pending.is_some() {
            (SyncStatus::Ready, None)
        } else {
            (SyncStatus::Current, None)
        })
    })();
    match result {
        Ok((status, detail)) => {
            row.status = status;
            row.detail = detail;
        }
        Err(error) => {
            row.status = SyncStatus::Blocked;
            row.detail = Some(error.to_string());
        }
    }
    row
}

#[cfg(test)]
mod tests;
