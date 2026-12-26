use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use thiserror::Error;

use crate::domain::skill::{SkillManifest, SkillSource};

use super::{read_package_entries, read_skill, CatalogError, PackageEntry, SkillCatalog};

#[derive(Debug, Error)]
pub(crate) enum VersionError {
    #[error("匯入庫中找不到這個 Skill。")]
    MissingSkill,
    #[error("找不到這個 Skill 的指定版本。")]
    MissingVersion,
    #[error("選用版本已變更，請重新查看版本或檢查更新。")]
    Changed,
    #[error("目前只支援編輯從本機匯入的套件。")]
    NotLocal,
    #[error(transparent)]
    Catalog(#[from] CatalogError),
}

impl From<rusqlite::Error> for VersionError {
    fn from(error: rusqlite::Error) -> Self {
        CatalogError::Sql(error).into()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VersionHistory {
    active_id: Option<i64>,
    versions: Vec<VersionSummary>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VersionSummary {
    id: i64,
    commit: Option<String>,
    created_at: i64,
    file_count: u32,
}

#[derive(PartialEq, Eq)]
pub(crate) struct UpdateBasis {
    pub manifest: SkillManifest,
    pub active: Option<i64>,
    pub commit: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct EditorSnapshot {
    active: i64,
    source: String,
}

impl SkillCatalog {
    pub(crate) fn editor_snapshot(&self, id: i64) -> Result<EditorSnapshot, VersionError> {
        let connection = self.lock()?;
        let (version, source): (i64, Vec<u8>) = connection.query_row(
            "SELECT version.id, entry.contents FROM skills
             JOIN skill_package_versions version ON version.id = skills.active_version_id AND version.skill_id = skills.id
             JOIN skill_version_entries entry ON entry.version_id = version.id
             WHERE skills.id = ?1 AND skills.source_kind = 'local' AND entry.relative_path = 'SKILL.md' AND entry.contents IS NOT NULL",
            [id], |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional()?.ok_or(VersionError::MissingVersion)?;
        let source = String::from_utf8(source)
            .map_err(|_| CatalogError::InvalidStoredValue("manifest encoding"))?;
        Ok(EditorSnapshot {
            active: version,
            source,
        })
    }

    pub(crate) fn save_manifest_edit(
        &self,
        id: i64,
        expected: &UpdateBasis,
        manifest: &SkillManifest,
        source: &str,
    ) -> Result<(), VersionError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !matches!(expected.manifest.source, SkillSource::Local(_)) {
            return Err(VersionError::NotLocal);
        }
        if expected.active.is_none() {
            return Err(VersionError::MissingVersion);
        }
        confirm_basis(&tx, id, expected, manifest)?;
        let mut entries = read_package_entries(&tx, id)?;
        let entry = entries
            .iter_mut()
            .find(|entry| entry.relative_path == "SKILL.md" && entry.contents.is_some())
            .ok_or(VersionError::MissingVersion)?;
        entry.contents = Some(source.as_bytes().to_vec());
        record_version(&tx, id, manifest, &entries, None)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn versions(&self, id: i64) -> Result<VersionHistory, VersionError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction()?;
        let active_id = active_version(&tx, id)?;
        let versions = {
            let mut query = tx.prepare(
                "SELECT version.id, version.commit_sha, version.created_at,
                 (SELECT count(*) FROM skill_version_entries WHERE version_id = version.id AND contents IS NOT NULL)
                 FROM skill_package_versions AS version WHERE version.skill_id = ?1 ORDER BY version.id DESC",
            )?;
            let rows = query.query_map([id], |row| {
                Ok(VersionSummary {
                    id: row.get(0)?,
                    commit: row.get(1)?,
                    created_at: row.get(2)?,
                    file_count: row.get(3)?,
                })
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        tx.commit()?;
        Ok(VersionHistory {
            active_id,
            versions,
        })
    }

    pub(crate) fn version_report_context(
        &self,
        id: i64,
        version: i64,
    ) -> Result<(Option<String>, Option<i64>), VersionError> {
        self.lock()?.query_row(
            "SELECT shown.commit_sha, (SELECT MAX(previous.id) FROM skill_package_versions previous
               WHERE previous.skill_id = shown.skill_id AND previous.id < shown.id)
             FROM skill_package_versions shown WHERE shown.skill_id = ?1 AND shown.id = ?2",
            params![id, version],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional()?.ok_or(VersionError::MissingVersion)
    }

    pub(crate) fn version_entries(
        &self,
        id: i64,
        version: i64,
    ) -> Result<Vec<PackageEntry>, VersionError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM skill_package_versions WHERE skill_id = ?1 AND id = ?2)",
            params![id, version],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(VersionError::MissingVersion);
        }
        let entries = {
            let mut query = tx.prepare(
                "SELECT relative_path, contents, executable FROM skill_version_entries
                 WHERE version_id = ?1 ORDER BY relative_path",
            )?;
            let rows = query.query_map([version], |row| {
                Ok(PackageEntry {
                    relative_path: row.get(0)?,
                    contents: row.get(1)?,
                    executable: row.get(2)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        tx.commit()?;
        Ok(entries)
    }

    pub(crate) fn update_basis(&self, id: i64) -> Result<UpdateBasis, VersionError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction()?;
        let basis = basis(&tx, id)?;
        tx.commit()?;
        Ok(basis)
    }

    pub(crate) fn save_checked_update(
        &self,
        id: i64,
        expected: &UpdateBasis,
        manifest: &SkillManifest,
        entries: &[PackageEntry],
        commit: &str,
    ) -> Result<(), VersionError> {
        manifest.validate().map_err(CatalogError::from)?;
        let mut connection = self.lock()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        confirm_basis(&tx, id, expected, manifest)?;
        record_version(&tx, id, manifest, entries, Some(commit))?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn select_version(
        &self,
        id: i64,
        expected: Option<i64>,
        version: i64,
    ) -> Result<(), VersionError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let active = active_version(&tx, id)?;
        if active == Some(version) {
            return Ok(());
        }
        if active != expected {
            return Err(VersionError::Changed);
        }
        let belongs: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM skill_package_versions WHERE id = ?1 AND skill_id = ?2)",
            params![version, id],
            |row| row.get(0),
        )?;
        if !belongs {
            return Err(VersionError::MissingVersion);
        }
        select_current(&tx, id, version)?;
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn record_version(
    connection: &Connection,
    id: i64,
    manifest: &SkillManifest,
    entries: &[PackageEntry],
    commit: Option<&str>,
) -> Result<(), CatalogError> {
    let repeated: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM skill_package_versions AS version
         JOIN skills ON skills.active_version_id = version.id
         WHERE skills.id = ?1 AND version.name = ?2 AND version.description = ?3
         AND version.compatibility IS ?4 AND version.commit_sha IS ?5)",
        params![
            id,
            manifest.name,
            manifest.description,
            manifest.compatibility,
            commit
        ],
        |row| row.get(0),
    )?;
    if repeated && read_package_entries(connection, id)? == entries {
        return Ok(());
    }
    let version = connection.query_row(
        "INSERT INTO skill_package_versions (skill_id, name, description, compatibility, commit_sha)
         VALUES (?1, ?2, ?3, ?4, ?5) RETURNING id",
        params![id, manifest.name, manifest.description, manifest.compatibility, commit], |row| row.get(0),
    )?;
    {
        let mut insert = connection.prepare(
            "INSERT INTO skill_version_entries (version_id, relative_path, contents, executable) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for entry in entries {
            insert.execute(params![
                version,
                entry.relative_path,
                entry.contents,
                entry.executable
            ])?;
        }
    }
    Ok(select_current(connection, id, version)?)
}

fn select_current(connection: &Connection, id: i64, version: i64) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE skills SET active_version_id = ?1, (name, description, compatibility) =
             (SELECT name, description, compatibility FROM skill_package_versions WHERE id = ?1)
         WHERE id = ?2",
        params![version, id],
    )?;
    connection.execute(
        "DELETE FROM skill_package_entries WHERE skill_id = ?1",
        [id],
    )?;
    connection.execute(
        "INSERT INTO skill_package_entries (skill_id, relative_path, contents, executable)
         SELECT ?1, relative_path, contents, executable FROM skill_version_entries WHERE version_id = ?2",
        params![id, version],
    )?;
    connection.execute(
        "DELETE FROM skill_package_github_origins WHERE skill_id = ?1",
        [id],
    )?;
    connection.execute(
        "INSERT INTO skill_package_github_origins (skill_id, commit_sha)
         SELECT ?1, commit_sha FROM skill_package_versions WHERE id = ?2 AND commit_sha IS NOT NULL",
        params![id, version],
    )?;
    Ok(())
}

fn active_version(connection: &Connection, id: i64) -> Result<Option<i64>, VersionError> {
    connection
        .query_row(
            "SELECT active_version_id FROM skills WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(VersionError::MissingSkill)
}

fn confirm_basis(
    connection: &Connection,
    id: i64,
    expected: &UpdateBasis,
    manifest: &SkillManifest,
) -> Result<(), VersionError> {
    if &basis(connection, id)? != expected
        || manifest.source != expected.manifest.source
        || manifest.name != expected.manifest.name
    {
        return Err(VersionError::Changed);
    }
    Ok(())
}

fn basis(connection: &Connection, id: i64) -> Result<UpdateBasis, VersionError> {
    let manifest = read_skill(connection, id)?.ok_or(VersionError::MissingSkill)?;
    let active = active_version(connection, id)?;
    let commit = connection
        .query_row(
            "SELECT commit_sha FROM skill_package_github_origins WHERE skill_id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(UpdateBasis {
        manifest,
        active,
        commit,
    })
}
