use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use serde::Serialize;

use crate::{
    platform::{InstallationTarget, Scope},
    storage::{Profile, ProfileError, ProfileSelection, SkillCatalog},
};

use super::sync::{apply_sync, preview_deployment, SyncRow, SyncStatus};

pub(crate) fn save_profile(
    catalog: &SkillCatalog,
    existing: Option<(i64, u32)>,
    name: &str,
    mut selection: ProfileSelection,
) -> Result<Profile, ProfileError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err(ProfileError::InvalidName);
    }
    if selection.skill_ids.is_empty()
        || selection.skill_ids.len() > 32
        || selection.platforms.is_empty()
        || !unique(&selection.skill_ids)
        || !unique(&selection.platforms)
    {
        return Err(ProfileError::InvalidSelection);
    }
    selection.workspace = match selection.scope {
        Scope::User => None,
        Scope::Workspace => {
            let path = selection
                .workspace
                .as_deref()
                .map(str::trim)
                .ok_or(ProfileError::InvalidSelection)?;
            if !Path::new(path).is_absolute() {
                return Err(ProfileError::InvalidSelection);
            }
            Some(path.to_owned())
        }
    };
    catalog.store_profile(existing, name, &selection)
}

fn unique<T: Ord>(items: &[T]) -> bool {
    items.iter().collect::<BTreeSet<_>>().len() == items.len()
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProfileSkill {
    skill_id: i64,
    name: String,
    targets: Vec<SyncRow>,
    issue: Option<String>,
    #[serde(skip)]
    version: Option<i64>,
}

pub(crate) struct ProfilePreview {
    pub profile: Profile,
    pub skills: Vec<ProfileSkill>,
}

pub(crate) fn preview_profile(
    catalog: &SkillCatalog,
    profile: Profile,
    targets: &[InstallationTarget<'_>],
) -> Result<ProfilePreview, ProfileError> {
    if catalog.profile(profile.id)? != profile || !same_platforms(&profile, targets) {
        return Err(ProfileError::Changed);
    }
    let mut skills = Vec::new();
    for id in &profile.selection.skill_ids {
        let skill = match preview_deployment(catalog, *id, targets) {
            Ok(plan) => ProfileSkill {
                skill_id: *id,
                name: plan.name().to_owned(),
                version: plan.version,
                targets: plan.rows,
                issue: None,
            },
            Err(error) => ProfileSkill {
                skill_id: *id,
                name: catalog
                    .skill(*id)?
                    .map(|skill| skill.name)
                    .unwrap_or_else(|| format!("Skill {id}")),
                targets: Vec::new(),
                version: None,
                issue: Some(error.to_string()),
            },
        };
        skills.push(skill);
    }
    let mut paths = BTreeMap::new();
    for row in skills.iter().flat_map(|skill| &skill.targets) {
        *paths.entry(row.path.clone()).or_insert(0) += 1;
    }
    for row in skills.iter_mut().flat_map(|skill| &mut skill.targets) {
        if paths[&row.path] > 1 {
            row.status = SyncStatus::Conflict;
            row.detail = Some("情境中有多個項目指向同一個部署資料夾。".into());
        }
    }
    Ok(ProfilePreview { profile, skills })
}

pub(crate) fn apply_profile(
    catalog: &SkillCatalog,
    preview: &ProfilePreview,
    targets: &[InstallationTarget<'_>],
) -> Result<(Vec<ProfileSkill>, bool), ProfileError> {
    if catalog.profile(preview.profile.id)? != preview.profile
        || !same_platforms(&preview.profile, targets)
    {
        return Err(ProfileError::Changed);
    }
    let mut results = Vec::new();
    for approved in &preview.skills {
        let mut result = approved.clone();
        if approved.issue.is_some() {
            results.push(result);
            continue;
        }
        let apply = (|| {
            let mut latest = preview_deployment(catalog, approved.skill_id, targets)
                .map_err(|error| error.to_string())?;
            if latest.version != approved.version
                || latest
                    .rows
                    .iter()
                    .zip(&approved.targets)
                    .any(|(new, old)| new.path != old.path || new.platform != old.platform)
            {
                return Err("Skill 版本或部署位置已變更，請重新預覽。".to_owned());
            }
            for (current, prior) in latest.rows.iter_mut().zip(&approved.targets) {
                if current.status == SyncStatus::Ready && prior.status != SyncStatus::Ready {
                    current.status = SyncStatus::Blocked;
                    current.detail = Some("安裝資格已變更，請重新預覽。".into());
                }
                if prior.status == SyncStatus::Conflict {
                    *current = prior.clone();
                }
            }
            apply_sync(catalog, &latest, targets).map_err(|error| error.to_string())
        })();
        match apply {
            Ok(rows) => result.targets = rows,
            Err(error) => {
                result.targets.clear();
                result.issue = Some(error);
            }
        }
        results.push(result);
    }
    let complete = results.iter().all(|skill| {
        skill.issue.is_none()
            && !skill.targets.is_empty()
            && skill
                .targets
                .iter()
                .all(|target| matches!(target.status, SyncStatus::Current | SyncStatus::Installed))
    });
    let recorded =
        complete && catalog.record_profile_applied(preview.profile.id, preview.profile.revision)?;
    Ok((results, recorded))
}

fn same_platforms(profile: &Profile, targets: &[InstallationTarget<'_>]) -> bool {
    targets
        .iter()
        .map(|target| target.platform)
        .eq(profile.selection.platforms.iter().copied())
}

#[cfg(test)]
mod tests;
