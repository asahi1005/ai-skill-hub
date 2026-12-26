use std::{io, path::PathBuf};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use super::{
    read_package_entries, same_deployed_entries, write_deployment, CatalogError, InstallationError,
    SkillCatalog,
};
use crate::{
    domain::skill::DeploymentState,
    storage::{
        backup::{snapshot_backup, SkillBackup},
        install_files::{InstallRoot, SkillSlot},
        PackageError,
    },
};

#[derive(Debug, Error)]
pub enum LifecycleError {
    #[error("there is no managed deployment at {0}")]
    MissingDeployment(PathBuf),
    #[error("the requested backup does not belong to this deployment")]
    MissingBackup,
    #[error("the destination is occupied at {0}")]
    Occupied(PathBuf),
    #[error("another Skill operation is pending at {0}; retry that operation first")]
    Pending(PathBuf),
    #[error("the managed folder changed or is missing at {0}")]
    Changed(PathBuf),
    #[error("原本的 Skill 套件已變更。請重新匯入後再解除安裝。")]
    SourceChanged,
    #[error("the Skill operation journal could not be read")]
    InvalidJournal,
    #[error(transparent)]
    Installation(#[from] InstallationError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<rusqlite::Error> for LifecycleError {
    fn from(error: rusqlite::Error) -> Self {
        CatalogError::Sql(error).into()
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum LifecycleAction {
    Disable,
    Enable,
    Uninstall,
    Backup,
    Restore(String),
}

#[derive(Serialize, Deserialize)]
struct Job {
    id: String,
    action: LifecycleAction,
    from: SkillSlot,
    to: SkillSlot,
    identity: Option<String>,
    copy_source: Option<CopySource>,
}

#[derive(Serialize, Deserialize)]
struct CopySource {
    slot: SkillSlot,
    identity: String,
}

enum Plan {
    Ready(Job),
    Complete(Option<String>),
}

struct Deployment {
    state: String,
    parked: Option<String>,
    identity: Option<String>,
    restored_from: Option<String>,
}

struct Target<'a> {
    root: &'a InstallRoot,
    name: &'a str,
    skill_id: i64,
    platform: &'a str,
    path: PathBuf,
}

impl Target<'_> {
    fn location(&self) -> Result<&str, LifecycleError> {
        self.path
            .to_str()
            .ok_or(InstallationError::InvalidLocation.into())
    }

    fn verify(&self, slot: &SkillSlot, expected: Option<&str>) -> Result<String, LifecycleError> {
        let found = self
            .root
            .slot_identity(self.name, slot)?
            .ok_or_else(|| LifecycleError::Changed(self.path.clone()))?;
        if expected.is_some_and(|expected| found != expected) {
            return Err(LifecycleError::Changed(self.path.clone()));
        }
        Ok(found)
    }
}

impl SkillCatalog {
    pub(crate) fn apply_lifecycle(
        &self,
        root: &InstallRoot,
        name: &str,
        skill_id: i64,
        platform: &str,
        action: LifecycleAction,
    ) -> Result<Option<String>, LifecycleError> {
        let target = Target {
            root,
            name,
            skill_id,
            platform,
            path: root.path.join(name),
        };
        let location = target.location()?;
        let mut connection = self.lock()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let pending: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM pending_installations WHERE location = ?1)",
            [location],
            |row| row.get(0),
        )?;
        if pending {
            return Err(LifecycleError::Pending(target.path));
        }
        let job = if let Some(job) = matching_job(&tx, &target, &action)? {
            job
        } else {
            let job = match plan(&tx, &target, action)? {
                Plan::Ready(job) => job,
                Plan::Complete(id) => return Ok(id),
            };
            tx.execute(
                "INSERT INTO pending_skill_moves (location, skill_id, platform, job) VALUES (?1, ?2, ?3, ?4)",
                params![location, skill_id, platform, encode(&job)?],
            )?;
            job
        };
        tx.commit()?;
        continue_job(&mut connection, &target, &job)
    }

    pub(crate) fn backups_at(
        &self,
        location: &str,
        skill_id: i64,
        platform: &str,
    ) -> Result<Vec<SkillBackup>, LifecycleError> {
        let connection = self.lock()?;
        let mut query = connection.prepare(
            "SELECT id, created_at, from_uninstall FROM skill_backups
             WHERE location = ?1 AND skill_id = ?2 AND platform = ?3 ORDER BY rowid DESC",
        )?;
        let rows = query.query_map(params![location, skill_id, platform], |row| {
            Ok(SkillBackup {
                id: row.get(0)?,
                created_at: row.get(1)?,
                from_uninstall: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

pub(super) fn has_pending_move(connection: &Connection, location: &str) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pending_skill_moves WHERE location = ?1)",
        [location],
        |row| row.get(0),
    )
}

fn continue_job(
    connection: &mut Connection,
    target: &Target<'_>,
    original: &Job,
) -> Result<Option<String>, LifecycleError> {
    let location = target.location()?;
    loop {
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some((_, _, mut job)) =
            read_job(&tx, target)?.filter(|(_, _, job)| job.id == original.id)
        else {
            // The row is removed only when its result is recorded. A different
            // request can reserve the location after another caller finishes it.
            return Ok(original.backup_id());
        };
        if job.identity.is_some() {
            let result = finish(&tx, target, &job)?;
            tx.commit()?;
            return Ok(result);
        }
        let (Some(copy), SkillSlot::Stage(stage)) = (&job.copy_source, &job.from) else {
            return Err(LifecycleError::InvalidJournal);
        };
        let entries = snapshot_backup(target.root, target.name, &copy.slot, &copy.identity)?;
        job.identity = Some(target.root.stage(stage, &entries)?);
        tx.execute(
            "UPDATE pending_skill_moves SET job = ?1 WHERE location = ?2",
            params![encode(&job)?, location],
        )?;
        tx.commit()?;
    }
}

fn plan(
    connection: &Connection,
    target: &Target<'_>,
    action: LifecycleAction,
) -> Result<Plan, LifecycleError> {
    let location = target.location()?;
    let deployment = connection
        .query_row(
            "SELECT state, parked_id, directory_id, restored_from FROM deployments
         WHERE location = ?1 AND platform = ?2 AND skill_id = ?3",
            params![location, target.platform, target.skill_id],
            |row| {
                Ok(Deployment {
                    state: row.get(0)?,
                    parked: row.get(1)?,
                    identity: row.get(2)?,
                    restored_from: row.get(3)?,
                })
            },
        )
        .optional()?;
    if let LifecycleAction::Restore(id) = &action {
        let identity: String = connection.query_row(
            "SELECT directory_id FROM skill_backups WHERE id = ?1 AND location = ?2 AND platform = ?3 AND skill_id = ?4",
            params![id, location, target.platform, target.skill_id], |row| row.get(0),
        ).optional()?.ok_or(LifecycleError::MissingBackup)?;
        let slot = SkillSlot::Held(id.clone());
        if let Some(deployment) = deployment {
            if deployment.state == "enabled" && deployment.restored_from.as_ref() == Some(id) {
                let live_id = target.verify(&SkillSlot::Live, deployment.identity.as_deref())?;
                let saved = snapshot_backup(target.root, target.name, &slot, &identity)?;
                let live = snapshot_backup(target.root, target.name, &SkillSlot::Live, &live_id)?;
                if live == saved {
                    return Ok(Plan::Complete(None));
                }
            }
            return Err(LifecycleError::Occupied(target.path.clone()));
        }
        if target.root.occupied(target.name)? {
            return Err(LifecycleError::Occupied(target.path.clone()));
        }
        snapshot_backup(target.root, target.name, &slot, &identity)?;
        return Ok(Plan::Ready(Job::copy(
            action,
            slot,
            identity,
            SkillSlot::Live,
        )));
    }
    let Some(deployment) = deployment else {
        if action == LifecycleAction::Uninstall {
            let id = connection.query_row(
                "SELECT id FROM skill_backups WHERE location = ?1 AND platform = ?2 AND skill_id = ?3
                 AND from_uninstall = 1 ORDER BY rowid DESC LIMIT 1",
                params![location, target.platform, target.skill_id], |row| row.get(0),
            ).optional()?;
            let live = SkillSlot::Live;
            if !target.root.occupied(target.name)? && id.is_some() {
                return Ok(Plan::Complete(id));
            }
            let source_path = target.path.join("SKILL.md");
            let source_matches: bool = connection.query_row(
                "SELECT EXISTS (SELECT 1 FROM skills WHERE id = ?1 AND source_kind = 'local' AND source_location = ?2)
                 AND NOT EXISTS (SELECT 1 FROM deployments WHERE location = ?3)",
                params![target.skill_id, source_path.to_str(), location], |row| row.get(0),
            )?;
            if source_matches {
                let identity = target.verify(&live, None)?;
                let current = snapshot_backup(target.root, target.name, &live, &identity)?;
                let saved = read_package_entries(connection, target.skill_id)?;
                if !same_deployed_entries(&current, &saved) {
                    return Err(LifecycleError::SourceChanged);
                }
                return Ok(Plan::Ready(Job {
                    id: Uuid::new_v4().to_string(),
                    action,
                    from: live,
                    to: SkillSlot::Held(Uuid::new_v4().to_string()),
                    identity: Some(identity),
                    copy_source: None,
                }));
            }
        }
        return Err(LifecycleError::MissingDeployment(target.path.clone()));
    };
    let from = match (deployment.state.as_str(), deployment.parked) {
        ("enabled", None) => SkillSlot::Live,
        ("disabled", Some(id)) => SkillSlot::Held(id),
        _ => return Err(LifecycleError::Changed(target.path.clone())),
    };
    let identity = target.verify(&from, deployment.identity.as_deref())?;
    let new_held = || SkillSlot::Held(Uuid::new_v4().to_string());
    let to = match (&action, &from) {
        (LifecycleAction::Backup, _) => {
            snapshot_backup(target.root, target.name, &from, &identity)?;
            return Ok(Plan::Ready(Job::copy(action, from, identity, new_held())));
        }
        (LifecycleAction::Disable, SkillSlot::Held(_))
        | (LifecycleAction::Enable, SkillSlot::Live) => return Ok(Plan::Complete(None)),
        (LifecycleAction::Enable, _) => {
            if target.root.occupied(target.name)? {
                return Err(LifecycleError::Occupied(target.path.clone()));
            }
            SkillSlot::Live
        }
        (LifecycleAction::Uninstall, _) => {
            // Refuse to archive a package that the restore path could not read.
            snapshot_backup(target.root, target.name, &from, &identity)?;
            new_held()
        }
        (LifecycleAction::Disable, _) => new_held(),
        (LifecycleAction::Restore(_), _) => return Err(LifecycleError::InvalidJournal),
    };
    Ok(Plan::Ready(Job {
        id: Uuid::new_v4().to_string(),
        action,
        from,
        to,
        identity: Some(identity),
        copy_source: None,
    }))
}

fn finish(
    connection: &Connection,
    target: &Target<'_>,
    job: &Job,
) -> Result<Option<String>, LifecycleError> {
    let location = target.location()?;
    let identity = job
        .identity
        .as_deref()
        .ok_or(LifecycleError::InvalidJournal)?;
    let source = target.root.slot_identity(target.name, &job.from)?;
    let destination = target.root.slot_identity(target.name, &job.to)?;
    match (source.as_deref(), destination.as_deref()) {
        (Some(source), None) if source == identity => {
            target.root.move_slot(target.name, &job.from, &job.to)?;
            target.verify(&job.to, Some(identity))?;
        }
        (None, Some(destination)) if destination == identity => {
            target.root.sync_slot_parent(target.name, &job.from)?;
            target.root.sync_slot_parent(target.name, &job.to)?;
        }
        (_, Some(_)) => return Err(LifecycleError::Occupied(target.path.clone())),
        _ => return Err(LifecycleError::Changed(target.path.clone())),
    }
    if let Some(id) = job.backup_id() {
        connection.execute(
            "INSERT INTO skill_backups (id, skill_id, platform, location, directory_id, from_uninstall)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, target.skill_id, target.platform, location, identity, job.action == LifecycleAction::Uninstall],
        )?;
    }
    match &job.action {
        LifecycleAction::Disable | LifecycleAction::Enable | LifecycleAction::Restore(_) => {
            let (state, parked, restored) = match (&job.action, &job.to) {
                (LifecycleAction::Disable, SkillSlot::Held(id)) => {
                    (DeploymentState::Disabled, Some(id), None)
                }
                (LifecycleAction::Enable, SkillSlot::Live) => {
                    (DeploymentState::Enabled, None, None)
                }
                (LifecycleAction::Restore(id), SkillSlot::Live) => {
                    (DeploymentState::Enabled, None, Some(id))
                }
                _ => return Err(LifecycleError::InvalidJournal),
            };
            write_deployment(
                connection,
                target.skill_id,
                target.platform,
                location,
                state,
            )?;
            connection.execute(
                "UPDATE deployments SET directory_id = ?1, parked_id = ?2,
                    restored_from = coalesce(?3, restored_from) WHERE platform = ?4 AND location = ?5",
                params![identity, parked, restored, target.platform, location],
            )?;
        }
        LifecycleAction::Uninstall => {
            connection.execute(
                "DELETE FROM deployments WHERE platform = ?1 AND location = ?2 AND skill_id = ?3",
                params![target.platform, location, target.skill_id],
            )?;
        }
        LifecycleAction::Backup => {}
    }
    if let SkillSlot::Stage(stage) = &job.from {
        target.root.clear_empty_stage(stage)?;
    }
    connection.execute(
        "DELETE FROM pending_skill_moves WHERE location = ?1",
        [location],
    )?;
    Ok(job.backup_id())
}

impl Job {
    fn copy(action: LifecycleAction, source: SkillSlot, identity: String, to: SkillSlot) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            action,
            from: SkillSlot::Stage(InstallRoot::new_stage_name()),
            to,
            identity: None,
            copy_source: Some(CopySource {
                slot: source,
                identity,
            }),
        }
    }

    fn backup_id(&self) -> Option<String> {
        match (&self.action, &self.to) {
            (LifecycleAction::Backup | LifecycleAction::Uninstall, SkillSlot::Held(id)) => {
                Some(id.clone())
            }
            _ => None,
        }
    }
}

fn encode(job: &Job) -> Result<String, LifecycleError> {
    serde_json::to_string(job).map_err(|_| LifecycleError::InvalidJournal)
}

fn matching_job(
    connection: &Connection,
    target: &Target<'_>,
    action: &LifecycleAction,
) -> Result<Option<Job>, LifecycleError> {
    let Some((id, platform, job)) = read_job(connection, target)? else {
        return Ok(None);
    };
    if id != target.skill_id || platform != target.platform || &job.action != action {
        return Err(LifecycleError::Pending(target.path.clone()));
    }
    Ok(Some(job))
}

fn read_job(
    connection: &Connection,
    target: &Target<'_>,
) -> Result<Option<(i64, String, Job)>, LifecycleError> {
    let row = connection
        .query_row(
            "SELECT skill_id, platform, job FROM pending_skill_moves WHERE location = ?1",
            [target.location()?],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    row.map(|(id, platform, json)| {
        let job = serde_json::from_str(&json).map_err(|_| LifecycleError::InvalidJournal)?;
        Ok((id, platform, job))
    })
    .transpose()
}
