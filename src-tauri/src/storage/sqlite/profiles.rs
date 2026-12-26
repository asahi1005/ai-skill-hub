use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::platform::{Platform, Scope};

use super::{CatalogError, SkillCatalog};

const LAST_APPLIED: &str = "last_applied_profile";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProfileSelection {
    pub skill_ids: Vec<i64>,
    pub platforms: Vec<Platform>,
    pub scope: Scope,
    pub workspace: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct Profile {
    pub id: i64,
    pub revision: u32,
    pub name: String,
    pub selection: ProfileSelection,
}

#[derive(Debug, Error)]
pub(crate) enum ProfileError {
    #[error("請輸入 1 至 64 個字元的情境名稱。")]
    InvalidName,
    #[error("請選擇 Skill、平台和有效的工作區。")]
    InvalidSelection,
    #[error("此情境名稱已存在。")]
    NameTaken,
    #[error("選取的 Skill 已不存在於匯入庫。")]
    UnknownSkill,
    #[error("找不到此情境。")]
    Missing,
    #[error("情境已變更，請重新讀取或預覽。")]
    Changed,
    #[error(transparent)]
    Catalog(#[from] CatalogError),
}

impl From<rusqlite::Error> for ProfileError {
    fn from(error: rusqlite::Error) -> Self {
        CatalogError::Sql(error).into()
    }
}

impl SkillCatalog {
    pub(crate) fn profiles(&self) -> Result<Vec<Profile>, ProfileError> {
        let connection = self.lock()?;
        let mut query = connection.prepare(
            "SELECT id, revision, name, selection FROM skill_profiles ORDER BY name, id",
        )?;
        let rows = query.query_map([], profile_row)?;
        rows.map(|row| decode(row?)).collect()
    }

    pub(crate) fn profile(&self, id: i64) -> Result<Profile, ProfileError> {
        let connection = self.lock()?;
        read_profile(&connection, id)
    }

    pub(crate) fn store_profile(
        &self,
        existing: Option<(i64, u32)>,
        name: &str,
        settings: &ProfileSelection,
    ) -> Result<Profile, ProfileError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((id, revision)) = existing {
            if read_profile(&tx, id)?.revision != revision {
                return Err(ProfileError::Changed);
            }
        }
        let duplicate: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM skill_profiles WHERE name = ?1 AND (?2 IS NULL OR id <> ?2))",
            params![name, existing.map(|(id, _)| id)], |row| row.get(0),
        )?;
        if duplicate {
            return Err(ProfileError::NameTaken);
        }
        for id in &settings.skill_ids {
            let present: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM skills WHERE id = ?1 AND archived = 0)",
                [id],
                |row| row.get(0),
            )?;
            if !present {
                return Err(ProfileError::UnknownSkill);
            }
        }
        let encoded = serde_json::to_string(settings)
            .map_err(|_| CatalogError::InvalidStoredValue("profile selection"))?;
        let id = if let Some((id, revision)) = existing {
            let revision = revision.checked_add(1).ok_or(ProfileError::Changed)?;
            tx.execute(
                "UPDATE skill_profiles SET name = ?1, revision = ?2, selection = ?3 WHERE id = ?4",
                params![name, revision, encoded, id],
            )?;
            // The history marker refers to a successfully applied revision.
            tx.execute(
                "DELETE FROM settings WHERE key = ?1 AND value = ?2",
                params![LAST_APPLIED, id.to_string()],
            )?;
            id
        } else {
            tx.query_row("INSERT INTO skill_profiles (name, revision, selection) VALUES (?1, 1, ?2) RETURNING id", params![name, encoded], |row| row.get(0))?
        };
        let profile = read_profile(&tx, id)?;
        tx.commit()?;
        Ok(profile)
    }

    pub(crate) fn last_profile(&self) -> Result<Option<i64>, ProfileError> {
        self.setting(LAST_APPLIED)?
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| CatalogError::InvalidStoredValue("last applied profile").into())
            })
            .transpose()
    }

    pub(crate) fn record_profile_applied(
        &self,
        id: i64,
        revision: u32,
    ) -> Result<bool, ProfileError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if read_profile(&tx, id)?.revision != revision {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![LAST_APPLIED, id.to_string()],
        )?;
        tx.commit()?;
        Ok(true)
    }
}

type ProfileRow = (i64, u32, String, String);

fn profile_row(row: &Row<'_>) -> rusqlite::Result<ProfileRow> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
}

fn read_profile(connection: &Connection, id: i64) -> Result<Profile, ProfileError> {
    decode(
        connection
            .query_row(
                "SELECT id, revision, name, selection FROM skill_profiles WHERE id = ?1",
                [id],
                profile_row,
            )
            .optional()?
            .ok_or(ProfileError::Missing)?,
    )
}

fn decode((id, revision, name, selection): ProfileRow) -> Result<Profile, ProfileError> {
    let selection = serde_json::from_str(&selection)
        .map_err(|_| CatalogError::InvalidStoredValue("profile selection"))?;
    Ok(Profile {
        id,
        revision,
        name,
        selection,
    })
}
