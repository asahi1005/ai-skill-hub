use thiserror::Error;

use crate::{
    domain::skill::SkillSource,
    storage::{SkillCatalog, VersionError, VersionHistory},
};

use super::parser::{parse_skill, ParseError};

#[derive(Debug, Error)]
pub(crate) enum EditError {
    #[error(transparent)]
    Version(#[from] VersionError),
    #[error(transparent)]
    Parse(#[from] ParseError),
}

pub(crate) fn edit_local_manifest(
    catalog: &SkillCatalog,
    id: i64,
    expected: i64,
    source: &str,
) -> Result<(), EditError> {
    let basis = catalog.update_basis(id)?;
    if !matches!(basis.manifest.source, SkillSource::Local(_)) {
        return Err(VersionError::NotLocal.into());
    }
    if basis.active != Some(expected) {
        return Err(VersionError::Changed.into());
    }
    let manifest = parse_skill(
        source,
        basis.manifest.source.clone(),
        Some(&basis.manifest.name),
    )?;
    catalog.save_manifest_edit(id, &basis, &manifest, source)?;
    Ok(())
}

/// Switch the imported package to a saved revision after the user reviews its history.
pub(crate) fn rollback(
    catalog: &SkillCatalog,
    id: i64,
    active: Option<i64>,
    version: i64,
) -> Result<VersionHistory, VersionError> {
    catalog.select_version(id, active, version)?;
    catalog.versions(id)
}

#[cfg(test)]
mod tests;
