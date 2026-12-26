use std::{fs, io::Read};

use tempfile::tempdir;
use zip::ZipArchive;

use crate::core::{import::import_local_folder, parser::manifest_fields};

use super::*;

const BODY: &str = "# Fixture instructions\r\nUse the sample input.\r\n";

fn source(directory: &Path, fields: &str) -> PathBuf {
    let skill = directory.join("portable-review");
    fs::create_dir_all(skill.join("assets")).unwrap();
    fs::write(skill.join("assets/data.bin"), [0, 255, 1]).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        format!("---\r\nname: portable-review\r\ndescription: Portability fixture\r\n{fields}---\r\n{BODY}"),
    )
    .unwrap();
    skill
}

#[test]
fn previews_and_exports_the_reviewed_package_without_overwriting_or_switching_versions() {
    let temp = tempdir().unwrap();
    let parent = temp.path();
    let skill = source(parent, "argument-hint: '[file]'\r\nallowed-tools: [Read, Write]\r\nmetadata: { fixture: 'off' }\r\n");
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_local_folder(&catalog, &skill).unwrap();
    let before = catalog.sync_package(id).unwrap();
    let preview = preview(&catalog, id, Platform::ClaudeCode).unwrap();
    assert_eq!(preview.changes.len(), 2);
    let text = preview.converted_manifest.unwrap();
    let fields = manifest_fields(&text).unwrap();
    assert_eq!(fields["allowed-tools"], "Read Write");
    assert_eq!(fields["metadata"]["fixture"], "off");
    assert!(!fields.contains_key("argument-hint"));
    assert!(text.ends_with(BODY));

    let result = export(&catalog, id, preview.version, Platform::ClaudeCode, parent).unwrap();
    assert_eq!(result, parent.join("portable-review.zip"));
    let archive_bytes = fs::read(&result).unwrap();
    let mut archive = ZipArchive::new(fs::File::open(&result).unwrap()).unwrap();
    let mut archived_text = String::new();
    archive
        .by_name("portable-review/SKILL.md")
        .unwrap()
        .read_to_string(&mut archived_text)
        .unwrap();
    assert_eq!(archived_text, text);
    let mut bytes = Vec::new();
    archive
        .by_name("portable-review/assets/data.bin")
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes, [0, 255, 1]);
    drop(archive);
    assert!(matches!(
        export(&catalog, id, preview.version, Platform::ClaudeCode, parent),
        Err(ConversionError::Occupied)
    ));
    assert_eq!(fs::read(&result).unwrap(), archive_bytes);
    assert_eq!(catalog.sync_package(id).unwrap(), before);
    assert!(fs::read_to_string(skill.join("SKILL.md"))
        .unwrap()
        .contains("argument-hint"));

    source(parent, "");
    import_local_folder(&catalog, &skill).unwrap();
    assert!(matches!(
        export(&catalog, id, preview.version, Platform::ClaudeCode, parent),
        Err(ConversionError::VersionChanged)
    ));
}

#[test]
fn reports_platform_requirements_and_preserves_permission_restrictions() {
    let temp = tempdir().unwrap();
    let skill = source(
        temp.path(),
        "allowed-tools: Bash\r\ndisallowed-tools: Write\r\n",
    );
    fs::write(
        skill.join("assets/notes.md"),
        "See .claude/skills/portable-review.",
    )
    .unwrap();
    fs::write(skill.join("requirements.txt"), "example-fixture==1.0\n").unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_local_folder(&catalog, &skill).unwrap();
    let codex = preview(&catalog, id, Platform::Codex).unwrap();
    assert!(codex.converted_manifest.is_none());
    let report = serde_json::to_string(&codex).unwrap();
    assert!(report.contains("allowed-tools"));
    assert!(report.contains("disallowed-tools"));
    assert!(report.contains("requirements.txt"));
    assert!(report.contains(".claude/skills/"));
    assert!(preview(&catalog, id, Platform::ClaudeCode)
        .unwrap()
        .converted_manifest
        .is_none());
    assert!(matches!(
        export(&catalog, id, codex.version, Platform::Codex, temp.path()),
        Err(ConversionError::Blocked)
    ));
    assert!(!temp.path().join("portable-review.zip").exists());
}

#[test]
fn common_skill_can_be_exported_for_gemini_with_its_original_manifest() {
    let temp = tempdir().unwrap();
    let skill = source(temp.path(), "");
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_local_folder(&catalog, &skill).unwrap();
    let preview = preview(&catalog, id, Platform::GeminiCli).unwrap();
    assert_eq!(
        preview.converted_manifest.unwrap(),
        fs::read_to_string(skill.join("SKILL.md")).unwrap()
    );
    assert!(preview.issues.is_empty());
    assert!(matches!(
        export(
            &catalog,
            id,
            preview.version,
            Platform::GeminiCli,
            Path::new("relative")
        ),
        Err(ConversionError::InvalidDestination)
    ));
}
