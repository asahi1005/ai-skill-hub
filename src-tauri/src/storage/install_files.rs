use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    path::{Path, PathBuf},
};

use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::files::{
    is_link, portable_name, PackageEntry, PackageError, MAX_DEPTH, MAX_ENTRIES, MAX_PACKAGE_BYTES,
};
use crate::domain::skill::MAX_MANIFEST_BYTES;

const STAGE_PREFIX: &str = ".skill-hub-install-";
const PAYLOAD: &str = "payload";

/// Journal locations are single components beneath already-opened directories.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum SkillSlot {
    Live,
    Held(String),
    Stage(String),
}

struct LocatedSlot {
    dir: Dir,
    name: String,
    #[cfg(windows)]
    parent: PathBuf,
}

pub(crate) struct InstallRoot {
    pub(crate) path: PathBuf,
    dir: Dir,
    stage_parent: Dir,
    #[cfg(windows)]
    stage_path: PathBuf,
}

impl InstallRoot {
    pub(crate) fn open(base: &Path, relative_root: &str) -> io::Result<Self> {
        Self::open_selected(base, relative_root, true)
    }

    pub(crate) fn open_existing(base: &Path, relative_root: &str) -> io::Result<Self> {
        Self::open_selected(base, relative_root, false)
    }

    fn open_selected(base: &Path, relative_root: &str, create: bool) -> io::Result<Self> {
        let mut path = base.canonicalize()?;
        let mut dir = Dir::open_ambient_dir(&path, ambient_authority())?;
        let (parent, leaf) = relative_root
            .rsplit_once('/')
            .unwrap_or(("", relative_root));
        for name in parent.split('/').filter(|name| !name.is_empty()) {
            dir = selected_directory(&dir, name, create)?;
            path.push(name);
        }
        let stage_parent = dir;
        let dir = selected_directory(&stage_parent, leaf, create)?;
        Ok(Self {
            path: path.join(leaf).canonicalize()?,
            dir,
            stage_parent,
            #[cfg(windows)]
            stage_path: path,
        })
    }

    pub(crate) fn new_stage_name() -> String {
        format!("{STAGE_PREFIX}{}", Uuid::new_v4().simple())
    }

    pub(crate) fn stage(
        &self,
        name: &str,
        entries: &[PackageEntry],
    ) -> Result<String, PackageError> {
        let ordered = validate_entries(entries)?;
        // The journal reserves this unique name before any writes. A retry can
        // discard an incomplete copy within the selected root and start over.
        match self.open_stage(name) {
            Ok(previous) => previous.remove_open_dir_all()?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        self.stage_parent.create_dir(name)?;
        let dir = self.open_stage(name)?;
        dir.create_dir(PAYLOAD)?;
        let payload = open_directory(&dir, Path::new(PAYLOAD))?;
        for (path, entry) in &ordered {
            if let Some(contents) = &entry.contents {
                let mut file =
                    payload.open_with(path, OpenOptions::new().write(true).create_new(true))?;
                file.write_all(contents)?;
                #[cfg(unix)]
                if entry.executable {
                    use cap_std::fs::{Permissions, PermissionsExt};
                    file.set_permissions(Permissions::from_mode(0o700))?;
                }
                file.sync_all()?;
            } else {
                payload.create_dir(path)?;
            }
        }
        for (path, entry) in ordered.iter().rev() {
            if entry.contents.is_none() {
                sync_dir(&open_directory(&payload, Path::new(path))?)?;
            }
        }
        sync_dir(&payload)?;
        sync_dir(&dir)?;
        sync_dir(&self.stage_parent)?;
        Ok(directory_identity(&payload)?)
    }

    fn open_stage(&self, name: &str) -> io::Result<Dir> {
        let suffix = name.strip_prefix(STAGE_PREFIX).ok_or_else(invalid_path)?;
        if suffix.len() != 32 || !suffix.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid_path());
        }
        open_directory(&self.stage_parent, Path::new(name))
    }

    pub(crate) fn staging_identity(&self, name: &str) -> io::Result<Option<String>> {
        let stage = match self.open_stage(name) {
            Ok(stage) => stage,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        match open_directory(&stage, Path::new(PAYLOAD)) {
            Ok(directory) => directory_identity(&directory).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn occupied(&self, name: &str) -> io::Result<bool> {
        match self.dir.symlink_metadata(name) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn installed_identity(&self, name: &str) -> io::Result<String> {
        self.slot_identity(name, &SkillSlot::Live)?
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    pub(crate) fn publish(&self, stage_name: &str, name: &str) -> io::Result<()> {
        self.move_slot(
            name,
            &SkillSlot::Stage(stage_name.to_owned()),
            &SkillSlot::Live,
        )
    }

    pub(crate) fn open_slot(&self, skill: &str, slot: &SkillSlot) -> io::Result<Dir> {
        let location = self.locate(skill, slot)?;
        open_directory(&location.dir, Path::new(&location.name))
    }

    pub(crate) fn slot_identity(
        &self,
        skill: &str,
        slot: &SkillSlot,
    ) -> io::Result<Option<String>> {
        let directory = match self.open_slot(skill, slot) {
            Ok(directory) => directory,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let manifest = directory.symlink_metadata("SKILL.md")?;
        if !manifest.is_file() || is_link(&manifest) {
            return Err(invalid_path());
        }
        directory_identity(&directory).map(Some)
    }

    pub(crate) fn move_slot(
        &self,
        skill: &str,
        from: &SkillSlot,
        to: &SkillSlot,
    ) -> io::Result<()> {
        let source = self.locate(skill, from)?;
        let destination = self.locate(skill, to)?;
        rename_new(&source, &destination)?;
        sync_dir(&source.dir)?;
        sync_dir(&destination.dir)
    }

    pub(crate) fn sync_slot_parent(&self, skill: &str, slot: &SkillSlot) -> io::Result<()> {
        match self.locate(skill, slot) {
            Ok(location) => sync_dir(&location.dir),
            Err(error)
                if matches!(slot, SkillSlot::Stage(_))
                    && error.kind() == io::ErrorKind::NotFound =>
            {
                sync_dir(&self.stage_parent)
            }
            Err(error) => Err(error),
        }
    }

    fn locate(&self, skill: &str, slot: &SkillSlot) -> io::Result<LocatedSlot> {
        match slot {
            SkillSlot::Live if portable_name(skill) => Ok(LocatedSlot {
                name: skill.to_owned(),
                dir: self.dir.try_clone()?,
                #[cfg(windows)]
                parent: self.path.clone(),
            }),
            SkillSlot::Held(id) => {
                let uuid = Uuid::parse_str(id).map_err(|_| invalid_path())?;
                Ok(LocatedSlot {
                    name: format!(".skill-hub-held-{}", uuid.simple()),
                    dir: self.stage_parent.try_clone()?,
                    #[cfg(windows)]
                    parent: self.stage_path.clone(),
                })
            }
            SkillSlot::Stage(stage) => Ok(LocatedSlot {
                name: PAYLOAD.to_owned(),
                dir: self.open_stage(stage)?,
                #[cfg(windows)]
                parent: self.stage_path.join(stage),
            }),
            SkillSlot::Live => Err(invalid_path()),
        }
    }

    pub(crate) fn clear_empty_stage(&self, name: &str) -> io::Result<()> {
        let stage = match self.open_stage(name) {
            Ok(stage) => stage,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return sync_dir(&self.dir);
            }
            Err(error) => return Err(error),
        };
        sync_dir(&stage)?;
        stage.remove_open_dir()?;
        sync_dir(&self.stage_parent)?;
        sync_dir(&self.dir)
    }
}

fn invalid_path() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "expected a regular Skill directory without links",
    )
}

fn open_directory(dir: &Dir, path: &Path) -> io::Result<Dir> {
    let metadata = dir.symlink_metadata(path)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(invalid_path());
    }
    let parent = dir.try_clone()?.into_std_file();
    let opened = cap_primitives::fs::open_dir_nofollow(&parent, path)?;
    let opened = Dir::from_std_file(opened);
    if is_link(&opened.dir_metadata()?) {
        return Err(invalid_path());
    }
    Ok(opened)
}

fn selected_directory(parent: &Dir, name: &str, create: bool) -> io::Result<Dir> {
    if create {
        match parent.create_dir(name) {
            Ok(()) => sync_dir(parent)?,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    open_directory(parent, Path::new(name))
}

pub(crate) fn validate_entries(
    entries: &[PackageEntry],
) -> Result<BTreeMap<&str, &PackageEntry>, PackageError> {
    if entries.len() > MAX_ENTRIES {
        return Err(PackageError::TooManyEntries);
    }
    let mut remaining = MAX_PACKAGE_BYTES;
    let mut ordered = BTreeMap::new();
    let mut folded = BTreeSet::new();
    for entry in entries {
        let path = entry.relative_path.as_str();
        if path.split('/').count() > MAX_DEPTH {
            return Err(PackageError::TooManyEntries);
        }
        if path
            .split('/')
            .any(|part| !portable_name(part) || part.eq_ignore_ascii_case(".git"))
        {
            return Err(PackageError::InvalidPath(path.to_owned()));
        }
        if !folded.insert(path.to_lowercase()) {
            return Err(PackageError::DuplicatePath(path.to_owned()));
        }
        if let Some(contents) = &entry.contents {
            if path == "SKILL.md" && contents.len() > MAX_MANIFEST_BYTES {
                return Err(PackageError::TooLarge);
            }
            remaining = remaining
                .checked_sub(contents.len())
                .ok_or(PackageError::TooLarge)?;
        }
        ordered.insert(path, entry);
    }
    if !ordered
        .get("SKILL.md")
        .is_some_and(|entry| entry.contents.is_some())
    {
        return Err(PackageError::MissingManifest);
    }
    for path in ordered.keys() {
        if let Some((parent, _)) = path.rsplit_once('/') {
            if !ordered
                .get(parent)
                .is_some_and(|entry| entry.contents.is_none())
            {
                return Err(PackageError::InvalidPath((*path).to_owned()));
            }
        }
    }
    Ok(ordered)
}

#[cfg(unix)]
pub(super) fn directory_identity(dir: &Dir) -> io::Result<String> {
    use cap_std::fs::MetadataExt;
    let metadata = dir.dir_metadata()?;
    Ok(format!("{:016x}:{:016x}", metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
pub(super) fn directory_identity(dir: &Dir) -> io::Result<String> {
    use std::{mem::MaybeUninit, os::windows::io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let mut info = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // The handle stays open for the call and the OS initializes `info` on success.
    let success = unsafe { GetFileInformationByHandle(dir.as_raw_handle(), info.as_mut_ptr()) };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    let info = unsafe { info.assume_init() };
    Ok(format!(
        "{:08x}:{:08x}{:08x}",
        info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
    ))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn sync_dir(dir: &Dir) -> io::Result<()> {
    use rustix::fs::{fsync, openat, Mode, OFlags};
    let fd = openat(dir, ".", OFlags::RDONLY | OFlags::DIRECTORY, Mode::empty())?;
    Ok(fsync(fd)?)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn sync_dir(_dir: &Dir) -> io::Result<()> {
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_new(from: &LocatedSlot, to: &LocatedSlot) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags};
    Ok(renameat_with(
        &from.dir,
        from.name.as_str(),
        &to.dir,
        to.name.as_str(),
        RenameFlags::NOREPLACE,
    )?)
}

#[cfg(windows)]
fn rename_new(from: &LocatedSlot, to: &LocatedSlot) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};

    let current_source = Dir::open_ambient_dir(&from.parent, ambient_authority())?;
    let current_target = Dir::open_ambient_dir(&to.parent, ambient_authority())?;
    if directory_identity(&from.dir)? != directory_identity(&current_source)?
        || directory_identity(&to.dir)? != directory_identity(&current_target)?
    {
        return Err(invalid_path());
    }
    let wide = |path: PathBuf| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let source = wide(from.parent.join(&from.name));
    let target = wide(to.parent.join(&to.name));
    // Both paths are NUL-terminated and remain alive for the call. Omitting
    // MOVEFILE_REPLACE_EXISTING makes the OS reject an occupied destination.
    let success = unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), MOVEFILE_WRITE_THROUGH) };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn rename_new(_from: &LocatedSlot, _to: &LocatedSlot) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "exclusive Skill directory moves are unavailable",
    ))
}
