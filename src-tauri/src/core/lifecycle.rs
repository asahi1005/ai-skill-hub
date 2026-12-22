use crate::{
    platform::InstallationTarget,
    storage::{install_files::InstallRoot, LifecycleAction, SkillCatalog},
};

use super::installation::selected_skill;

pub use crate::storage::{LifecycleError, SkillBackup};

pub fn set_skill_enabled(
    catalog: &SkillCatalog,
    skill_id: i64,
    target: &InstallationTarget<'_>,
    enabled: bool,
) -> Result<(), LifecycleError> {
    let action = if enabled {
        LifecycleAction::Enable
    } else {
        LifecycleAction::Disable
    };
    apply(catalog, skill_id, target, action)?;
    Ok(())
}

/// Archives the installed files and returns the new backup's ID.
pub fn uninstall_skill(
    catalog: &SkillCatalog,
    skill_id: i64,
    target: &InstallationTarget<'_>,
) -> Result<String, LifecycleError> {
    apply(catalog, skill_id, target, LifecycleAction::Uninstall)?
        .ok_or(LifecycleError::InvalidJournal)
}

pub fn create_skill_backup(
    catalog: &SkillCatalog,
    skill_id: i64,
    target: &InstallationTarget<'_>,
) -> Result<String, LifecycleError> {
    apply(catalog, skill_id, target, LifecycleAction::Backup)?.ok_or(LifecycleError::InvalidJournal)
}

pub fn restore_skill_backup(
    catalog: &SkillCatalog,
    skill_id: i64,
    target: &InstallationTarget<'_>,
    backup_id: &str,
) -> Result<(), LifecycleError> {
    apply(
        catalog,
        skill_id,
        target,
        LifecycleAction::Restore(backup_id.to_owned()),
    )?;
    Ok(())
}

pub fn list_skill_backups(
    catalog: &SkillCatalog,
    skill_id: i64,
    target: &InstallationTarget<'_>,
) -> Result<Vec<SkillBackup>, LifecycleError> {
    let skill = selected_skill(catalog, skill_id, target.platform)?;
    let root = InstallRoot::open_existing(target.base, target.relative_root)?;
    let path = root.path.join(skill.name);
    let location = path
        .to_str()
        .ok_or(crate::storage::InstallationError::InvalidLocation)?;
    catalog.backups_at(location, skill_id, target.platform.key())
}

fn apply(
    catalog: &SkillCatalog,
    skill_id: i64,
    target: &InstallationTarget<'_>,
    action: LifecycleAction,
) -> Result<Option<String>, LifecycleError> {
    let skill = selected_skill(catalog, skill_id, target.platform)?;
    let root = if matches!(action, LifecycleAction::Restore(_)) {
        InstallRoot::open(target.base, target.relative_root)?
    } else {
        InstallRoot::open_existing(target.base, target.relative_root)?
    };
    catalog.apply_lifecycle(&root, &skill.name, skill_id, target.platform.key(), action)
}

#[cfg(test)]
mod tests;
