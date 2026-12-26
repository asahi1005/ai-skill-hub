use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use thiserror::Error;

use crate::{
    domain::skill::valid_skill_name,
    storage::{CatalogError, Organization, OrganizationError, SkillCatalog},
};

#[derive(Debug, Error)]
pub(crate) enum ClassificationError {
    #[error("每個 Skill 最多可有 20 個標籤和 32 個依賴。")]
    TooManyEntries,
    #[error("標籤只能包含 1 至 32 個字元，且不能含逗號或控制字元。")]
    InvalidTag,
    #[error("依賴請使用 Skill 的 name，格式為小寫英數及連字號。")]
    InvalidRequirement,
    #[error(transparent)]
    Storage(#[from] OrganizationError),
}

pub(crate) fn classify(
    catalog: &SkillCatalog,
    id: i64,
    mut data: Organization,
) -> Result<Organization, ClassificationError> {
    if data.tags.len() > 20 || data.requirements.len() > 32 {
        return Err(ClassificationError::TooManyEntries);
    }
    let mut seen = BTreeSet::new();
    data.tags = data
        .tags
        .into_iter()
        .map(|tag| tag.trim().to_owned())
        .filter(|tag| seen.insert(tag.to_lowercase()))
        .collect();
    if data.tags.iter().any(|tag| {
        tag.is_empty()
            || tag.chars().count() > 32
            || tag.chars().any(|c| c.is_control() || c == ',' || c == '，')
    }) {
        return Err(ClassificationError::InvalidTag);
    }
    seen.clear();
    data.requirements = data
        .requirements
        .into_iter()
        .map(|name| name.trim().to_owned())
        .filter(|name| seen.insert(name.clone()))
        .collect();
    if data.requirements.iter().any(|name| !valid_skill_name(name)) {
        return Err(ClassificationError::InvalidRequirement);
    }
    Ok(catalog.save_organization(id, data)?)
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum DependencyKind {
    Missing,
    Ambiguous,
    Cycle,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct DependencyIssue {
    kind: DependencyKind,
    path: Vec<String>,
}

pub(crate) fn check_dependencies(
    catalog: &SkillCatalog,
    id: i64,
) -> Result<Option<Vec<DependencyIssue>>, CatalogError> {
    let skills = catalog.organized_skills()?;
    let Some(start) = skills.iter().position(|row| row.0 == id) else {
        return Ok(None);
    };
    let mut by_name = BTreeMap::<&str, Vec<usize>>::new();
    for (index, (_, name, _)) in skills.iter().enumerate() {
        by_name.entry(name).or_default().push(index);
    }
    let mut issues = Vec::new();
    let mut stack = vec![(start, 0)];
    let mut active = BTreeSet::from([start]);
    let mut checked = BTreeSet::new();
    while let Some((index, next)) = stack.last_mut() {
        let Some(requirement) = skills[*index].2.requirements.get(*next) else {
            active.remove(index);
            checked.insert(*index);
            stack.pop();
            continue;
        };
        *next += 1;
        let kind = match by_name.get(requirement.as_str()).map(Vec::as_slice) {
            None => DependencyKind::Missing,
            Some([dependency]) if active.contains(dependency) => DependencyKind::Cycle,
            Some([dependency]) => {
                if !checked.contains(dependency) {
                    active.insert(*dependency);
                    stack.push((*dependency, 0));
                }
                continue;
            }
            Some(_) => DependencyKind::Ambiguous,
        };
        let path = stack
            .iter()
            .map(|(index, _)| skills[*index].1.clone())
            .chain([requirement.clone()])
            .collect();
        issues.push(DependencyIssue { kind, path });
    }
    Ok(Some(issues))
}

#[cfg(test)]
mod tests;
