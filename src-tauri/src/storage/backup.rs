use super::{
    files::{snapshot_entries, PackageEntry, PackageError},
    install_files::{directory_identity, InstallRoot, SkillSlot},
};

/// A restorable copy of a Skill from its original deployment target.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillBackup {
    pub id: String,
    pub created_at: i64,
    pub from_uninstall: bool,
}

pub(crate) fn snapshot_backup(
    root: &InstallRoot,
    skill: &str,
    slot: &SkillSlot,
    identity: &str,
) -> Result<Vec<PackageEntry>, PackageError> {
    let directory = root.open_slot(skill, slot)?;
    if directory_identity(&directory)? != identity {
        return Err(PackageError::InvalidFolder);
    }
    snapshot_entries(&directory, false)
}
