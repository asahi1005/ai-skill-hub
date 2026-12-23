use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, Metadata},
    io::{self, Read},
    path::{Path, PathBuf},
};

use super::parser::{parse_skill, ParseError, MAX_MANIFEST_BYTES};
use crate::{
    domain::skill::{SkillManifest, SkillSource},
    platform::{SkillOwner, SkillRoot},
};
use thiserror::Error;

#[derive(Debug)]
pub struct FoundSkill {
    pub path: PathBuf,
    pub owners: BTreeSet<SkillOwner>,
    pub manifest: SkillManifest,
    pub source_text: String,
}

#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[error("Skill root must be absolute")]
    RelativeRoot,
    #[error("Skill manifest resolved outside its discovery root")]
    OutsideRoot,
    #[error("Skill path could not be represented as text")]
    InvalidPath,
    #[error("SKILL.md must be UTF-8")]
    InvalidUtf8,
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Parse(#[from] ParseError),
}

#[derive(Debug)]
pub struct DiscoveryIssue {
    pub path: PathBuf,
    pub error: DiscoveryError,
}

#[derive(Debug, Default)]
pub struct DiscoveryReport {
    pub skills: Vec<FoundSkill>,
    pub issues: Vec<DiscoveryIssue>,
}

pub fn discover_skills(roots: &[SkillRoot]) -> DiscoveryReport {
    let mut skills = BTreeMap::new();
    let mut issues = Vec::new();
    for root in roots {
        if let Err(error) = scan_root(root, &mut skills, &mut issues) {
            issues.push(DiscoveryIssue {
                path: root.path.clone(),
                error,
            });
        }
    }
    DiscoveryReport {
        skills: skills.into_values().collect(),
        issues,
    }
}

pub(crate) fn discover_skill_file(path: &Path) -> Result<Option<FoundSkill>, DiscoveryError> {
    if !path.is_absolute() || !path.file_name().is_some_and(|name| name == "SKILL.md") {
        return Err(DiscoveryError::InvalidPath);
    }
    let parent = path.parent().ok_or(DiscoveryError::InvalidPath)?;
    let metadata = fs::symlink_metadata(parent)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(DiscoveryError::InvalidPath);
    }
    let root = parent.canonicalize()?;
    let mut skills = BTreeMap::new();
    scan_manifest(&root.join("SKILL.md"), &root, &BTreeSet::new(), &mut skills)?;
    Ok(skills.into_values().next())
}

fn scan_root(
    root: &SkillRoot,
    skills: &mut BTreeMap<PathBuf, FoundSkill>,
    issues: &mut Vec<DiscoveryIssue>,
) -> Result<(), DiscoveryError> {
    if !root.path.is_absolute() {
        return Err(DiscoveryError::RelativeRoot);
    }
    let Some(metadata) = metadata_if_present(&root.path)? else {
        return Ok(());
    };
    if !metadata.is_dir() || is_link(&metadata) {
        return Ok(());
    }
    let base = root.path.canonicalize()?;
    let mut folders = vec![base.clone()];
    for entry in fs::read_dir(&base)? {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with('.') && entry.file_type()?.is_dir() {
            folders.push(entry.path());
        }
    }
    folders.sort();
    for directory in folders {
        let path = directory.join("SKILL.md");
        if let Err(error) = scan_manifest(&path, &base, &root.owners, skills) {
            issues.push(DiscoveryIssue { path, error });
        }
    }
    Ok(())
}

fn scan_manifest(
    path: &Path,
    root: &Path,
    owners: &BTreeSet<SkillOwner>,
    skills: &mut BTreeMap<PathBuf, FoundSkill>,
) -> Result<(), DiscoveryError> {
    let Some(directory) = path.parent() else {
        return Err(DiscoveryError::InvalidPath);
    };
    let Some(metadata) = metadata_if_present(directory)? else {
        return Ok(());
    };
    if !metadata.is_dir() || is_link(&metadata) {
        return Ok(());
    }
    let Some(metadata) = metadata_if_present(path)? else {
        return Ok(());
    };
    if !metadata.is_file() || is_link(&metadata) {
        return Ok(());
    }

    let actual = path.canonicalize()?;
    if !actual.starts_with(root) {
        return Err(DiscoveryError::OutsideRoot);
    }
    if actual.file_name().and_then(|name| name.to_str()) != Some("SKILL.md") {
        return Ok(());
    }
    if let Some(existing) = skills.get_mut(&actual) {
        existing.owners.extend(owners);
        return Ok(());
    }
    let expected = if directory == root {
        None
    } else {
        Some(
            directory
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or(DiscoveryError::InvalidPath)?,
        )
    };
    let location = actual.to_str().ok_or(DiscoveryError::InvalidPath)?;
    let mut bytes = Vec::new();
    File::open(&actual)?
        .take(MAX_MANIFEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(ParseError::TooLarge.into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| DiscoveryError::InvalidUtf8)?;
    let manifest = parse_skill(text, SkillSource::Local(location.to_owned()), expected)?;
    skills.insert(
        actual.clone(),
        FoundSkill {
            path: actual,
            owners: owners.clone(),
            manifest,
            source_text: text.to_owned(),
        },
    );
    Ok(())
}

fn metadata_if_present(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

#[cfg(test)]
mod tests;
