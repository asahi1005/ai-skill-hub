use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use thiserror::Error;

use crate::domain::skill::{DeploymentState, InvalidManifest, SkillManifest, SkillSource};

const SCHEMA_VERSION: i64 = 1;
const INITIAL_SCHEMA: &str = include_str!("../../migrations/0001_initial.sql");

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
        match version {
            0 => {
                migration.execute_batch(INITIAL_SCHEMA)?;
                migration.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            SCHEMA_VERSION => {}
            other => return Err(CatalogError::UnsupportedVersion(other)),
        }
        migration.commit()?;

        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub fn save_skill(&self, skill: &SkillManifest) -> Result<i64, CatalogError> {
        skill.validate()?;
        let (kind, location) = match &skill.source {
            SkillSource::Local(location) => ("local", location),
            SkillSource::GitHub(location) => ("github", location),
        };
        Ok(self.lock()?.query_row(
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
        )?)
    }

    pub fn skill(&self, id: i64) -> Result<Option<SkillManifest>, CatalogError> {
        let entry = self
            .lock()?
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

    pub fn record_deployment(
        &self,
        skill_id: i64,
        platform: &str,
        location: &str,
        state: DeploymentState,
    ) -> Result<(), CatalogError> {
        let state = match state {
            DeploymentState::Enabled => "enabled",
            DeploymentState::Disabled => "disabled",
        };
        let changed = self.lock()?.execute(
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

#[cfg(test)]
mod tests;
