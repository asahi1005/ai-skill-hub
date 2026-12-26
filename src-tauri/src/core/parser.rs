use serde_json::{Map, Value};
use serde_saphyr::{DuplicateKeyPolicy, Options};
use thiserror::Error;

use crate::domain::skill::{InvalidManifest, SkillManifest, SkillSource};

pub use crate::domain::skill::MAX_MANIFEST_BYTES;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("SKILL.md exceeds the 1 MiB limit")]
    TooLarge,
    #[error("SKILL.md needs opening and closing YAML frontmatter markers")]
    MissingFrontmatter,
    #[error("SKILL.md frontmatter must be a valid YAML mapping with unique keys")]
    InvalidFrontmatter,
    #[error("SKILL.md field '{0}' must be text")]
    InvalidField(&'static str),
    #[error(transparent)]
    InvalidManifest(#[from] InvalidManifest),
    #[error("Skill name does not match its directory")]
    DirectoryMismatch,
}

pub fn parse_skill(
    text: &str,
    source: SkillSource,
    directory_name: Option<&str>,
) -> Result<SkillManifest, ParseError> {
    let fields = manifest_fields(text)?;
    let string = |field: &'static str| {
        fields
            .get(field)
            .and_then(Value::as_str)
            .ok_or(ParseError::InvalidField(field))
    };
    let manifest = SkillManifest {
        name: string("name")?.to_owned(),
        description: string("description")?.trim().to_owned(),
        compatibility: fields
            .contains_key("compatibility")
            .then(|| string("compatibility").map(|value| value.trim().to_owned()))
            .transpose()?,
        source,
    };
    manifest.validate()?;
    if directory_name.is_some_and(|name| name != manifest.name) {
        return Err(ParseError::DirectoryMismatch);
    }
    Ok(manifest)
}

pub(crate) fn manifest_fields(text: &str) -> Result<Map<String, Value>, ParseError> {
    manifest_parts(text).map(|(fields, _)| fields)
}

pub(crate) fn manifest_parts(text: &str) -> Result<(Map<String, Value>, &str), ParseError> {
    if text.len() > MAX_MANIFEST_BYTES {
        return Err(ParseError::TooLarge);
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().ok_or(ParseError::MissingFrontmatter)?;
    let marker = |line: &str| line.trim_end_matches(['\n', '\r', '\t', ' ']) == "---";
    if !marker(first) {
        return Err(ParseError::MissingFrontmatter);
    }
    let mut length = 0;
    let closing = loop {
        let line = lines.next().ok_or(ParseError::MissingFrontmatter)?;
        if marker(line) {
            break line;
        }
        length += line.len();
    };
    let mut options = Options::default();
    options.strict_booleans = true;
    options.duplicate_keys = DuplicateKeyPolicy::Error;
    let values: Value =
        serde_saphyr::from_str_with_options(&text[first.len()..first.len() + length], options)
            .map_err(|_| ParseError::InvalidFrontmatter)?;
    match values {
        Value::Object(fields) => Ok((fields, &text[first.len() + length + closing.len()..])),
        _ => Err(ParseError::InvalidFrontmatter),
    }
}
