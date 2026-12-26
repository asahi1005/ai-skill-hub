use tempfile::tempdir;

use super::*;
use crate::domain::skill::{SkillManifest, SkillSource};

fn add(catalog: &SkillCatalog, name: &str, location: &str) -> i64 {
    catalog
        .save_skill(&SkillManifest {
            name: name.to_owned(),
            description: "Catalog test Skill".into(),
            compatibility: None,
            source: SkillSource::Local(location.to_owned()),
        })
        .unwrap()
}

fn requires(catalog: &SkillCatalog, id: i64, names: &[&str]) {
    classify(
        catalog,
        id,
        Organization {
            requirements: names.iter().map(|name| name.to_string()).collect(),
            ..Organization::default()
        },
    )
    .unwrap();
}

#[test]
fn normalizes_and_persists_tags_and_favorites_and_rejects_stale_updates() {
    let temp = tempdir().unwrap();
    let database = temp.path().join("catalog.sqlite3");
    let catalog = SkillCatalog::open(&database).unwrap();
    let id = add(&catalog, "sample", "fixture/SKILL.md");
    let saved = classify(
        &catalog,
        id,
        Organization {
            favorite: true,
            tags: vec![" Ops ".into(), "ops".into(), "資料".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(saved.tags, ["Ops", "資料"]);
    assert!(matches!(
        classify(&catalog, id, Organization::default()),
        Err(ClassificationError::Storage(OrganizationError::Changed))
    ));
    assert_eq!(add(&catalog, "sample", "fixture/SKILL.md"), id);
    drop(catalog);
    let catalog = SkillCatalog::open(database).unwrap();
    assert_eq!(
        catalog.organized_skills().unwrap(),
        vec![(id, "sample".into(), saved)]
    );
}

#[test]
fn reports_nested_missing_requirements_ambiguity_and_cycles() {
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let root = add(&catalog, "first", "first/SKILL.md");
    let child = add(&catalog, "second", "second/SKILL.md");
    add(&catalog, "duplicate", "a/duplicate/SKILL.md");
    add(&catalog, "duplicate", "b/duplicate/SKILL.md");
    requires(&catalog, root, &["second", "duplicate"]);
    requires(&catalog, child, &["missing", "first"]);
    let issues = check_dependencies(&catalog, root).unwrap().unwrap();
    assert_eq!(
        issues,
        [
            DependencyIssue {
                kind: DependencyKind::Missing,
                path: vec!["first".into(), "second".into(), "missing".into()]
            },
            DependencyIssue {
                kind: DependencyKind::Cycle,
                path: vec!["first".into(), "second".into(), "first".into()]
            },
            DependencyIssue {
                kind: DependencyKind::Ambiguous,
                path: vec!["first".into(), "duplicate".into()]
            },
        ]
    );
}

#[test]
fn accepts_satisfied_dependencies_and_rejects_invalid_names() {
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let root = add(&catalog, "first", "first/SKILL.md");
    add(&catalog, "second", "second/SKILL.md");
    assert!(matches!(
        classify(
            &catalog,
            root,
            Organization {
                requirements: vec!["../not-a-name".into()],
                ..Default::default()
            }
        ),
        Err(ClassificationError::InvalidRequirement)
    ));
    requires(&catalog, root, &["second", "second"]);
    assert!(check_dependencies(&catalog, root)
        .unwrap()
        .unwrap()
        .is_empty());
    assert_eq!(
        catalog.organized_skills().unwrap()[0].2.requirements,
        ["second"]
    );
}
