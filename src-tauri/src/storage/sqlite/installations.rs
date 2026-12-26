use std::{
    io,
    path::{Path, PathBuf},
};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use thiserror::Error;

use crate::{
    domain::skill::{DeploymentState, InvalidManifest, SkillManifest},
    storage::{
        files::snapshot_entries,
        install_files::{InstallRoot, SkillSlot},
        PackageEntry, PackageError,
    },
};

use super::{
    read_package_entries, read_skill, skill_is_archived, write_deployment, CatalogError,
    SkillCatalog,
};

#[derive(Debug, Error)]
pub enum InstallationError {
    #[error("the requested Skill is not in the catalog")]
    MissingSkill,
    #[error("請先從封存清單恢復此 Skill，再部署到平台。")]
    ArchivedSkill,
    #[error(transparent)]
    InvalidManifest(InvalidManifest),
    #[error("the selected platform cannot use this Skill directory name")]
    InvalidName,
    #[error("the selected installation path cannot be represented as text")]
    InvalidLocation,
    #[error("a file, folder, or other installation already occupies {0}")]
    DestinationOccupied(PathBuf),
    #[error("could not verify the staged or published Skill at {0}; its files were preserved")]
    RecoveryRequired(PathBuf),
    #[error("a Skill management operation is pending for {0}; retry it before installing")]
    OperationPending(PathBuf),
    #[error("the imported package changed; preview synchronization again")]
    PackageChanged,
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<rusqlite::Error> for InstallationError {
    fn from(error: rusqlite::Error) -> Self {
        CatalogError::Sql(error).into()
    }
}

struct PendingInstall {
    skill_id: i64,
    platform: String,
    stage_name: String,
    directory_id: Option<String>,
}

impl SkillCatalog {
    pub(crate) fn install_package(
        &self,
        id: i64,
        skill: &SkillManifest,
        platform: &str,
        root: &InstallRoot,
        approved_entries: Option<&[PackageEntry]>,
    ) -> Result<PathBuf, InstallationError> {
        let name = &skill.name;
        let target = root.path.join(name);
        let location = target.to_str().ok_or(InstallationError::InvalidLocation)?;

        // Commit the reservation before making a staging directory and commit
        // its identity before moving it. Both interruption points are retryable.
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if skill_is_archived(&transaction, id)? {
            return Err(InstallationError::ArchivedSkill);
        }
        if let Some(expected) = approved_entries {
            if read_skill(&transaction, id)?.as_ref() != Some(skill)
                || read_package_entries(&transaction, id)? != expected
            {
                return Err(InstallationError::PackageChanged);
            }
        }
        if super::lifecycle::has_pending_move(&transaction, location)? {
            return Err(InstallationError::OperationPending(target));
        }
        if already_installed(&transaction, id, platform, location, root, name)? {
            return Ok(target);
        }
        if let Some(pending) = read_pending(&transaction, location)? {
            pending.check_owner(id, platform, &target)?;
        } else {
            if root.occupied(name)? {
                return Err(InstallationError::DestinationOccupied(target));
            }
            transaction.execute(
                "INSERT INTO pending_installations (location, skill_id, platform, stage_name)
                 VALUES (?1, ?2, ?3, ?4)",
                params![location, id, platform, InstallRoot::new_stage_name()],
            )?;
        }
        transaction.commit()?;

        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if already_installed(&transaction, id, platform, location, root, name)? {
            return Ok(target);
        }
        let pending = read_pending(&transaction, location)?
            .ok_or_else(|| InstallationError::RecoveryRequired(target.clone()))?;
        pending.check_owner(id, platform, &target)?;
        if pending.directory_id.is_none() {
            if root.occupied(name)? {
                return Err(InstallationError::DestinationOccupied(target));
            }
            let directory_id = match approved_entries {
                Some(entries) => root.stage(&pending.stage_name, entries)?,
                None => root.stage(
                    &pending.stage_name,
                    &read_package_entries(&transaction, id)?,
                )?,
            };
            transaction.execute(
                "UPDATE pending_installations SET directory_id = ?1 WHERE location = ?2",
                params![directory_id, location],
            )?;
        }
        transaction.commit()?;

        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if already_installed(&transaction, id, platform, location, root, name)? {
            return Ok(target);
        }
        let pending = read_pending(&transaction, location)?
            .ok_or_else(|| InstallationError::RecoveryRequired(target.clone()))?;
        pending.check_owner(id, platform, &target)?;
        let expected_id = pending
            .directory_id
            .as_deref()
            .ok_or_else(|| InstallationError::RecoveryRequired(target.clone()))?;
        let staged_id = root.staging_identity(&pending.stage_name)?;
        if let Some(expected) = approved_entries {
            let slot = if staged_id.is_some() {
                SkillSlot::Stage(pending.stage_name.clone())
            } else {
                SkillSlot::Live
            };
            let actual = snapshot_entries(&root.open_slot(name, &slot)?, false)?;
            if !same_deployed_entries(&actual, expected) {
                return Err(InstallationError::PackageChanged);
            }
        }
        if root.occupied(name)? {
            // A successful move consumes the staged directory and keeps its file identity.
            if staged_id.is_some()
                || !matches!(root.installed_identity(name), Ok(found) if found == expected_id)
            {
                return Err(InstallationError::DestinationOccupied(target));
            }
        } else {
            if staged_id.as_deref() != Some(expected_id) {
                return Err(InstallationError::RecoveryRequired(target));
            }
            if let Err(error) = root.publish(&pending.stage_name, name) {
                if root.occupied(name)? {
                    return Err(InstallationError::DestinationOccupied(target));
                }
                return Err(error.into());
            }
            if root.installed_identity(name)? != expected_id {
                return Err(InstallationError::RecoveryRequired(target));
            }
        }

        write_deployment(
            &transaction,
            id,
            platform,
            location,
            DeploymentState::Enabled,
        )?;
        transaction.execute(
            "UPDATE deployments SET directory_id = ?1 WHERE platform = ?2 AND location = ?3",
            params![expected_id, platform, location],
        )?;
        root.clear_empty_stage(&pending.stage_name)?;
        transaction.execute(
            "DELETE FROM pending_installations WHERE location = ?1",
            [location],
        )?;
        transaction.commit()?;
        Ok(target)
    }

    pub(crate) fn pending_installation_at(
        &self,
        location: &str,
    ) -> Result<Option<(i64, String)>, CatalogError> {
        let connection = self.lock()?;
        Ok(
            read_pending(&connection, location)?
                .map(|pending| (pending.skill_id, pending.platform)),
        )
    }
}

pub(crate) fn same_deployed_entries(actual: &[PackageEntry], expected: &[PackageEntry]) -> bool {
    actual.len() == expected.len()
        && actual.iter().zip(expected).all(|(actual, expected)| {
            actual.relative_path == expected.relative_path
                && actual.contents == expected.contents
                && (!cfg!(unix) || actual.executable == expected.executable)
        })
}

impl PendingInstall {
    fn check_owner(
        &self,
        skill_id: i64,
        platform: &str,
        target: &Path,
    ) -> Result<(), InstallationError> {
        if self.skill_id != skill_id || self.platform != platform {
            return Err(InstallationError::DestinationOccupied(target.to_owned()));
        }
        Ok(())
    }
}

fn read_pending(
    connection: &Connection,
    location: &str,
) -> rusqlite::Result<Option<PendingInstall>> {
    connection.query_row(
        "SELECT skill_id, platform, stage_name, directory_id FROM pending_installations WHERE location = ?1",
        [location],
        |row| Ok(PendingInstall {
            skill_id: row.get(0)?,
            platform: row.get(1)?,
            stage_name: row.get(2)?,
            directory_id: row.get(3)?,
        }),
    ).optional()
}

fn already_installed(
    connection: &Connection,
    id: i64,
    platform: &str,
    location: &str,
    root: &InstallRoot,
    name: &str,
) -> Result<bool, InstallationError> {
    let existing = connection
        .query_row(
            "SELECT skill_id, platform, state FROM deployments WHERE location = ?1 LIMIT 1",
            [location],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((existing_id, existing_platform, state)) = existing else {
        return Ok(false);
    };
    if existing_id == id && existing_platform == platform && state == "enabled" {
        root.installed_identity(name)
            .map_err(|_| InstallationError::RecoveryRequired(root.path.join(name)))?;
        return Ok(true);
    }
    Err(InstallationError::DestinationOccupied(root.path.join(name)))
}
