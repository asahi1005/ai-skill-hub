use std::path::Path;

use thiserror::Error;

use super::parser::{parse_skill, ParseError};
use crate::{
    domain::skill::SkillSource,
    storage::{files::snapshot, CatalogError, PackageError, SkillCatalog},
};

#[derive(Debug, Error)]
pub enum ImportError {
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error("the Skill folder path cannot be represented as text")]
    InvalidSource,
    #[error("SKILL.md must be UTF-8")]
    InvalidUtf8,
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
}

pub fn import_local_folder(catalog: &SkillCatalog, folder: &Path) -> Result<i64, ImportError> {
    let (root, entries) = snapshot(folder)?;
    let contents = entries
        .iter()
        .find(|entry| entry.relative_path == "SKILL.md")
        .and_then(|entry| entry.contents.as_deref())
        .ok_or(PackageError::MissingManifest)?;
    let folder_name = root
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(ImportError::InvalidSource)?;
    let source = root
        .join("SKILL.md")
        .into_os_string()
        .into_string()
        .map_err(|_| ImportError::InvalidSource)?;
    let text = std::str::from_utf8(contents).map_err(|_| ImportError::InvalidUtf8)?;
    let manifest = parse_skill(text, SkillSource::Local(source), Some(folder_name))?;
    Ok(catalog.save_package(&manifest, &entries)?)
}

#[cfg(test)]
mod tests;
