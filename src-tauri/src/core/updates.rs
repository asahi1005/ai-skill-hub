use thiserror::Error;

use super::import::{parse_package, ImportError};
use crate::{
    domain::skill::{SkillManifest, SkillSource},
    integrations::github::{fetch_public_skill, GitHubError, GitHubPackage},
    security::security_diff::{compare_entries, SecurityDiff},
    storage::{SkillCatalog, UpdateBasis, VersionError},
};

#[derive(Debug, Error)]
pub(crate) enum UpdateError {
    #[error("這項 Skill 使用本機來源。可重新匯入資料夾以保存新版。")]
    LocalSource,
    #[error("GitHub 套件的來源或名稱已變更，請以新 Skill 匯入。")]
    SourceChanged,
    #[error(transparent)]
    Version(#[from] VersionError),
    #[error(transparent)]
    GitHub(#[from] GitHubError),
    #[error(transparent)]
    Import(#[from] ImportError),
}

pub(crate) struct CheckedUpdate {
    pub skill_id: i64,
    pub basis: UpdateBasis,
    pub manifest: SkillManifest,
    pub package: GitHubPackage,
    pub source_text: String,
}

pub(crate) enum CheckOutcome {
    Current(String),
    Available(Box<CheckedUpdate>, SecurityDiff),
}

pub(crate) fn check_update(catalog: &SkillCatalog, id: i64) -> Result<CheckOutcome, UpdateError> {
    check_using(catalog, id, fetch_public_skill)
}

pub(super) fn check_using(
    catalog: &SkillCatalog,
    id: i64,
    fetch: impl FnOnce(&str) -> Result<GitHubPackage, GitHubError>,
) -> Result<CheckOutcome, UpdateError> {
    let basis = catalog.update_basis(id)?;
    let SkillSource::GitHub(url) = &basis.manifest.source else {
        return Err(UpdateError::LocalSource);
    };
    let package = fetch(url)?;
    if package.source_url != *url {
        return Err(UpdateError::SourceChanged);
    }
    let previous = basis
        .active
        .map(|version| catalog.version_entries(id, version))
        .transpose()?
        .unwrap_or_default();
    if basis.commit.as_deref() == Some(package.commit.as_str()) && previous == package.entries {
        return Ok(CheckOutcome::Current(package.commit));
    }
    let (manifest, text) = parse_package(
        SkillSource::GitHub(package.source_url.clone()),
        package.directory_name.as_deref(),
        &package.entries,
    )?;
    if manifest.name != basis.manifest.name {
        return Err(UpdateError::SourceChanged);
    }
    let source_text = text.to_owned();
    let diff = compare_entries(&previous, &package.entries);
    Ok(CheckOutcome::Available(
        Box::new(CheckedUpdate {
            skill_id: id,
            basis,
            manifest,
            package,
            source_text,
        }),
        diff,
    ))
}

pub(crate) fn apply_update(
    catalog: &SkillCatalog,
    update: &CheckedUpdate,
) -> Result<(), UpdateError> {
    catalog.save_checked_update(
        update.skill_id,
        &update.basis,
        &update.manifest,
        &update.package.entries,
        &update.package.commit,
    )?;
    Ok(())
}
