use std::path::Path;

use thiserror::Error;

use super::parser::{parse_skill, ParseError};
use crate::{
    domain::skill::{SkillManifest, SkillSource},
    integrations::github::{fetch_public_skill, GitHubError, GitHubPackage},
    storage::{files::snapshot, CatalogError, PackageEntry, PackageError, SkillCatalog},
};

#[derive(Debug, Error)]
pub enum ImportError {
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error(transparent)]
    GitHub(#[from] GitHubError),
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
    let folder_name = root
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(ImportError::InvalidSource)?;
    let source = root
        .join("SKILL.md")
        .into_os_string()
        .into_string()
        .map_err(|_| ImportError::InvalidSource)?;
    save_imported_package(
        catalog,
        SkillSource::Local(source),
        Some(folder_name),
        &entries,
        None,
    )
}

/// Downloads and saves a public GitHub Skill. Invoke from a blocking worker.
pub fn import_github_skill(catalog: &SkillCatalog, url: &str) -> Result<i64, ImportError> {
    save_github_package(catalog, &fetch_public_skill(url)?)
}

pub(crate) fn save_github_package(
    catalog: &SkillCatalog,
    package: &GitHubPackage,
) -> Result<i64, ImportError> {
    save_imported_package(
        catalog,
        SkillSource::GitHub(package.source_url.clone()),
        package.directory_name.as_deref(),
        &package.entries,
        Some(&package.commit),
    )
}

fn save_imported_package(
    catalog: &SkillCatalog,
    source: SkillSource,
    directory_name: Option<&str>,
    entries: &[PackageEntry],
    github_commit: Option<&str>,
) -> Result<i64, ImportError> {
    let (manifest, _) = parse_package(source, directory_name, entries)?;
    Ok(catalog.save_package(&manifest, entries, github_commit)?)
}

pub(crate) fn parse_package<'a>(
    source: SkillSource,
    directory_name: Option<&str>,
    entries: &'a [PackageEntry],
) -> Result<(SkillManifest, &'a str), ImportError> {
    let contents = entries
        .iter()
        .find(|entry| entry.relative_path == "SKILL.md")
        .and_then(|entry| entry.contents.as_deref())
        .ok_or(PackageError::MissingManifest)?;
    let text = std::str::from_utf8(contents).map_err(|_| ImportError::InvalidUtf8)?;
    let manifest = parse_skill(text, source, directory_name)?;
    Ok((manifest, text))
}

#[cfg(test)]
mod tests;
