use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use cap_std::{
    ambient_authority,
    fs::{Dir, Metadata},
};
use thiserror::Error;

use crate::domain::skill::MAX_MANIFEST_BYTES;

pub(crate) const MAX_PACKAGE_BYTES: usize = 32 * 1024 * 1024;
pub(crate) const MAX_ENTRIES: usize = 2048;
pub(crate) const MAX_DEPTH: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub struct PackageEntry {
    pub relative_path: String,
    /// A directory has no contents. An empty file has an empty byte vector.
    pub contents: Option<Vec<u8>>,
    pub executable: bool,
}

#[derive(Debug, Error)]
pub enum PackageError {
    #[error("select an absolute Skill folder path")]
    RelativeFolder,
    #[error("the selected Skill folder is not a regular directory")]
    InvalidFolder,
    #[error("the selected folder must contain a root SKILL.md file")]
    MissingManifest,
    #[error("unsupported or non-portable Skill attachment path: {0}")]
    InvalidPath(String),
    #[error("Skill attachment paths differ only by letter case: {0}")]
    DuplicatePath(String),
    #[error("Skill package exceeds {MAX_ENTRIES} entries or {MAX_DEPTH} directory levels")]
    TooManyEntries,
    #[error("Skill package exceeds 32 MiB or its SKILL.md exceeds 1 MiB")]
    TooLarge,
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub(crate) fn snapshot(folder: &Path) -> Result<(PathBuf, Vec<PackageEntry>), PackageError> {
    if !folder.is_absolute() {
        return Err(PackageError::RelativeFolder);
    }
    let selected = fs::symlink_metadata(folder)?;
    if !selected.is_dir() || selected.file_type().is_symlink() {
        return Err(PackageError::InvalidFolder);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if selected.file_attributes() & 0x400 != 0 {
            return Err(PackageError::InvalidFolder);
        }
    }
    let canonical = folder.canonicalize()?;
    let root = Dir::open_ambient_dir(&canonical, ambient_authority())?;
    Ok((canonical, snapshot_entries(&root, true)?))
}

pub(crate) fn snapshot_entries(
    root: &Dir,
    ignore_git: bool,
) -> Result<Vec<PackageEntry>, PackageError> {
    match root.symlink_metadata("SKILL.md") {
        Ok(metadata) if metadata.is_file() && !is_link(&metadata) => {}
        Ok(_) => return Err(PackageError::MissingManifest),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(PackageError::MissingManifest);
        }
        Err(error) => return Err(error.into()),
    }
    let mut pending = vec![(String::new(), 0)];
    let mut entries = Vec::new();
    let mut names = BTreeSet::new();
    let mut remaining = MAX_PACKAGE_BYTES;

    while let Some((parent, depth)) = pending.pop() {
        let directory = if parent.is_empty() {
            root.entries()?
        } else {
            root.read_dir(&parent)?
        };
        for item in directory {
            let item = item?;
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| PackageError::InvalidPath(parent.clone()))?;
            if name.eq_ignore_ascii_case(".git") {
                if ignore_git {
                    continue;
                }
                return Err(PackageError::InvalidPath(name));
            }
            let relative = if parent.is_empty() {
                name.clone()
            } else {
                format!("{parent}/{name}")
            };
            if !portable_name(&name) {
                return Err(PackageError::InvalidPath(relative));
            }
            if !names.insert(relative.to_lowercase()) {
                return Err(PackageError::DuplicatePath(relative));
            }
            if names.len() > MAX_ENTRIES || depth >= MAX_DEPTH {
                return Err(PackageError::TooManyEntries);
            }

            let metadata = root.symlink_metadata(&relative)?;
            let file_type = metadata.file_type();
            if is_link(&metadata) {
                return Err(PackageError::InvalidPath(relative));
            }
            if file_type.is_dir() {
                pending.push((relative.clone(), depth + 1));
                entries.push(PackageEntry {
                    relative_path: relative,
                    contents: None,
                    executable: false,
                });
                continue;
            }
            if !file_type.is_file() {
                return Err(PackageError::InvalidPath(relative));
            }
            let limit = if relative == "SKILL.md" {
                remaining.min(MAX_MANIFEST_BYTES)
            } else {
                remaining
            };
            if metadata.len() > limit as u64 {
                return Err(PackageError::TooLarge);
            }
            let file = root.open(&relative)?;
            let opened = file.metadata()?;
            if !opened.is_file() {
                return Err(PackageError::InvalidPath(relative));
            }
            let mut contents = Vec::new();
            file.take(limit as u64 + 1).read_to_end(&mut contents)?;
            if contents.len() > limit {
                return Err(PackageError::TooLarge);
            }
            #[cfg(unix)]
            let executable = {
                use cap_std::fs::MetadataExt;
                opened.mode() & 0o111 != 0
            };
            #[cfg(not(unix))]
            let executable = false;
            remaining -= contents.len();
            entries.push(PackageEntry {
                relative_path: relative,
                contents: Some(contents),
                executable,
            });
        }
    }

    entries.sort_unstable_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(entries)
}

pub(crate) fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

pub(crate) fn portable_name(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name
            .chars()
            .any(|ch| ch.is_control() || "<>:\"/\\|?*".contains(ch))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].into_iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}
