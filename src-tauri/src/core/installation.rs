use std::path::PathBuf;

use crate::{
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
    let skill = catalog
        .skill(skill_id)?
        .ok_or(InstallationError::MissingSkill)?;
    skill
        .validate()
        .map_err(InstallationError::InvalidManifest)?;
    if !portable_name(&skill.name)
        || (target.platform == Platform::ClaudeCode
            && matches!(skill.name.as_str(), "synced" | "anthropic-skills"))
    {
        return Err(InstallationError::InvalidName);
    }
    let root = InstallRoot::open(target.base, target.relative_root)?;
    catalog.install_package(skill_id, &skill, target.platform.key(), &root)
}

#[cfg(test)]
mod tests;
