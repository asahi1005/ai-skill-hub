use std::{fs, path::Path};

use rusqlite::Connection;
use tempfile::tempdir;

use super::*;
use crate::{
    core::{import::import_local_folder, installation::install_skill},
    domain::skill::DeploymentState,
    platform::{Platform, Scope, SkillOwner},
    storage::InstallationError,
};

fn target(base: &Path, platform: Platform) -> InstallationTarget<'_> {
    InstallationTarget::select(
        SkillOwner {
            platform,
            scope: Scope::User,
        },
        base,
        None,
        None,
    )
    .unwrap()
}

fn import_sample(catalog: &SkillCatalog, base: &Path) -> i64 {
    let source = base.join("weekly-digest");
    fs::create_dir_all(source.join("assets/empty")).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: weekly-digest\ndescription: Weekly report\n---\n",
    )
    .unwrap();
    fs::write(source.join("assets/data.bin"), [0, 10, 255]).unwrap();
    import_local_folder(catalog, &source).unwrap()
}

#[test]
fn archives_an_original_import_only_if_the_platform_contents_still_match() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let target = target(temp.path(), Platform::ClaudeCode);
    let id = import_sample(&catalog, &target.root());
    let original = target.root().join("weekly-digest");
    let asset = original.join("assets/data.bin");
    fs::write(&asset, [0, 11, 255]).unwrap();

    assert!(matches!(
        uninstall_skill(&catalog, id, &target),
        Err(LifecycleError::SourceChanged)
    ));
    assert_eq!(fs::read(&asset).unwrap(), [0, 11, 255]);
    assert!(list_skill_backups(&catalog, id, &target)
        .unwrap()
        .is_empty());

    assert_eq!(import_local_folder(&catalog, &original).unwrap(), id);
    let backup = uninstall_skill(&catalog, id, &target).unwrap();
    assert!(!original.exists());
    assert_eq!(uninstall_skill(&catalog, id, &target).unwrap(), backup);
    restore_skill_backup(&catalog, id, &target, &backup).unwrap();
    assert_eq!(fs::read(asset).unwrap(), [0, 11, 255]);
}

#[test]
fn disabling_hides_the_skill_and_enabling_preserves_local_edits() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_sample(&catalog, temp.path());
    let target = target(temp.path(), Platform::ClaudeCode);
    let installed = install_skill(&catalog, id, &target).unwrap();
    let data = installed.join("assets/data.bin");
    fs::write(&data, b"user edit").unwrap();
    for _ in 0..2 {
        set_skill_enabled(&catalog, id, &target, false).unwrap();
    }
    assert!(!installed.exists());
    assert_eq!(fs::read_dir(target.root()).unwrap().count(), 0);
    assert_eq!(
        catalog
            .deployment("claude-code", installed.to_str().unwrap())
            .unwrap(),
        Some((id, DeploymentState::Disabled))
    );
    fs::create_dir(&installed).unwrap();
    fs::write(installed.join("external.txt"), b"keep").unwrap();
    assert!(matches!(
        set_skill_enabled(&catalog, id, &target, true),
        Err(LifecycleError::Occupied(_))
    ));
    assert_eq!(fs::read(installed.join("external.txt")).unwrap(), b"keep");
    fs::remove_file(installed.join("external.txt")).unwrap();
    fs::remove_dir(&installed).unwrap();
    for _ in 0..2 {
        set_skill_enabled(&catalog, id, &target, true).unwrap();
    }
    assert_eq!(fs::read(data).unwrap(), b"user edit");
    assert!(installed.join("assets/empty").is_dir());
}

#[test]
fn manual_and_uninstall_backups_restore_their_own_versions_and_remain_available() {
    let temp = tempdir().unwrap();
    let db = temp.path().join("catalog.sqlite");
    let catalog = SkillCatalog::open(&db).unwrap();
    let id = import_sample(&catalog, temp.path());
    let target = target(temp.path(), Platform::GeminiCli);
    let installed = install_skill(&catalog, id, &target).unwrap();
    let data = installed.join("assets/data.bin");
    let manual = create_skill_backup(&catalog, id, &target).unwrap();
    fs::write(&data, [255, 3, 0, 1]).unwrap();
    set_skill_enabled(&catalog, id, &target, false).unwrap();
    let removed = uninstall_skill(&catalog, id, &target).unwrap();
    assert_eq!(uninstall_skill(&catalog, id, &target).unwrap(), removed);
    assert!(!installed.exists());
    assert_eq!(
        catalog
            .deployment("gemini-cli", installed.to_str().unwrap())
            .unwrap(),
        None
    );
    drop(catalog);

    let catalog = SkillCatalog::open(&db).unwrap();
    restore_skill_backup(&catalog, id, &target, &manual).unwrap();
    assert_eq!(fs::read(&data).unwrap(), [0, 10, 255]);
    assert!(installed.join("assets/empty").is_dir());
    assert!(matches!(
        restore_skill_backup(&catalog, id, &target, &removed),
        Err(LifecycleError::Occupied(_))
    ));
    assert_eq!(fs::read(&data).unwrap(), [0, 10, 255]);
    uninstall_skill(&catalog, id, &target).unwrap();
    for _ in 0..2 {
        restore_skill_backup(&catalog, id, &target, &removed).unwrap();
    }
    assert_eq!(fs::read(&data).unwrap(), [255, 3, 0, 1]);
    let backups = list_skill_backups(&catalog, id, &target).unwrap();
    assert!(backups
        .iter()
        .any(|backup| backup.id == manual && !backup.from_uninstall));
    assert!(backups
        .iter()
        .any(|backup| backup.id == removed && backup.from_uninstall));
    assert_eq!(backups.len(), 3);
}

#[test]
fn rejects_a_replaced_deployment_without_moving_it() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_sample(&catalog, temp.path());
    let target = target(temp.path(), Platform::Codex);
    let installed = install_skill(&catalog, id, &target).unwrap();
    fs::rename(&installed, temp.path().join("old-deployment")).unwrap();
    fs::create_dir(&installed).unwrap();
    fs::write(installed.join("SKILL.md"), b"present but unrelated").unwrap();
    assert!(matches!(
        uninstall_skill(&catalog, id, &target),
        Err(LifecycleError::Changed(_))
    ));
    assert_eq!(
        fs::read(installed.join("SKILL.md")).unwrap(),
        b"present but unrelated"
    );
    assert!(list_skill_backups(&catalog, id, &target)
        .unwrap()
        .is_empty());
}

#[test]
fn a_backup_rejected_before_copying_does_not_block_other_operations() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_sample(&catalog, temp.path());
    let target = target(temp.path(), Platform::ClaudeCode);
    let installed = install_skill(&catalog, id, &target).unwrap();
    std::fs::write(installed.join(".git"), b"local config").unwrap();
    assert!(matches!(
        create_skill_backup(&catalog, id, &target),
        Err(LifecycleError::Package(_))
    ));
    assert!(matches!(
        uninstall_skill(&catalog, id, &target),
        Err(LifecycleError::Package(_))
    ));
    assert!(list_skill_backups(&catalog, id, &target)
        .unwrap()
        .is_empty());
    set_skill_enabled(&catalog, id, &target, false).unwrap();
    set_skill_enabled(&catalog, id, &target, true).unwrap();
    assert_eq!(fs::read(installed.join(".git")).unwrap(), b"local config");
}

#[test]
fn backup_retry_reuses_the_reserved_job_after_an_interrupted_copy() {
    let temp = tempdir().unwrap();
    let db = temp.path().join("catalog.sqlite");
    let catalog = SkillCatalog::open(&db).unwrap();
    let id = import_sample(&catalog, temp.path());
    let target = target(temp.path(), Platform::GeminiCli);
    let installed = install_skill(&catalog, id, &target).unwrap();
    let connection = Connection::open(&db).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER fail_copy BEFORE UPDATE ON pending_skill_moves
        BEGIN SELECT RAISE(ABORT, 'simulated interruption'); END;",
        )
        .unwrap();
    assert!(matches!(
        create_skill_backup(&catalog, id, &target),
        Err(LifecycleError::Catalog(_))
    ));
    assert_eq!(
        fs::read(installed.join("assets/data.bin")).unwrap(),
        [0, 10, 255]
    );
    assert!(list_skill_backups(&catalog, id, &target)
        .unwrap()
        .is_empty());
    drop(catalog);
    connection.execute_batch("DROP TRIGGER fail_copy").unwrap();

    let catalog = SkillCatalog::open(&db).unwrap();
    let backup = create_skill_backup(&catalog, id, &target).unwrap();
    let backups = list_skill_backups(&catalog, id, &target).unwrap();
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].id, backup);
    assert_eq!(
        fs::read_dir(target.root().parent().unwrap())
            .unwrap()
            .count(),
        2
    );
}

#[test]
fn resumes_an_uninstall_after_the_move_and_rejects_conflicting_operations() {
    let temp = tempdir().unwrap();
    let db = temp.path().join("catalog.sqlite");
    let catalog = SkillCatalog::open(&db).unwrap();
    let id = import_sample(&catalog, temp.path());
    let target = target(temp.path(), Platform::Codex);
    let installed = install_skill(&catalog, id, &target).unwrap();
    let connection = Connection::open(&db).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER fail_backup BEFORE INSERT ON skill_backups
        BEGIN SELECT RAISE(ABORT, 'simulated interruption'); END;",
        )
        .unwrap();
    assert!(matches!(
        uninstall_skill(&catalog, id, &target),
        Err(LifecycleError::Catalog(_))
    ));
    assert!(!installed.exists());
    assert!(matches!(
        install_skill(&catalog, id, &target),
        Err(InstallationError::OperationPending(_))
    ));
    assert!(matches!(
        set_skill_enabled(&catalog, id, &target, false),
        Err(LifecycleError::Pending(_))
    ));
    assert!(list_skill_backups(&catalog, id, &target)
        .unwrap()
        .is_empty());
    drop(catalog);
    connection
        .execute_batch("DROP TRIGGER fail_backup")
        .unwrap();
    let catalog = SkillCatalog::open(&db).unwrap();
    let backup = uninstall_skill(&catalog, id, &target).unwrap();
    restore_skill_backup(&catalog, id, &target, &backup).unwrap();
    assert_eq!(
        fs::read(installed.join("assets/data.bin")).unwrap(),
        [0, 10, 255]
    );
    let pending: i64 = connection
        .query_row("SELECT count(*) FROM pending_skill_moves", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(pending, 0);
}
