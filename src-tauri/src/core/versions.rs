use crate::storage::{SkillCatalog, VersionError, VersionHistory};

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
