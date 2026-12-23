use std::path::PathBuf;

use crate::{
    domain::skill::SkillManifest,
    platform::{InstallationTarget, Platform},
    storage::{files::portable_name, install_files::InstallRoot, SkillCatalog},
};

pub use crate::storage::InstallationError;

/// Installs a saved Skill after the caller confirms the selected target.
/// Retrying the same selection also completes an interrupted installation.
pub fn install_skill(
    catalog: &SkillCatalog,
    skill_id: i64,
    target: &InstallationTarget<'_>,
) -> Result<PathBuf, InstallationError> {
    let skill = selected_skill(catalog, skill_id, target.platform)?;
    let root = InstallRoot::open(target.base, target.relative_root)?;
    catalog.install_package(skill_id, &skill, target.platform.key(), &root, None)
}

pub(super) fn selected_skill(
    catalog: &SkillCatalog,
    skill_id: i64,
    platform: Platform,
) -> Result<SkillManifest, InstallationError> {
    let skill = catalog
        .skill(skill_id)?
        .ok_or(InstallationError::MissingSkill)?;
    validate_target_skill(&skill, platform)?;
    Ok(skill)
}

pub(super) fn validate_target_skill(
    skill: &SkillManifest,
    platform: Platform,
) -> Result<(), InstallationError> {
    skill
        .validate()
        .map_err(InstallationError::InvalidManifest)?;
    if !portable_name(&skill.name)
        || (platform == Platform::ClaudeCode
            && matches!(skill.name.as_str(), "synced" | "anthropic-skills"))
    {
        return Err(InstallationError::InvalidName);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
