use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use thiserror::Error;

use crate::domain::skill::{DeploymentState, InvalidManifest, SkillManifest, SkillSource};

use super::files::PackageEntry;

const SCHEMA_VERSION: i64 = 9;
const INITIAL_SCHEMA: &str = include_str!("../../migrations/0001_initial.sql");
const PACKAGE_SCHEMA: &str = include_str!("../../migrations/0002_skill_packages.sql");
const GITHUB_SCHEMA: &str = include_str!("../../migrations/0003_github_provenance.sql");
const INSTALL_SCHEMA: &str = include_str!("../../migrations/0004_pending_installations.sql");
const LIFECYCLE_SCHEMA: &str = include_str!("../../migrations/0005_skill_lifecycle.sql");
const VERSION_SCHEMA: &str = include_str!("../../migrations/0006_package_versions.sql");
const ORGANIZATION_SCHEMA: &str = include_str!("../../migrations/0007_skill_organization.sql");
const PROFILE_SCHEMA: &str = include_str!("../../migrations/0008_skill_profiles.sql");
const ARCHIVE_SCHEMA: &str = include_str!("../../migrations/0009_catalog_archive.sql");

mod installations;
mod lifecycle;
mod organization;
mod profiles;
mod versions;
pub(crate) use installations::same_deployed_entries;
pub use installations::InstallationError;
pub(crate) use lifecycle::LifecycleAction;
pub use lifecycle::LifecycleError;
pub(crate) use organization::{Organization, OrganizationError};
pub(crate) use profiles::{Profile, ProfileError, ProfileSelection};
pub(crate) use versions::{EditorSnapshot, UpdateBasis, VersionError, VersionHistory};

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Manifest(#[from] InvalidManifest),
    #[error("unsupported Skill catalog schema version {0}")]
    UnsupportedVersion(i64),
    #[error("the Skill catalog contains an unknown {0}")]
    InvalidStoredValue(&'static str),
    #[error("the deployment location already belongs to a different skill")]
    DeploymentConflict,
    #[error("the Skill catalog connection is unavailable")]
    Unavailable,
}

pub struct SkillCatalog {
    connection: Mutex<Connection>,
}

impl SkillCatalog {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CatalogError> {
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "foreign_keys", true)?;

        let migration = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version = migration.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if !(0..=SCHEMA_VERSION).contains(&version) {
            return Err(CatalogError::UnsupportedVersion(version));
        }
        if version == 0 {
            migration.execute_batch(INITIAL_SCHEMA)?;
        }
        if version < 2 {
            migration.execute_batch(PACKAGE_SCHEMA)?;
        }
        if version < 3 {
            migration.execute_batch(GITHUB_SCHEMA)?;
        }
        if version < 4 {
            migration.execute_batch(INSTALL_SCHEMA)?;
        }
        if version < 5 {
            migration.execute_batch(LIFECYCLE_SCHEMA)?;
        }
        if version < 6 {
            migration.execute_batch(VERSION_SCHEMA)?;
        }
        if version < 7 {
            migration.execute_batch(ORGANIZATION_SCHEMA)?;
        }
        if version < 8 {
            migration.execute_batch(PROFILE_SCHEMA)?;
        }
        if version < 9 {
            migration.execute_batch(ARCHIVE_SCHEMA)?;
            migration.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        migration.commit()?;

        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub fn save_skill(&self, skill: &SkillManifest) -> Result<i64, CatalogError> {
        skill.validate()?;
        let connection = self.lock()?;
        Ok(upsert_skill(&connection, skill)?)
    }

    pub(crate) fn save_package(
        &self,
        skill: &SkillManifest,
        entries: &[PackageEntry],
        github_commit: Option<&str>,
    ) -> Result<i64, CatalogError> {
        skill.validate()?;
        let mut connection = self.lock()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = upsert_skill(&transaction, skill)?;
        versions::record_version(&transaction, id, skill, entries, github_commit)?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn github_package_commit(&self, id: i64) -> Result<Option<String>, CatalogError> {
        Ok(self
            .lock()?
            .query_row(
                "SELECT commit_sha FROM skill_package_github_origins WHERE skill_id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn package_entries(&self, id: i64) -> Result<Vec<PackageEntry>, CatalogError> {
        let connection = self.lock()?;
        Ok(read_package_entries(&connection, id)?)
    }

    pub fn skill(&self, id: i64) -> Result<Option<SkillManifest>, CatalogError> {
        let connection = self.lock()?;
        read_skill(&connection, id)
    }

    pub(crate) fn sync_package(
        &self,
        id: i64,
    ) -> Result<Option<(SkillManifest, Vec<PackageEntry>, Option<i64>)>, CatalogError> {
        let mut connection = self.lock()?;
        let transaction = connection.transaction()?;
        let Some(manifest) = read_skill(&transaction, id)? else {
            return Ok(None);
        };
        let entries = read_package_entries(&transaction, id)?;
        let version = transaction.query_row(
            "SELECT active_version_id FROM skills WHERE id = ?1",
            [id],
            |row| row.get(0),
        )?;
        transaction.commit()?;
        Ok(Some((manifest, entries, version)))
    }

    pub(crate) fn set_archived(&self, id: i64, archived: bool) -> Result<bool, CatalogError> {
        let connection = self.lock()?;
        Ok(connection.execute(
            "UPDATE skills SET archived = ?2 WHERE id = ?1",
            params![id, archived],
        )? == 1)
    }

    pub(crate) fn is_archived(&self, id: i64) -> Result<bool, CatalogError> {
        let connection = self.lock()?;
        Ok(skill_is_archived(&connection, id)?)
    }

    pub(crate) fn list_skills(
        &self,
        archived: bool,
    ) -> Result<Vec<(i64, SkillManifest)>, CatalogError> {
        let connection = self.lock()?;
        let mut query = connection.prepare(
            "SELECT id, name, description, compatibility, source_kind, source_location
             FROM skills WHERE archived = ?1 ORDER BY name, id",
        )?;
        let mut rows = query.query([archived])?;
        let mut skills = Vec::new();
        while let Some(row) = rows.next()? {
            let kind: String = row.get(4)?;
            let location: String = row.get(5)?;
            skills.push((
                row.get(0)?,
                SkillManifest {
                    name: row.get(1)?,
                    description: row.get(2)?,
                    compatibility: row.get(3)?,
                    source: match kind.as_str() {
                        "local" => SkillSource::Local(location),
                        "github" => SkillSource::GitHub(location),
                        _ => return Err(CatalogError::InvalidStoredValue("source kind")),
                    },
                },
            ));
        }
        Ok(skills)
    }

    pub(crate) fn package_preview(
        &self,
        id: i64,
    ) -> Result<(String, u32, Option<i64>), CatalogError> {
        let connection = self.lock()?;
        let (source, count, version): (Option<Vec<u8>>, u32, Option<i64>) = connection.query_row(
            "SELECT (SELECT contents FROM skill_package_entries WHERE skill_id = ?1 AND relative_path = 'SKILL.md'),
                    (SELECT count(*) FROM skill_package_entries WHERE skill_id = ?1 AND contents IS NOT NULL),
                    active_version_id FROM skills WHERE id = ?1",
            [id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).optional()?.unwrap_or_default();
        let text = String::from_utf8(source.unwrap_or_default())
            .map_err(|_| CatalogError::InvalidStoredValue("manifest encoding"))?;
        Ok((text, count, version))
    }

    pub fn record_deployment(
        &self,
        skill_id: i64,
        platform: &str,
        location: &str,
        state: DeploymentState,
    ) -> Result<(), CatalogError> {
        let connection = self.lock()?;
        write_deployment(&connection, skill_id, platform, location, state)
    }

    pub fn deployment(
        &self,
        platform: &str,
        location: &str,
    ) -> Result<Option<(i64, DeploymentState)>, CatalogError> {
        let entry = self
            .lock()?
            .query_row(
                "SELECT skill_id, state FROM deployments WHERE platform = ?1 AND location = ?2",
                params![platform, location],
                |row| Ok((row.get(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        match entry {
            Some((id, state)) if state == "enabled" => Ok(Some((id, DeploymentState::Enabled))),
            Some((id, state)) if state == "disabled" => Ok(Some((id, DeploymentState::Disabled))),
            Some(_) => Err(CatalogError::InvalidStoredValue("deployment state")),
            None => Ok(None),
        }
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), CatalogError> {
        self.lock()?.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, CatalogError> {
        Ok(self
            .lock()?
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, CatalogError> {
        self.connection
            .lock()
            .map_err(|_| CatalogError::Unavailable)
    }
}

fn skill_is_archived(connection: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(connection
        .query_row("SELECT archived FROM skills WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?
        .unwrap_or(false))
}

fn read_skill(connection: &Connection, id: i64) -> Result<Option<SkillManifest>, CatalogError> {
    let entry = connection
        .query_row(
            "SELECT name, description, compatibility, source_kind, source_location
             FROM skills WHERE id = ?1",
            [id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get::<_, String>(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let Some((name, description, compatibility, kind, location)) = entry else {
        return Ok(None);
    };
    let source = match kind.as_str() {
        "local" => SkillSource::Local(location),
        "github" => SkillSource::GitHub(location),
        _ => return Err(CatalogError::InvalidStoredValue("source kind")),
    };
    Ok(Some(SkillManifest {
        name,
        description,
        compatibility,
        source,
    }))
}

fn read_package_entries(connection: &Connection, id: i64) -> rusqlite::Result<Vec<PackageEntry>> {
    let mut query = connection.prepare(
        "SELECT relative_path, contents, executable FROM skill_package_entries
         WHERE skill_id = ?1 ORDER BY relative_path",
    )?;
    let entries = query.query_map([id], |row| {
        Ok(PackageEntry {
            relative_path: row.get(0)?,
            contents: row.get(1)?,
            executable: row.get(2)?,
        })
    })?;
    entries.collect()
}

fn write_deployment(
    connection: &Connection,
    skill_id: i64,
    platform: &str,
    location: &str,
    state: DeploymentState,
) -> Result<(), CatalogError> {
    let state = match state {
        DeploymentState::Enabled => "enabled",
        DeploymentState::Disabled => "disabled",
    };
    let changed = connection.execute(
        "INSERT INTO deployments (skill_id, platform, location, state) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (platform, location) DO UPDATE SET state = excluded.state
         WHERE deployments.skill_id = excluded.skill_id",
        params![skill_id, platform, location, state],
    )?;
    if changed == 0 {
        Err(CatalogError::DeploymentConflict)
    } else {
        Ok(())
    }
}

fn upsert_skill(connection: &Connection, skill: &SkillManifest) -> rusqlite::Result<i64> {
    let (kind, location) = match &skill.source {
        SkillSource::Local(location) => ("local", location),
        SkillSource::GitHub(location) => ("github", location),
    };
    connection.query_row(
        "INSERT INTO skills (name, description, compatibility, source_kind, source_location)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (source_kind, source_location) DO UPDATE SET
           name = excluded.name, description = excluded.description,
           compatibility = excluded.compatibility
         RETURNING id",
        params![
            skill.name,
            skill.description,
            skill.compatibility,
            kind,
            location
        ],
        |row| row.get(0),
    )
}

#[cfg(test)]
mod tests;
