use std::fs;

use super::*;

fn fixture(root: &Path, name: &str, contents: impl AsRef<[u8]>) {
    let file = root.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

fn manifest(description: &str) -> String {
    format!("---\nname: test-skill\ndescription: {description}\n---\n# Instructions\n")
}

#[test]
fn stores_manifest_and_all_regular_attachments_across_database_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("test-skill");
    let database = temp.path().join("catalog.sqlite3");
    let original = manifest("Initial description");
    fixture(&root, "SKILL.md", &original);
    fixture(&root, "scripts/example.sh", "fixture script");
    fixture(&root, "resources/deep/資料.bin", [0, 8, 255]);
    fixture(&root, "resources/empty.txt", []);
    fixture(&root, ".settings", "fixture data");
    fixture(&root, ".git/ignored", "ignored metadata");
    fs::create_dir(root.join("empty-folder")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            root.join("scripts/example.sh"),
            fs::Permissions::from_mode(0o700),
        )
        .unwrap();
    }
    let catalog = SkillCatalog::open(&database).unwrap();
    let id = import_local_folder(&catalog, &root).unwrap();
    drop(catalog);

    let catalog = SkillCatalog::open(&database).unwrap();
    let entries = catalog.package_entries(id).unwrap();
    let entry = |name| {
        entries
            .iter()
            .find(|entry| entry.relative_path == name)
            .unwrap()
    };
    assert_eq!(
        entry("SKILL.md").contents.as_deref(),
        Some(original.as_bytes())
    );
    assert_eq!(
        entry("resources/deep/資料.bin").contents.as_deref(),
        Some(&[0, 8, 255][..])
    );
    assert_eq!(entry("resources/empty.txt").contents, Some(vec![]));
    assert_eq!(entry("empty-folder").contents, None);
    assert!(entry(".settings").contents.is_some());
    assert_eq!(entry("scripts/example.sh").executable, cfg!(unix));
    assert!(entries
        .iter()
        .all(|entry| !entry.relative_path.starts_with(".git/")));
    assert_eq!(
        fs::read(root.join("SKILL.md")).unwrap(),
        original.into_bytes()
    );
}

#[test]
fn reimport_replaces_the_snapshot_and_a_failed_import_preserves_it() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("test-skill");
    fixture(&root, "SKILL.md", manifest("Initial description"));
    fixture(&root, "obsolete.txt", "before");
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_local_folder(&catalog, &root).unwrap();

    fs::remove_file(root.join("obsolete.txt")).unwrap();
    fixture(&root, "new.txt", "after");
    fixture(&root, "SKILL.md", manifest("New description"));
    assert_eq!(import_local_folder(&catalog, &root).unwrap(), id);
    let imported = catalog.package_entries(id).unwrap();
    assert_eq!(imported.len(), 2);
    assert_eq!(imported[1].relative_path, "new.txt");

    fixture(&root, "SKILL.md", "invalid frontmatter");
    assert!(matches!(
        import_local_folder(&catalog, &root),
        Err(ImportError::Parse(_))
    ));
    assert_eq!(catalog.package_entries(id).unwrap(), imported);
    assert_eq!(
        catalog.skill(id).unwrap().unwrap().description,
        "New description"
    );
}

#[test]
fn requires_a_root_manifest_and_enforces_the_manifest_limit() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("test-skill");
    let catalog = SkillCatalog::open(":memory:").unwrap();
    fixture(&root, "nested/SKILL.md", manifest("Nested"));
    assert!(matches!(
        import_local_folder(&catalog, &root),
        Err(ImportError::Package(PackageError::MissingManifest))
    ));
    fixture(&root, "SKILL.md", vec![b'a'; 1024 * 1024 + 1]);
    assert!(matches!(
        import_local_folder(&catalog, &root),
        Err(ImportError::Package(PackageError::TooLarge))
    ));
}

#[cfg(unix)]
#[test]
fn rejects_linked_attachments_and_nonportable_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("test-skill");
    let catalog = SkillCatalog::open(":memory:").unwrap();
    fixture(&root, "SKILL.md", manifest("Valid"));
    fixture(temp.path(), "outside.txt", "outside");
    std::os::unix::fs::symlink(temp.path().join("outside.txt"), root.join("linked.txt")).unwrap();
    assert!(matches!(
        import_local_folder(&catalog, &root),
        Err(ImportError::Package(PackageError::InvalidPath(_)))
    ));
    fs::remove_file(root.join("linked.txt")).unwrap();
    fixture(&root, "CON.txt", "reserved");
    assert!(matches!(
        import_local_folder(&catalog, &root),
        Err(ImportError::Package(PackageError::InvalidPath(_)))
    ));
}
