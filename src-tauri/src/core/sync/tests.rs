use std::{fs, path::Path};

use tempfile::tempdir;

use super::*;
use crate::{
    core::{
        import::import_local_folder, installation::install_skill, lifecycle::set_skill_enabled,
    },
    platform::{Scope, SkillOwner},
};

const NAME: &str = "shared-skill";

fn targets(home: &Path) -> [InstallationTarget<'_>; 3] {
    [Platform::Codex, Platform::ClaudeCode, Platform::GeminiCli].map(|platform| {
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
    })
}

fn source(base: &Path) -> PathBuf {
    let root = base.join(NAME);
    fs::create_dir_all(root.join("assets/empty")).unwrap();
    fs::write(
        root.join("SKILL.md"),
        "---\nname: shared-skill\ndescription: Sync test fixture\n---\n",
    )
    .unwrap();
    fs::write(root.join("assets/test.bin"), [0, 255, 12]).unwrap();
    root
}

#[test]
fn preview_creates_nothing_and_sync_installs_the_same_package_on_each_platform() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_local_folder(&catalog, &source(temp.path())).unwrap();
    let targets = targets(temp.path());
    let plan = preview_sync(&catalog, id, &targets).unwrap();
    assert!(plan.rows.iter().all(|row| row.status == SyncStatus::Ready));
    assert!(targets.iter().all(|target| !target.root().exists()));
    let results = apply_sync(&catalog, &plan, &targets).unwrap();
    assert!(
        results
            .iter()
            .all(|row| row.status == SyncStatus::Installed),
        "{results:?}"
    );
    for row in results {
        assert!(row.path.join("assets/empty").is_dir());
        assert_eq!(
            fs::read(row.path.join("assets/test.bin")).unwrap(),
            [0, 255, 12]
        );
        assert_eq!(
            catalog
                .deployment(row.platform.key(), row.path.to_str().unwrap())
                .unwrap(),
            Some((id, DeploymentState::Enabled))
        );
    }
    assert!(preview_sync(&catalog, id, &targets)
        .unwrap()
        .rows
        .iter()
        .all(|row| row.status == SyncStatus::Current));
}

#[test]
fn sync_preserves_edited_and_disabled_deployments_and_same_name_external_files() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_local_folder(&catalog, &source(temp.path())).unwrap();
    let targets = targets(temp.path());
    let edited = install_skill(&catalog, id, &targets[0]).unwrap();
    fs::write(edited.join("assets/test.bin"), b"local edits").unwrap();
    let disabled = install_skill(&catalog, id, &targets[1]).unwrap();
    set_skill_enabled(&catalog, id, &targets[1], false).unwrap();
    fs::create_dir_all(targets[2].root()).unwrap();
    let external = targets[2].root().join(NAME);
    fs::write(&external, b"external files").unwrap();

    let plan = preview_sync(&catalog, id, &targets).unwrap();
    let statuses = [
        SyncStatus::Conflict,
        SyncStatus::Disabled,
        SyncStatus::Conflict,
    ];
    assert_eq!(
        plan.rows.iter().map(|row| row.status).collect::<Vec<_>>(),
        statuses
    );
    let results = apply_sync(&catalog, &plan, &targets).unwrap();
    assert_eq!(
        results.iter().map(|row| row.status).collect::<Vec<_>>(),
        statuses
    );
    assert_eq!(
        fs::read(edited.join("assets/test.bin")).unwrap(),
        b"local edits"
    );
    assert!(!disabled.exists());
    assert_eq!(fs::read(external).unwrap(), b"external files");
}

#[test]
fn a_conflict_after_preview_leaves_other_platforms_eligible() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_local_folder(&catalog, &source(temp.path())).unwrap();
    let targets = targets(temp.path());
    let plan = preview_sync(&catalog, id, &targets).unwrap();
    fs::create_dir_all(targets[1].root()).unwrap();
    fs::write(targets[1].root().join(NAME), b"appeared after preview").unwrap();
    let results = apply_sync(&catalog, &plan, &targets).unwrap();
    assert_eq!(
        results.iter().map(|row| row.status).collect::<Vec<_>>(),
        [
            SyncStatus::Installed,
            SyncStatus::Conflict,
            SyncStatus::Installed
        ]
    );
    assert_eq!(
        fs::read(targets[1].root().join(NAME)).unwrap(),
        b"appeared after preview"
    );
}

#[test]
fn a_retry_completes_a_pending_target_without_reinstalling_successful_targets() {
    let temp = tempdir().unwrap();
    let database = temp.path().join("sync.sqlite");
    let catalog = SkillCatalog::open(&database).unwrap();
    let id = import_local_folder(&catalog, &source(temp.path())).unwrap();
    let targets = targets(temp.path());
    let fixture = rusqlite::Connection::open(&database).unwrap();
    fixture
        .execute_batch(
            "CREATE TRIGGER interrupt_sync BEFORE INSERT ON deployments
         WHEN NEW.platform = 'claude-code'
         BEGIN SELECT RAISE(ABORT, 'simulated interruption'); END;",
        )
        .unwrap();
    let plan = preview_sync(&catalog, id, &targets).unwrap();
    let result = apply_sync(&catalog, &plan, &targets).unwrap();
    assert_eq!(
        result.iter().map(|row| row.status).collect::<Vec<_>>(),
        [
            SyncStatus::Installed,
            SyncStatus::Blocked,
            SyncStatus::Installed
        ]
    );
    assert_eq!(
        fs::read(result[1].path.join("assets/test.bin")).unwrap(),
        [0, 255, 12]
    );
    fixture
        .execute_batch("DROP TRIGGER interrupt_sync")
        .unwrap();

    let retry = preview_sync(&catalog, id, &targets).unwrap();
    assert_eq!(
        retry.rows.iter().map(|row| row.status).collect::<Vec<_>>(),
        [SyncStatus::Current, SyncStatus::Ready, SyncStatus::Current]
    );
    let result = apply_sync(&catalog, &retry, &targets).unwrap();
    assert_eq!(
        result.iter().map(|row| row.status).collect::<Vec<_>>(),
        [
            SyncStatus::Current,
            SyncStatus::Installed,
            SyncStatus::Current
        ]
    );
}

#[test]
fn reimporting_requires_a_fresh_preview_before_any_installation() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let source = source(temp.path());
    let id = import_local_folder(&catalog, &source).unwrap();
    let targets = targets(temp.path());
    let plan = preview_sync(&catalog, id, &targets).unwrap();
    fs::write(source.join("assets/test.bin"), b"reimported").unwrap();
    assert_eq!(import_local_folder(&catalog, &source).unwrap(), id);
    assert!(matches!(
        apply_sync(&catalog, &plan, &targets),
        Err(SyncError::PackageChanged)
    ));
    assert!(targets.iter().all(|target| !target.root().exists()));
}
