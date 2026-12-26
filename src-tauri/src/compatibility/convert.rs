use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::Serialize;
use serde_json::Value;
use tempfile::NamedTempFile;
use thiserror::Error;
use zip::{result::ZipError, write::SimpleFileOptions, CompressionMethod, ZipWriter};

use crate::{
    core::parser::{manifest_parts, ParseError},
    domain::skill::SkillManifest,
    platform::Platform,
    storage::{
        install_files::validate_entries, CatalogError, PackageEntry, PackageError, SkillCatalog,
    },
};

use super::check::{inspect, plain_tool_list, Issue};

#[derive(Debug, Error)]
pub(crate) enum ConversionError {
    #[error("找不到可轉換的已儲存 Skill 版本。")]
    MissingPackage,
    #[error("匯入庫版本已變更，請重新預覽相容性。")]
    VersionChanged,
    #[error("請先處理會影響目標平台的設定，再匯出套件。")]
    Blocked,
    #[error("請輸入已存在的絕對資料夾路徑。")]
    InvalidDestination,
    #[error("目的資料夾已有同名 ZIP，請選擇另一個資料夾。")]
    Occupied,
    #[error("無法將共同欄位轉換為 YAML。")]
    Serialization,
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error(transparent)]
    Archive(#[from] ZipError),
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityPreview {
    version: i64,
    name: String,
    issues: Vec<Issue>,
    changes: Vec<&'static str>,
    converted_manifest: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompatibilitySummary {
    issues: Vec<Issue>,
    changes: Vec<&'static str>,
    can_export: bool,
}

impl CompatibilityPreview {
    pub(crate) fn into_summary(self) -> CompatibilitySummary {
        CompatibilitySummary {
            issues: self.issues,
            changes: self.changes,
            can_export: self.converted_manifest.is_some(),
        }
    }
}

pub(crate) fn preview(
    catalog: &SkillCatalog,
    skill_id: i64,
    target: Platform,
) -> Result<CompatibilityPreview, ConversionError> {
    let (preview, _) = prepare(catalog, skill_id, target, None)?;
    Ok(preview)
}

pub(crate) fn export(
    catalog: &SkillCatalog,
    skill_id: i64,
    version: i64,
    target: Platform,
    folder: &Path,
) -> Result<PathBuf, ConversionError> {
    let (preview, mut entries) = prepare(catalog, skill_id, target, Some(version))?;
    let converted = preview.converted_manifest.ok_or(ConversionError::Blocked)?;
    let index = manifest_index(&entries)?;
    entries[index].contents = Some(converted.into_bytes());
    write_archive(folder, &preview.name, &entries)
}

fn prepare(
    catalog: &SkillCatalog,
    skill_id: i64,
    target: Platform,
    expected_version: Option<i64>,
) -> Result<(CompatibilityPreview, Vec<PackageEntry>), ConversionError> {
    let (manifest, entries, Some(version)) = catalog
        .sync_package(skill_id)?
        .ok_or(ConversionError::MissingPackage)?
    else {
        return Err(ConversionError::MissingPackage);
    };
    if expected_version.is_some_and(|expected| expected != version) {
        return Err(ConversionError::VersionChanged);
    }
    let preview = preview_snapshot(&manifest, &entries, version, target)?;
    Ok((preview, entries))
}

pub(crate) fn preview_snapshot(
    manifest: &SkillManifest,
    entries: &[PackageEntry],
    version: i64,
    target: Platform,
) -> Result<CompatibilityPreview, ConversionError> {
    let source = entries[manifest_index(entries)?]
        .contents
        .as_deref()
        .unwrap_or_default();
    let text = std::str::from_utf8(source)
        .map_err(|_| CatalogError::InvalidStoredValue("manifest encoding"))?;
    let (mut fields, body) = manifest_parts(text)?;
    let issues = inspect(manifest, &fields, entries, target);
    let mut changes = Vec::new();
    let converted_manifest = if issues.iter().any(|issue| issue.blocks_export) {
        None
    } else {
        if fields.remove("argument-hint").is_some() {
            changes.push("從 YAML 移除 Claude Code 的指令介面提示 argument-hint。");
        }
        if let Some(tools) = fields.get("allowed-tools").and_then(plain_tool_list) {
            fields.insert("allowed-tools".into(), Value::String(tools));
            changes.push("將 allowed-tools 清單轉成共用的空格分隔格式，保留原工具名稱。");
        }
        if changes.is_empty() {
            Some(text.to_owned())
        } else {
            let metadata =
                serde_saphyr::to_string(&fields).map_err(|_| ConversionError::Serialization)?;
            let separator = if metadata.ends_with('\n') { "" } else { "\n" };
            let converted = format!("---\n{metadata}{separator}---\n{body}");
            let (roundtrip, converted_body) = manifest_parts(&converted)?;
            if roundtrip != fields || converted_body != body {
                return Err(ConversionError::Serialization);
            }
            Some(converted)
        }
    };
    Ok(CompatibilityPreview {
        version,
        name: manifest.name.clone(),
        issues,
        changes,
        converted_manifest,
    })
}

fn manifest_index(entries: &[PackageEntry]) -> Result<usize, ConversionError> {
    entries
        .iter()
        .position(|entry| entry.relative_path == "SKILL.md" && entry.contents.is_some())
        .ok_or(ConversionError::MissingPackage)
}

fn write_archive(
    folder: &Path,
    name: &str,
    entries: &[PackageEntry],
) -> Result<PathBuf, ConversionError> {
    if !folder.is_absolute() {
        return Err(ConversionError::InvalidDestination);
    }
    let display_path = folder.join(format!("{name}.zip"));
    let folder = folder.canonicalize().map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            ConversionError::InvalidDestination
        } else {
            err.into()
        }
    })?;
    if !folder.is_dir() {
        return Err(ConversionError::InvalidDestination);
    }
    let ordered = validate_entries(entries)?;
    let destination = folder.join(format!("{name}.zip"));
    let mut temp = NamedTempFile::new_in(folder)?;
    let mut archive = ZipWriter::new(temp.as_file_mut());
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    archive.add_directory(format!("{name}/"), options.unix_permissions(0o755))?;
    for (path, entry) in ordered {
        if let Some(contents) = &entry.contents {
            let mode = if entry.executable { 0o755 } else { 0o644 };
            archive.start_file(format!("{name}/{path}"), options.unix_permissions(mode))?;
            archive.write_all(contents)?;
        } else {
            archive.add_directory(format!("{name}/{path}/"), options.unix_permissions(0o755))?;
        }
    }
    archive.finish()?.sync_all()?;
    temp.persist_noclobber(&destination).map_err(|err| {
        if err.error.kind() == io::ErrorKind::AlreadyExists {
            ConversionError::Occupied
        } else {
            err.error.into()
        }
    })?;
    Ok(display_path)
}

#[cfg(test)]
mod tests;
