use super::*;

#[test]
fn migration_from_version_one_preserves_existing_skills_and_settings() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("version-1.sqlite3");
    let previous = Connection::open(&file).unwrap();
    previous.execute_batch(INITIAL_SCHEMA).unwrap();
    previous.pragma_update(None, "user_version", 1).unwrap();
    previous
        .execute("INSERT INTO settings VALUES ('locale', 'zh-Hant')", [])
        .unwrap();
    let skill = manifest(SkillSource::Local("older/SKILL.md".into()));
    let id = upsert_skill(&previous, &skill).unwrap();
    drop(previous);

    let catalog = SkillCatalog::open(&file).unwrap();
    assert_eq!(catalog.skill(id).unwrap(), Some(skill));
    assert_eq!(
        catalog.setting("locale").unwrap().as_deref(),
        Some("zh-Hant")
    );
    assert!(catalog.package_entries(id).unwrap().is_empty());
}

#[test]
fn rolls_back_metadata_and_old_attachments_if_replacing_a_package_fails() {
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let mut skill = manifest(SkillSource::GitHub(
        "https://github.com/example/previous".into(),
    ));
    let old_commit = "a".repeat(40);
    let new_commit = "b".repeat(40);
    let previous = PackageEntry {
        relative_path: "SKILL.md".into(),
        contents: Some(vec![1]),
        executable: false,
    };
    let id = catalog
        .save_package(&skill, std::slice::from_ref(&previous), Some(&old_commit))
        .unwrap();
    let old_skill = skill.clone();
    skill.description = "New description".into();
    let replacement = || PackageEntry {
        relative_path: "SKILL.md".into(),
        contents: Some(vec![2]),
        executable: false,
    };
    assert!(matches!(
        catalog.save_package(&skill, &[replacement(), replacement()], Some(&new_commit)),
        Err(CatalogError::Sql(_))
    ));
    assert!(matches!(
        catalog.save_package(&skill, &[replacement()], Some("invalid")),
        Err(CatalogError::Sql(_))
    ));
    assert_eq!(catalog.skill(id).unwrap(), Some(old_skill));
    assert_eq!(catalog.package_entries(id).unwrap(), vec![previous]);
    assert_eq!(catalog.github_package_commit(id).unwrap(), Some(old_commit));
    assert_eq!(
        catalog
            .save_package(&skill, &[replacement()], Some(&new_commit))
            .unwrap(),
        id
    );
    assert_eq!(catalog.github_package_commit(id).unwrap(), Some(new_commit));
}

#[test]
fn migration_from_version_two_preserves_local_attachments() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("version-2.sqlite3");
    let previous = Connection::open(&file).unwrap();
    previous.execute_batch(INITIAL_SCHEMA).unwrap();
    previous.execute_batch(PACKAGE_SCHEMA).unwrap();
    previous.pragma_update(None, "user_version", 2).unwrap();
    let skill = manifest(SkillSource::Local("older/SKILL.md".into()));
    let id = upsert_skill(&previous, &skill).unwrap();
    previous
        .execute(
            "INSERT INTO skill_package_entries VALUES (?1, 'SKILL.md', X'000102', 0)",
            [id],
        )
        .unwrap();
    drop(previous);

    let catalog = SkillCatalog::open(&file).unwrap();
    assert_eq!(catalog.skill(id).unwrap(), Some(skill));
    assert_eq!(
        catalog.package_entries(id).unwrap()[0].contents,
        Some(vec![0, 1, 2])
    );
    assert_eq!(catalog.github_package_commit(id).unwrap(), None);
}

#[test]
fn version_five_packages_are_seeded_as_restorable_versions() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("version-5.sqlite3");
    let original = Connection::open(&file).unwrap();
    for schema in [
        INITIAL_SCHEMA,
        PACKAGE_SCHEMA,
        GITHUB_SCHEMA,
        INSTALL_SCHEMA,
        LIFECYCLE_SCHEMA,
    ] {
        original.execute_batch(schema).unwrap();
    }
    original.pragma_update(None, "user_version", 5).unwrap();
    let skill = manifest(SkillSource::GitHub(
        "https://github.com/example/skills".into(),
    ));
    let id = upsert_skill(&original, &skill).unwrap();
    original
        .execute(
            "INSERT INTO skill_package_entries VALUES (?1, 'SKILL.md', X'01FF', 0)",
            [id],
        )
        .unwrap();
    original
        .execute(
            "INSERT INTO skill_package_github_origins VALUES (?1, ?2)",
            params![id, "a".repeat(40)],
        )
        .unwrap();
    drop(original);

    let catalog = SkillCatalog::open(file).unwrap();
    assert_eq!(catalog.skill(id).unwrap(), Some(skill));
    assert_eq!(
        catalog.package_entries(id).unwrap()[0].contents,
        Some(vec![1, 255])
    );
    let history = serde_json::to_value(catalog.versions(id).unwrap()).unwrap();
    assert_eq!(history["activeId"], history["versions"][0]["id"]);
    assert_eq!(history["versions"][0]["commit"], "a".repeat(40));
}

fn manifest(source: SkillSource) -> SkillManifest {
    SkillManifest {
        name: "weekly-digest".into(),
        description: "整理每週專案更新".into(),
        compatibility: Some("支援純文字輸入".into()),
        source,
    }
}

#[test]
fn version_four_installations_can_be_disabled_after_migration() {
    use crate::{
        core::lifecycle::set_skill_enabled,
        platform::{InstallationTarget, Platform, Scope, SkillOwner},
    };

    let temp = tempfile::tempdir().unwrap();
    let target = InstallationTarget::select(
        SkillOwner {
            platform: Platform::ClaudeCode,
            scope: Scope::User,
        },
        temp.path(),
        None,
        None,
    )
    .unwrap();
    std::fs::create_dir_all(target.root()).unwrap();
    let installed = target.root().canonicalize().unwrap().join("weekly-digest");
    std::fs::create_dir(&installed).unwrap();
    std::fs::write(
        installed.join("SKILL.md"),
        b"---\nname: weekly-digest\ndescription: Weekly report\n---\n",
    )
    .unwrap();
    let file = temp.path().join("version-4.sqlite3");
    let previous = Connection::open(&file).unwrap();
    for schema in [
        INITIAL_SCHEMA,
        PACKAGE_SCHEMA,
        GITHUB_SCHEMA,
        INSTALL_SCHEMA,
    ] {
        previous.execute_batch(schema).unwrap();
    }
    previous.pragma_update(None, "user_version", 4).unwrap();
    let id = upsert_skill(
        &previous,
        &manifest(SkillSource::Local("older/SKILL.md".into())),
    )
    .unwrap();
    let path = installed.to_str().unwrap();
    write_deployment(&previous, id, "claude-code", path, DeploymentState::Enabled).unwrap();
    drop(previous);

    let catalog = SkillCatalog::open(file).unwrap();
    assert_eq!(
        catalog.deployment("claude-code", path).unwrap(),
        Some((id, DeploymentState::Enabled))
    );
    set_skill_enabled(&catalog, id, &target, false).unwrap();
    assert_eq!(
        catalog.deployment("claude-code", path).unwrap(),
        Some((id, DeploymentState::Disabled))
    );
    assert!(!installed.exists());
    set_skill_enabled(&catalog, id, &target, true).unwrap();
    assert!(installed.join("SKILL.md").is_file());
}

#[test]
fn saves_native_catalog_data_and_preserves_it_on_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("skills.sqlite3");
    let catalog = SkillCatalog::open(&file).unwrap();
    let mut skill = manifest(SkillSource::Local("資料夾/SKILL.md".into()));
    let id = catalog.save_skill(&skill).unwrap();
    let remote = manifest(SkillSource::GitHub(
        "https://github.com/example/weekly-digest/blob/main/SKILL.md".into(),
    ));
    let remote_id = catalog.save_skill(&remote).unwrap();
    assert_ne!(id, remote_id);
    skill.description = "整理每週專案更新與決策".into();
    assert_eq!(catalog.save_skill(&skill).unwrap(), id);
    catalog.set_setting("locale", "zh-Hant").unwrap();
    catalog
        .record_deployment(
            id,
            "codex",
            "skills/weekly-digest",
            DeploymentState::Enabled,
        )
        .unwrap();
    catalog
        .record_deployment(
            id,
            "codex",
            "skills/weekly-digest",
            DeploymentState::Disabled,
        )
        .unwrap();
    drop(catalog);

    let catalog = SkillCatalog::open(&file).unwrap();
    assert_eq!(catalog.skill(id).unwrap(), Some(skill));
    assert_eq!(catalog.skill(remote_id).unwrap(), Some(remote));
    assert_eq!(catalog.skill(-1).unwrap(), None);
    assert_eq!(
        catalog.setting("locale").unwrap().as_deref(),
        Some("zh-Hant")
    );
    assert_eq!(catalog.setting("missing").unwrap(), None);
    assert_eq!(
        catalog.deployment("codex", "skills/weekly-digest").unwrap(),
        Some((id, DeploymentState::Disabled))
    );
}

#[test]
fn rejects_invalid_manifests_and_unsafe_deployment_reassignment() {
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let mut invalid = manifest(SkillSource::Local("skill".into()));
    invalid.name = "bad--name".into();
    assert!(matches!(
        catalog.save_skill(&invalid),
        Err(CatalogError::Manifest(InvalidManifest::Name))
    ));
    invalid.name = "skill".into();
    invalid.description = "😀".repeat(513);
    assert!(matches!(
        catalog.save_skill(&invalid),
        Err(CatalogError::Manifest(InvalidManifest::Description))
    ));
    assert!(matches!(
        catalog.record_deployment(999, "codex", "folder", DeploymentState::Enabled),
        Err(CatalogError::Sql(_))
    ));

    let first = catalog
        .save_skill(&manifest(SkillSource::Local("first".into())))
        .unwrap();
    let second = catalog
        .save_skill(&manifest(SkillSource::Local("second".into())))
        .unwrap();
    catalog
        .record_deployment(first, "codex", "folder", DeploymentState::Enabled)
        .unwrap();
    assert!(matches!(
        catalog.record_deployment(second, "codex", "folder", DeploymentState::Disabled),
        Err(CatalogError::DeploymentConflict)
    ));
    assert_eq!(
        catalog.deployment("codex", "folder").unwrap(),
        Some((first, DeploymentState::Enabled))
    );
}

#[test]
fn rolls_back_initial_schema_if_a_migration_fails() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("conflict.sqlite3");
    let existing = Connection::open(&file).unwrap();
    existing
        .execute("CREATE TABLE deployments (marker INTEGER)", [])
        .unwrap();
    assert!(matches!(
        SkillCatalog::open(&file),
        Err(CatalogError::Sql(_))
    ));
    let version: i64 = existing
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let skills_table: i64 = existing
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name = 'skills'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!((version, skills_table), (0, 0));
}

#[test]
fn rejects_a_newer_schema_without_changing_it() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("future.sqlite3");
    let connection = Connection::open(&file).unwrap();
    connection
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    assert!(matches!(
        SkillCatalog::open(&file),
        Err(CatalogError::UnsupportedVersion(version)) if version == SCHEMA_VERSION + 1
    ));
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION + 1);
}

#[test]
fn serializes_concurrent_database_initialization() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("shared.sqlite3");
    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for index in 0..4 {
            let barrier = &barrier;
            let file = &file;
            scope.spawn(move || {
                barrier.wait();
                let catalog = SkillCatalog::open(file).unwrap();
                catalog
                    .set_setting(&format!("worker-{index}"), "ok")
                    .unwrap();
            });
        }
    });
    let catalog = SkillCatalog::open(file).unwrap();
    for index in 0..4 {
        assert_eq!(
            catalog
                .setting(&format!("worker-{index}"))
                .unwrap()
                .as_deref(),
            Some("ok")
        );
    }
}
