use std::fs;

use tempfile::tempdir;

use super::*;
use crate::{
    core::import::import_local_folder,
    platform::{Platform, SkillOwner},
};

fn fixture(parent: &Path, name: &str, body: &str) -> std::path::PathBuf {
    let source = parent.join(name);
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {body}\n---\n"),
    )
    .unwrap();
    fs::write(source.join("sample.bin"), [0, 255, 42]).unwrap();
    source
}

fn selection(skill_ids: Vec<i64>, platform: Platform) -> ProfileSelection {
    ProfileSelection {
        skill_ids,
        platforms: vec![platform],
        scope: Scope::User,
        workspace: None,
    }
}

fn targets<'a>(profile: &Profile, root: &'a Path) -> Vec<InstallationTarget<'a>> {
    profile
        .selection
        .platforms
        .iter()
        .map(|platform| {
            InstallationTarget::select(
                SkillOwner {
                    platform: *platform,
                    scope: Scope::User,
                },
                root,
                None,
                None,
            )
            .unwrap()
        })
        .collect()
}

#[test]
fn stores_a_group_and_applies_it_to_multiple_targets_after_preview() {
    let temp = tempdir().unwrap();
    let database = temp.path().join("profiles.sqlite");
    let catalog = SkillCatalog::open(&database).unwrap();
    let first =
        import_local_folder(&catalog, &fixture(temp.path(), "reporting", "Reporting")).unwrap();
    let second =
        import_local_folder(&catalog, &fixture(temp.path(), "planning", "Planning")).unwrap();
    let mut selection = selection(vec![first, second], Platform::Codex);
    selection.platforms.push(Platform::GeminiCli);
    let saved = save_profile(&catalog, None, "  Daily work  ", selection).unwrap();
    drop(catalog);

    let catalog = SkillCatalog::open(database).unwrap();
    assert_eq!(catalog.profiles().unwrap(), vec![saved.clone()]);
    assert_eq!(saved.name, "Daily work");
    let targets = targets(&saved, temp.path());
    let preview = preview_profile(&catalog, saved.clone(), &targets).unwrap();
    assert!(preview.skills.iter().all(|skill| skill
        .targets
        .iter()
        .all(|target| target.status == SyncStatus::Ready)));
    assert!(targets.iter().all(|target| !target.root().exists()));
    let (result, recorded) = apply_profile(&catalog, &preview, &targets).unwrap();
    assert!(recorded);
    assert_eq!(catalog.last_profile().unwrap(), Some(saved.id));
    for row in result.iter().flat_map(|skill| &skill.targets) {
        assert_eq!(row.status, SyncStatus::Installed);
        assert_eq!(fs::read(row.path.join("sample.bin")).unwrap(), [0, 255, 42]);
    }
    let next = save_profile(
        &catalog,
        Some((saved.id, saved.revision)),
        "Renamed",
        saved.selection.clone(),
    )
    .unwrap();
    assert_ne!(saved.revision, next.revision);
    assert_eq!(catalog.last_profile().unwrap(), None);
}

#[test]
fn detects_shared_destinations_and_preserves_conflicting_files() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let a = import_local_folder(
        &catalog,
        &fixture(&temp.path().join("a"), "duplicate", "First"),
    )
    .unwrap();
    let b = import_local_folder(
        &catalog,
        &fixture(&temp.path().join("b"), "duplicate", "Second"),
    )
    .unwrap();
    let c = import_local_folder(&catalog, &fixture(temp.path(), "occupied", "Third")).unwrap();
    let saved = save_profile(
        &catalog,
        None,
        "Conflict check",
        selection(vec![a, b, c], Platform::ClaudeCode),
    )
    .unwrap();
    let targets = targets(&saved, temp.path());
    fs::create_dir_all(targets[0].root()).unwrap();
    fs::write(targets[0].root().join("occupied"), [75]).unwrap();
    let preview = preview_profile(&catalog, saved, &targets).unwrap();
    assert!(preview
        .skills
        .iter()
        .all(|skill| skill.targets[0].status == SyncStatus::Conflict));
    let (_, complete) = apply_profile(&catalog, &preview, &targets).unwrap();
    assert!(!complete);
    assert!(!targets[0].root().join("duplicate").exists());
    assert_eq!(fs::read(targets[0].root().join("occupied")).unwrap(), [75]);
}

#[test]
fn requires_a_new_preview_after_the_profile_or_an_import_changes() {
    let temp = tempdir().unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let skill = import_local_folder(&catalog, &fixture(temp.path(), "reporting", "First")).unwrap();
    let profile = save_profile(
        &catalog,
        None,
        "Daily",
        selection(vec![skill], Platform::Codex),
    )
    .unwrap();
    let targets = targets(&profile, temp.path());
    let stale = preview_profile(&catalog, profile.clone(), &targets).unwrap();
    import_local_folder(&catalog, &fixture(temp.path(), "reporting", "Reimported")).unwrap();
    let (rows, applied) = apply_profile(&catalog, &stale, &targets).unwrap();
    assert!(!applied && rows[0].issue.is_some());
    assert!(!targets[0].root().exists());
    let next = preview_profile(&catalog, profile.clone(), &targets).unwrap();
    save_profile(
        &catalog,
        Some((profile.id, profile.revision)),
        "Edited",
        profile.selection,
    )
    .unwrap();
    assert!(matches!(
        apply_profile(&catalog, &next, &targets),
        Err(ProfileError::Changed)
    ));
}
