use thiserror::Error;

pub const MAX_MANIFEST_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillSource {
    Local(String),
    GitHub(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillManifest {
    pub name: String,
    pub description: String,
    pub compatibility: Option<String>,
    pub source: SkillSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeploymentState {
    Enabled,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum InvalidManifest {
    #[error("Skill name must contain 1–64 lowercase ASCII letters, digits, or single hyphens")]
    Name,
    #[error("Skill description must contain 1–1024 characters")]
    Description,
    #[error("Skill compatibility must contain 1–500 characters when present")]
    Compatibility,
    #[error("Skill source must have a location")]
    Source,
}

impl SkillManifest {
    pub fn validate(&self) -> Result<(), InvalidManifest> {
        if !valid_skill_name(&self.name) {
            return Err(InvalidManifest::Name);
        }
        if !valid_text(&self.description, 1024) {
            return Err(InvalidManifest::Description);
        }
        if self
            .compatibility
            .as_deref()
            .is_some_and(|text| !valid_text(text, 500))
        {
            return Err(InvalidManifest::Compatibility);
        }
        let (SkillSource::Local(location) | SkillSource::GitHub(location)) = &self.source;
        if location.trim().is_empty() {
            return Err(InvalidManifest::Source);
        }
        Ok(())
    }
}

pub(crate) fn valid_skill_name(name: &str) -> bool {
    name.len() <= 64
        && name.split('-').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

fn valid_text(text: &str, limit: usize) -> bool {
    !text.trim().is_empty() && text.encode_utf16().count() <= limit
}
