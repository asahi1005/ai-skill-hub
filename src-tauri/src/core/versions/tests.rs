use std::{fs, path::Path};

use serde_json::Value;
use tempfile::tempdir;

use super::*;
use crate::{
    core::{
        import::{import_local_folder, save_github_package},
        updates::{apply_update, check_using, CheckOutcome, UpdateError},
    },
    integrations::github::GitHubPackage,
    storage::PackageEntry,
};

const URL: &str = "https://github.com/example/skills/tree/main/weekly-digest";

fn active(catalog: &SkillCatalog, skill: i64) -> i64 {
    catalog.update_basis(skill).unwrap().active.unwrap()
}

fn history(catalog: &SkillCatalog, skill: i64) -> Value {
    serde_json::to_value(catalog.versions(skill).unwrap()).unwrap()
}

fn imported_bytes(catalog: &SkillCatalog, skill: i64) -> Vec<u8> {
    catalog
        .package_entries(skill)
        .unwrap()
        .into_iter()
        .find(|entry| entry.relative_path == "data.bin")
        .unwrap()
        .contents
        .unwrap()
}

fn write_local(base: &Path, description: &str, data: &[u8]) -> std::path::PathBuf {
    let root = base.join("weekly-digest");
    fs::create_dir_all(root.join("empty-dir")).unwrap();
    fs::write(
        root.join("SKILL.md"),
        format!("---\nname: weekly-digest\ndescription: {description}\n---\n"),
    )
    .unwrap();
    fs::write(root.join("data.bin"), data).unwrap();
    root
}

fn github(commit: char, bytes: u8) -> GitHubPackage {
    GitHubPackage {
        source_url: URL.into(),
        commit: commit.to_string().repeat(40),
        directory_name: Some("weekly-digest".into()),
        entries: vec![
            PackageEntry {
                relative_path: "SKILL.md".into(),
                contents: Some(
                    b"---\nname: weekly-digest\ndescription: GitHub version\n---\n".to_vec(),
                ),
                executable: false,
            },
            PackageEntry {
                relative_path: "data.bin".into(),
                contents: Some(vec![bytes, 0, 255]),
                executable: true,
            },
        ],
    }
}

#[test]
fn local_reimport_records_changes_and_rollback_restores_manifest_bytes_and_directories() {
    let temp = tempdir().unwrap();
    let database = temp.path().join("catalog.sqlite3");
    let catalog = SkillCatalog::open(&database).unwrap();
    let dir = write_local(temp.path(), "Original version", &[0, 1, 255]);
    let id = import_local_folder(&catalog, &dir).unwrap();
    let first = active(&catalog, id);
    assert_eq!(import_local_folder(&catalog, &dir).unwrap(), id);
    assert_eq!(
        history(&catalog, id)["versions"].as_array().unwrap().len(),
        1
    );

    write_local(temp.path(), "Second version", &[8, 3]);
    fs::remove_dir(dir.join("empty-dir")).unwrap();
    assert_eq!(import_local_folder(&catalog, &dir).unwrap(), id);
    let second = active(&catalog, id);
    assert_ne!(first, second);
    drop(catalog);

    let catalog = SkillCatalog::open(database).unwrap();
    rollback(&catalog, id, Some(second), first).unwrap();
    assert_eq!(
        catalog.skill(id).unwrap().unwrap().description,
        "Original version"
    );
    assert_eq!(imported_bytes(&catalog, id), [0, 1, 255]);
    assert!(catalog
        .package_entries(id)
        .unwrap()
        .iter()
        .any(|entry| entry.relative_path == "empty-dir" && entry.contents.is_none()));
    assert_eq!(history(&catalog, id)["activeId"], first);
    assert_eq!(
        history(&catalog, id)["versions"].as_array().unwrap().len(),
        2
    );
    rollback(&catalog, id, Some(first), second).unwrap();
    assert_eq!(imported_bytes(&catalog, id), [8, 3]);
}

#[test]
fn github_check_is_read_only_and_applies_exact_preview_with_conflict_protection() {
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = save_github_package(&catalog, &github('a', 1)).unwrap();
    let first = active(&catalog, id);
    let unchanged = check_using(&catalog, id, |url| {
        assert_eq!(url, URL);
        Ok(github('a', 1))
    })
    .unwrap();
    assert!(matches!(unchanged, CheckOutcome::Current(commit) if commit == "a".repeat(40)));
    let CheckOutcome::Available(_, mismatch) =
        check_using(&catalog, id, |_| Ok(github('a', 9))).unwrap()
    else {
        panic!("the same commit should not hide a content difference")
    };
    assert_eq!(serde_json::to_value(mismatch).unwrap()["fileCount"], 1);
    let CheckOutcome::Available(stale, _) =
        check_using(&catalog, id, |_| Ok(github('b', 2))).unwrap()
    else {
        panic!("missing update")
    };
    let CheckOutcome::Available(reviewed, diff) =
        check_using(&catalog, id, |_| Ok(github('c', 3))).unwrap()
    else {
        panic!("missing update")
    };
    let diff = serde_json::to_value(diff).unwrap();
    assert_eq!(diff["files"][0]["path"], "data.bin");
    assert_eq!(diff["files"][0]["change"], "modified");
    assert_eq!(diff["findingCount"], 0);
    assert_eq!(imported_bytes(&catalog, id), [1, 0, 255]);
    assert_eq!(
        history(&catalog, id)["versions"].as_array().unwrap().len(),
        1
    );

    apply_update(&catalog, &reviewed).unwrap();
    let latest = active(&catalog, id);
    assert!(matches!(
        apply_update(&catalog, &stale),
        Err(UpdateError::Version(VersionError::Changed))
    ));
    assert_eq!(imported_bytes(&catalog, id), [3, 0, 255]);
    assert_eq!(
        catalog.github_package_commit(id).unwrap(),
        Some("c".repeat(40))
    );
    assert!(catalog
        .package_entries(id)
        .unwrap()
        .iter()
        .any(|entry| entry.relative_path == "data.bin" && entry.executable));

    rollback(&catalog, id, Some(latest), first).unwrap();
    assert_eq!(imported_bytes(&catalog, id), [1, 0, 255]);
    assert_eq!(
        catalog.github_package_commit(id).unwrap(),
        Some("a".repeat(40))
    );
}

#[test]
fn rollback_rejects_other_skills_versions_and_an_outdated_selection() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let first_path = write_local(&temp.path().join("first"), "First catalog entry", &[1]);
    let first_id = import_local_folder(&catalog, &first_path).unwrap();
    let first_version = active(&catalog, first_id);
    let other = import_local_folder(
        &catalog,
        &write_local(&temp.path().join("other"), "Other entry", &[2]),
    )
    .unwrap();
    let other_version = active(&catalog, other);
    assert!(matches!(
        catalog.version_entries(first_id, other_version),
        Err(VersionError::MissingVersion)
    ));
    assert!(matches!(
        rollback(&catalog, first_id, Some(first_version), other_version),
        Err(VersionError::MissingVersion)
    ));
    write_local(&temp.path().join("first"), "Reimported", &[3]);
    import_local_folder(&catalog, &first_path).unwrap();
    assert!(matches!(
        rollback(&catalog, first_id, Some(first_version), first_version),
        Err(VersionError::Changed)
    ));
    assert_eq!(imported_bytes(&catalog, first_id), [3]);
}

#[test]
fn editing_a_local_manifest_preserves_original_files_and_checks_concurrent_versions() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let dir = write_local(temp.path(), "Original version", &[0, 255]);
    let original = fs::read(dir.join("SKILL.md")).unwrap();
    let id = import_local_folder(&catalog, &dir).unwrap();
    let first = active(&catalog, id);
    let updated = "---\nname: weekly-digest\ndescription: New description\n---\n";
    assert!(matches!(
        edit_local_manifest(&catalog, id, first, "invalid"),
        Err(EditError::Parse(_))
    ));
    assert_eq!(active(&catalog, id), first);
    edit_local_manifest(&catalog, id, first, updated).unwrap();
    let second = active(&catalog, id);
    assert_ne!(first, second);
    assert!(matches!(
        edit_local_manifest(&catalog, id, first, updated),
        Err(EditError::Version(VersionError::Changed))
    ));
    assert_eq!(
        catalog.skill(id).unwrap().unwrap().description,
        "New description"
    );
    assert_eq!(imported_bytes(&catalog, id), [0, 255]);
    assert!(catalog
        .package_entries(id)
        .unwrap()
        .iter()
        .any(|entry| entry.relative_path == "empty-dir" && entry.contents.is_none()));
    assert_eq!(fs::read(dir.join("SKILL.md")).unwrap(), original);
    assert_eq!(
        history(&catalog, id)["versions"].as_array().unwrap().len(),
        2
    );
    rollback(&catalog, id, Some(second), first).unwrap();
    assert_eq!(
        catalog.skill(id).unwrap().unwrap().description,
        "Original version"
    );
    let remote = save_github_package(&catalog, &github('a', 1)).unwrap();
    assert!(matches!(
        edit_local_manifest(&catalog, remote, active(&catalog, remote), updated),
        Err(EditError::Version(VersionError::NotLocal))
    ));
}
