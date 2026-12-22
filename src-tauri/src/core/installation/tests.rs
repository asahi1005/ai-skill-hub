use std::{fs, path::Path, sync::Barrier, thread};

use rusqlite::Connection;
use tempfile::tempdir;

use super::*;
use crate::{
    core::import::import_local_folder,
    domain::skill::DeploymentState,
    platform::{Platform, Scope, SkillOwner},
    storage::PackageError,
};

const NAME: &str = "weekly-digest";
const MANIFEST: &str =
    "---\nname: weekly-digest\ndescription: Summarize weekly updates\n---\n# Digest\n";

fn source_at(base: &Path) -> PathBuf {
    let source = base.join(NAME);
    fs::create_dir_all(source.join("assets/empty")).unwrap();
    fs::write(source.join("SKILL.md"), MANIFEST).unwrap();
    fs::write(source.join("assets/data.bin"), [0, 255, 4]).unwrap();
    source
}

fn target(home: &Path, platform: Platform) -> InstallationTarget<'_> {
    InstallationTarget::select(
        SkillOwner {
            platform,
            scope: Scope::User,
        },
        home,
        None,
        None,
    )
    .unwrap()
}

#[test]
fn installs_complete_packages_to_the_selected_platform_and_scope() {
    let temp = tempdir().unwrap();
    let home = temp.path().join("home");
    let workspace = temp.path().join("workspace");
    let codex_home = temp.path().join("custom-codex");
    for base in [&home, &workspace, &codex_home] {
        fs::create_dir(base).unwrap();
    }
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_local_folder(&catalog, &source_at(temp.path())).unwrap();
    let scenarios = [
        (
            Platform::Codex,
            Scope::User,
            None,
            home.join(".agents/skills"),
        ),
        (
            Platform::Codex,
            Scope::User,
            Some(codex_home.as_path()),
            codex_home.join("skills"),
        ),
        (
            Platform::Codex,
            Scope::Workspace,
            None,
            workspace.join(".agents/skills"),
        ),
        (
            Platform::ClaudeCode,
            Scope::User,
            None,
            home.join(".claude/skills"),
        ),
        (
            Platform::ClaudeCode,
            Scope::Workspace,
            None,
            workspace.join(".claude/skills"),
        ),
        (
            Platform::GeminiCli,
            Scope::User,
            None,
            home.join(".gemini/skills"),
        ),
        (
            Platform::GeminiCli,
            Scope::Workspace,
            None,
            workspace.join(".gemini/skills"),
        ),
    ];
    for (platform, scope, custom_codex, expected) in scenarios {
        let target = InstallationTarget::select(
            SkillOwner { platform, scope },
            &home,
            Some(&workspace),
            custom_codex,
        )
        .unwrap();
        assert_eq!(target.root(), expected);
        let installed = install_skill(&catalog, id, &target).unwrap();
        assert_eq!(installed, expected.canonicalize().unwrap().join(NAME));
        assert_eq!(
            fs::read_to_string(installed.join("SKILL.md")).unwrap(),
            MANIFEST
        );
        assert_eq!(
            fs::read(installed.join("assets/data.bin")).unwrap(),
            [0, 255, 4]
        );
        assert!(installed.join("assets/empty").is_dir());
        assert_eq!(fs::read_dir(expected).unwrap().count(), 1);
        assert_eq!(
            catalog
                .deployment(platform.key(), installed.to_str().unwrap())
                .unwrap(),
            Some((id, DeploymentState::Enabled))
        );
    }
    assert!(!codex_home.join("skills/.system").exists());
}

#[test]
fn preserves_existing_files_and_folders_and_retries_without_rewriting() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let original =
        import_local_folder(&catalog, &source_at(&temp.path().join("original"))).unwrap();
    let other = import_local_folder(&catalog, &source_at(&temp.path().join("other"))).unwrap();
    let target = target(temp.path(), Platform::ClaudeCode);
    fs::create_dir_all(target.root()).unwrap();
    let path = target.root().join(NAME);
    fs::write(&path, b"already here").unwrap();
    assert!(matches!(
        install_skill(&catalog, original, &target),
        Err(InstallationError::DestinationOccupied(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), b"already here");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(matches!(
        install_skill(&catalog, original, &target),
        Err(InstallationError::DestinationOccupied(_))
    ));
    assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
    fs::remove_dir(&path).unwrap();

    let installed = install_skill(&catalog, original, &target).unwrap();
    fs::write(installed.join("assets/data.bin"), b"local edits").unwrap();
    assert_eq!(
        install_skill(&catalog, original, &target).unwrap(),
        installed
    );
    assert!(matches!(
        install_skill(&catalog, other, &target),
        Err(InstallationError::DestinationOccupied(_))
    ));
    assert_eq!(
        fs::read(installed.join("assets/data.bin")).unwrap(),
        b"local edits"
    );
}

#[test]
fn rejects_an_invalid_snapshot_before_creating_a_skill_folder() {
    let temp = tempdir().unwrap();
    let db = temp.path().join("catalog.sqlite");
    let catalog = SkillCatalog::open(&db).unwrap();
    let id = import_local_folder(&catalog, &source_at(temp.path())).unwrap();
    Connection::open(&db)
        .unwrap()
        .execute(
            "INSERT INTO skill_package_entries VALUES (?1, '../escape.txt', X'01', 0)",
            [id],
        )
        .unwrap();
    let target = target(temp.path(), Platform::GeminiCli);
    assert!(matches!(
        install_skill(&catalog, id, &target),
        Err(InstallationError::Package(PackageError::InvalidPath(_)))
    ));
    assert_eq!(fs::read_dir(target.root()).unwrap().count(), 0);
    assert!(!temp.path().join(".gemini/escape.txt").exists());
}

#[test]
fn resumes_after_publication_when_the_catalog_write_fails_and_reopens() {
    let temp = tempdir().unwrap();
    let db = temp.path().join("catalog.sqlite");
    let catalog = SkillCatalog::open(&db).unwrap();
    let id = import_local_folder(&catalog, &source_at(temp.path())).unwrap();
    let connection = Connection::open(&db).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER fail_deployment BEFORE INSERT ON deployments
         BEGIN SELECT RAISE(ABORT, 'simulated interruption'); END;",
        )
        .unwrap();
    let target = target(temp.path(), Platform::Codex);
    assert!(matches!(
        install_skill(&catalog, id, &target),
        Err(InstallationError::Catalog(_))
    ));
    let path = target.root().canonicalize().unwrap().join(NAME);
    assert_eq!(fs::read_to_string(path.join("SKILL.md")).unwrap(), MANIFEST);
    assert_eq!(
        catalog.deployment("codex", path.to_str().unwrap()).unwrap(),
        None
    );
    let pending_count: i64 = connection
        .query_row("SELECT count(*) FROM pending_installations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(pending_count, 1);
    drop(catalog);
    connection
        .execute_batch("DROP TRIGGER fail_deployment")
        .unwrap();

    let catalog = SkillCatalog::open(&db).unwrap();
    assert_eq!(install_skill(&catalog, id, &target).unwrap(), path);
    assert_eq!(
        catalog.deployment("codex", path.to_str().unwrap()).unwrap(),
        Some((id, DeploymentState::Enabled))
    );
    assert_eq!(fs::read_dir(target.root()).unwrap().count(), 1);
    let pending_count: i64 = connection
        .query_row("SELECT count(*) FROM pending_installations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(pending_count, 0);
}

#[test]
fn concurrent_retries_from_separate_connections_share_one_installation() {
    let temp = tempdir().unwrap();
    let db = temp.path().join("catalog.sqlite");
    let catalog = SkillCatalog::open(&db).unwrap();
    let id = import_local_folder(&catalog, &source_at(temp.path())).unwrap();
    let target = target(temp.path(), Platform::Codex);
    let barrier = Barrier::new(4);
    thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    let catalog = SkillCatalog::open(&db).unwrap();
                    barrier.wait();
                    install_skill(&catalog, id, &target)
                })
            })
            .collect();
        for worker in workers {
            assert_eq!(
                worker.join().unwrap().unwrap(),
                target.root().canonicalize().unwrap().join(NAME)
            );
        }
    });
    assert_eq!(fs::read_dir(target.root()).unwrap().count(), 1);
}

#[test]
fn retries_an_interrupted_staging_operation_outside_the_skill_directory() {
    let temp = tempdir().unwrap();
    let db = temp.path().join("catalog.sqlite");
    let catalog = SkillCatalog::open(&db).unwrap();
    let id = import_local_folder(&catalog, &source_at(temp.path())).unwrap();
    let connection = Connection::open(&db).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER fail_staging BEFORE UPDATE OF directory_id ON pending_installations
         BEGIN SELECT RAISE(ABORT, 'simulated interruption'); END;",
        )
        .unwrap();
    let target = target(temp.path(), Platform::GeminiCli);
    assert!(matches!(
        install_skill(&catalog, id, &target),
        Err(InstallationError::Catalog(_))
    ));
    assert_eq!(fs::read_dir(target.root()).unwrap().count(), 0);
    let stage_name: String = connection
        .query_row(
            "SELECT stage_name FROM pending_installations WHERE directory_id IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let stage = temp.path().join(".gemini").join(stage_name);
    fs::write(stage.join("payload/assets/data.bin"), b"incomplete copy").unwrap();
    drop(catalog);
    connection
        .execute_batch("DROP TRIGGER fail_staging")
        .unwrap();

    let catalog = SkillCatalog::open(&db).unwrap();
    let installed = install_skill(&catalog, id, &target).unwrap();
    assert_eq!(
        fs::read(installed.join("assets/data.bin")).unwrap(),
        [0, 255, 4]
    );
    assert!(!stage.exists());
}

#[cfg(any(unix, windows))]
#[test]
fn rejects_a_linked_platform_directory_without_touching_its_destination() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_local_folder(&catalog, &source_at(temp.path())).unwrap();
    let outside = temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let link = temp.path().join(".claude");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    #[cfg(windows)]
    {
        let status = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", "New-Item -ItemType Junction -Path $env:SKILL_HUB_TEST_LINK -Target $env:SKILL_HUB_TEST_OUTSIDE -ErrorAction Stop | Out-Null"])
            .env("SKILL_HUB_TEST_LINK", &link)
            .env("SKILL_HUB_TEST_OUTSIDE", &outside)
            .status()
            .unwrap();
        assert!(status.success());
    }
    assert!(matches!(
        install_skill(&catalog, id, &target(temp.path(), Platform::ClaudeCode)),
        Err(InstallationError::Io(_))
    ));
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
}
