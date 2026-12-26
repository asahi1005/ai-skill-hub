use std::{fs, path::Path};

use tempfile::tempdir;

use super::*;

fn manifest(path: &Path, name: &str, description: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        format!("---\nname: {name}\ndescription: {description}\n---\n"),
    )
    .unwrap();
}

#[test]
fn detects_additions_edits_and_removals_within_the_selected_folder() {
    let temp = tempdir().unwrap();
    let scope = temp.path().join("selected");
    fs::create_dir(&scope).unwrap();
    let mut watch = FileWatch::start(ScanScope::selected(&scope).unwrap());
    assert!(watch.current().skills.is_empty());
    manifest(
        &temp.path().join("outside/SKILL.md"),
        "outside",
        "Outside scope",
    );
    assert!(watch.refresh().is_none());

    let skill = scope.join("fixture/SKILL.md");
    manifest(&skill, "fixture", "First description");
    assert_eq!(
        watch.refresh().unwrap().skills[0].manifest.description,
        "First description"
    );
    assert!(watch.refresh().is_none());
    manifest(&skill, "fixture", "Edited text");
    assert_eq!(
        watch.refresh().unwrap().skills[0].manifest.description,
        "Edited text"
    );
    fs::remove_file(skill).unwrap();
    assert!(watch.refresh().unwrap().skills.is_empty());
}

#[test]
fn file_monitor_ignores_siblings_and_notices_invalid_manifest_content() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("sample/SKILL.md");
    manifest(&path, "sample", "Sample");
    let mut watch = FileWatch::start(ScanScope::selected(&path).unwrap());
    assert_eq!(watch.current().skills.len(), 1);
    manifest(&temp.path().join("sample/other/SKILL.md"), "other", "Other");
    assert!(watch.refresh().is_none());
    fs::write(&path, "invalid markup").unwrap();
    let report = watch.refresh().unwrap();
    assert!(report.skills.is_empty());
    assert_eq!(report.issues.len(), 1);
    assert!(watch.refresh().is_none());
}
