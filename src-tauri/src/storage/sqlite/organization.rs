use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{CatalogError, SkillCatalog};

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Organization {
    pub revision: u32,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub requirements: Vec<String>,
}

#[derive(Debug, Error)]
pub(crate) enum OrganizationError {
    #[error("匯入庫中找不到此 Skill。")]
    MissingSkill,
    #[error("分類設定已在其他地方修改，請先重新讀取。")]
    Changed,
    #[error(transparent)]
    Catalog(#[from] CatalogError),
}

impl From<rusqlite::Error> for OrganizationError {
    fn from(error: rusqlite::Error) -> Self {
        CatalogError::Sql(error).into()
    }
}

impl SkillCatalog {
    pub(crate) fn organized_skills(
        &self,
    ) -> Result<Vec<(i64, String, Organization)>, CatalogError> {
        let connection = self.lock()?;
        let mut query = connection.prepare(
            "SELECT skills.id, skills.name, coalesce(revision, 0), coalesce(favorite, 0),
                 coalesce(tags, '[]'), coalesce(requirements, '[]')
             FROM skills LEFT JOIN skill_organization ON skills.id = skill_organization.skill_id
             WHERE skills.archived = 0 ORDER BY skills.id",
        )?;
        let mut rows = query.query([])?;
        let mut output = Vec::new();
        while let Some(row) = rows.next()? {
            let tags: String = row.get(4)?;
            let requirements: String = row.get(5)?;
            output.push((
                row.get(0)?,
                row.get(1)?,
                Organization {
                    revision: row.get(2)?,
                    favorite: row.get(3)?,
                    tags: serde_json::from_str(&tags)
                        .map_err(|_| CatalogError::InvalidStoredValue("Skill tags"))?,
                    requirements: serde_json::from_str(&requirements)
                        .map_err(|_| CatalogError::InvalidStoredValue("Skill requirements"))?,
                },
            ));
        }
        Ok(output)
    }

    pub(crate) fn save_organization(
        &self,
        id: i64,
        mut data: Organization,
    ) -> Result<Organization, OrganizationError> {
        let mut connection = self.lock()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let revision: u32 = tx
            .query_row(
                "SELECT coalesce(revision, 0) FROM skills LEFT JOIN skill_organization
             ON skills.id = skill_organization.skill_id WHERE skills.id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(OrganizationError::MissingSkill)?;
        if data.revision != revision {
            return Err(OrganizationError::Changed);
        }
        data.revision = revision.checked_add(1).ok_or(OrganizationError::Changed)?;
        let tags = serde_json::to_string(&data.tags)
            .map_err(|_| CatalogError::InvalidStoredValue("Skill tags"))?;
        let requirements = serde_json::to_string(&data.requirements)
            .map_err(|_| CatalogError::InvalidStoredValue("Skill requirements"))?;
        tx.execute(
            "INSERT INTO skill_organization (skill_id, favorite, tags, requirements, revision) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(skill_id) DO UPDATE SET favorite = excluded.favorite, tags = excluded.tags,
                 requirements = excluded.requirements, revision = excluded.revision",
            params![id, data.favorite, tags, requirements, data.revision],
        )?;
        tx.commit()?;
        Ok(data)
    }
}
