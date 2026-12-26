use serde_json::{json, Value};

use super::*;
use crate::{core::import::save_github_package, domain::skill::SkillSource, storage::SkillCatalog};

const COMMIT: &str = "1111111111111111111111111111111111111111";
const ROOT: &str = "2222222222222222222222222222222222222222";
const FOLDER: &str = "3333333333333333333333333333333333333333";
const DOCUMENT: &[u8] =
    b"---\nname: weekly-digest\ndescription: Summarize updates\n---\n# Digest\n";

#[test]
fn accepts_supported_github_links_and_canonicalizes_the_selected_directory() {
    let folder =
        GitHubSource::parse("https://github.com/Owner/Repo/tree/main/weekly-digest").unwrap();
    for url in [
        "https://github.com/owner/repo/blob/main/weekly-digest/SKILL.md?plain=1#L1",
        "https://raw.githubusercontent.com/owner/repo/main/weekly-digest/SKILL.md",
    ] {
        assert_eq!(GitHubSource::parse(url).unwrap(), folder);
    }
    assert_eq!(
        folder.source_url().path(),
        "/owner/repo/tree/main/weekly-digest"
    );
    let raw = GitHubSource::parse(
        "https://raw.githubusercontent.com/owner/repo/refs/heads/main/weekly-digest/SKILL.md",
    )
    .unwrap();
    assert_eq!(raw.reference.as_deref(), Some("refs/heads/main"));
    assert_eq!(raw.directory, folder.directory);
    let branch =
        GitHubSource::parse("https://github.com/owner/repo/tree/release%2Fbeta/weekly-digest")
            .unwrap();
    assert_eq!(branch.reference.as_deref(), Some("release/beta"));
    assert_eq!(
        branch
            .repository_endpoint(["commits", "release/beta"])
            .path(),
        "/repos/owner/repo/commits/release%2Fbeta"
    );

    for url in [
        "http://github.com/owner/repo",
        "https://owner@github.com/owner/repo",
        "https://github.com:8080/owner/repo",
        "https://example.com/owner/repo",
        "https://github.com/owner/repo/blob/main/README.md",
        "https://github.com/owner/repo/tree/main/a%2Fb",
    ] {
        assert!(matches!(
            GitHubSource::parse(url),
            Err(GitHubError::InvalidUrl)
        ));
    }
}

#[test]
fn imports_a_selected_folder_and_records_the_pinned_commit_and_attachments() {
    let source =
        GitHubSource::parse("https://github.com/owner/repo/blob/main/weekly-digest/SKILL.md")
            .unwrap();
    let items = json!([
        {"path": "helpers", "mode": "040000", "type": "tree", "sha": FOLDER},
        {"path": "helpers/café.bin", "mode": "100755", "type": "blob", "sha": "046f393ee9d8a6a0754b8ddadce727b4ce35f272", "size": 3},
        manifest_node(),
    ]);
    let package = download(&source, |url, limit| {
        let response = match (url.host_str().unwrap(), url.path(), url.query()) {
            ("api.github.com", "/repos/owner/repo/commits/main", None) => commit_response(),
            ("api.github.com", path, None) if path.ends_with(ROOT) => {
                json_bytes(json!({"truncated": false, "tree": [
                    {"path": "weekly-digest", "type": "tree", "mode": "040000", "sha": FOLDER}
                ]}))
            }
            ("api.github.com", path, Some("recursive=1")) if path.ends_with(FOLDER) => {
                json_bytes(json!({"truncated": false, "tree": items}))
            }
            ("raw.githubusercontent.com", path, None) => {
                let prefix = format!("/owner/repo/{COMMIT}/weekly-digest/");
                match path.strip_prefix(&prefix) {
                    Some("SKILL.md") => DOCUMENT.to_vec(),
                    Some("helpers/caf%C3%A9.bin") => vec![0, 255, 1],
                    _ => panic!("unexpected raw path {path}"),
                }
            }
            _ => panic!("unexpected request {url}"),
        };
        assert!(response.len() <= limit);
        Ok(response)
    })
    .unwrap();

    let temporary = tempfile::tempdir().unwrap();
    let database = temporary.path().join("catalog.sqlite3");
    let catalog = SkillCatalog::open(&database).unwrap();
    let id = save_github_package(&catalog, &package).unwrap();
    drop(catalog);
    let catalog = SkillCatalog::open(&database).unwrap();
    assert_eq!(
        catalog.github_package_commit(id).unwrap().as_deref(),
        Some(COMMIT)
    );
    assert_eq!(
        catalog.skill(id).unwrap().unwrap().source,
        SkillSource::GitHub("https://github.com/owner/repo/tree/main/weekly-digest".into())
    );
    assert_eq!(
        catalog.package_entries(id).unwrap(),
        vec![
            PackageEntry {
                relative_path: "SKILL.md".into(),
                contents: Some(DOCUMENT.to_vec()),
                executable: false
            },
            PackageEntry {
                relative_path: "helpers".into(),
                contents: None,
                executable: false
            },
            PackageEntry {
                relative_path: "helpers/café.bin".into(),
                contents: Some(vec![0, 255, 1]),
                executable: true
            },
        ]
    );
}

#[test]
fn resolves_the_default_branch_and_rejects_an_incomplete_tree() {
    let source = GitHubSource::parse("https://github.com/owner/repo").unwrap();
    let mut requested = Vec::new();
    let result = download(&source, |url, _| {
        requested.push(url.clone());
        Ok(match url.path() {
            "/repos/owner/repo" => json_bytes(json!({"default_branch": "custom/default"})),
            "/repos/owner/repo/commits/custom%2Fdefault" => commit_response(),
            path if path.ends_with(ROOT) && url.query() == Some("recursive=1") => {
                json_bytes(json!({"truncated": true, "tree": [manifest_node()]}))
            }
            _ => panic!("unexpected request {url}"),
        })
    });
    assert!(matches!(result, Err(GitHubError::InvalidResponse)));
    assert_eq!(requested.len(), 3);
}

#[test]
fn invalid_package_entries_stop_before_fetching_any_attachments() {
    let source = GitHubSource::parse("https://github.com/owner/repo/tree/main").unwrap();
    for invalid in [
        json!({"path": "link", "mode": "120000", "type": "blob", "sha": FOLDER, "size": 2}),
        json!({"path": "module", "mode": "160000", "type": "commit", "sha": FOLDER}),
        json!({"path": "skill.md", "mode": "100644", "type": "blob", "sha": FOLDER, "size": 2}),
        json!({"path": "missing/file", "mode": "100644", "type": "blob", "sha": FOLDER, "size": 2}),
        json!({"path": "oversize", "mode": "100644", "type": "blob", "sha": FOLDER, "size": MAX_PACKAGE_BYTES}),
    ] {
        let nodes = serde_json::from_value(json!([manifest_node(), invalid])).unwrap();
        let result = collect_entries(&source, COMMIT, nodes, &mut |url, _| {
            panic!("unexpected request {url}")
        });
        assert!(matches!(
            result,
            Err(GitHubError::InvalidAttachment(_) | GitHubError::TooLarge)
        ));
    }
    let nodes = serde_json::from_value(json!([manifest_node()])).unwrap();
    assert!(matches!(
        collect_entries(&source, COMMIT, nodes, &mut |_, _| Ok(vec![])),
        Err(GitHubError::InvalidResponse)
    ));
}

#[test]
fn rejects_same_size_content_changes_and_bad_object_metadata() {
    let source = GitHubSource::parse("https://github.com/owner/repo/tree/main").unwrap();
    let mut manifest = DOCUMENT.to_vec();
    manifest[4] = b'N';
    let nodes = serde_json::from_value(json!([manifest_node()])).unwrap();
    assert!(matches!(
        collect_entries(&source, COMMIT, nodes, &mut |_, _| Ok(manifest.clone())),
        Err(GitHubError::IntegrityMismatch(path)) if path == "SKILL.md"
    ));

    for invalid_id in ["invalid".to_owned(), "a".repeat(64)] {
        let mut node = manifest_node();
        node["sha"] = json!(invalid_id);
        let nodes = serde_json::from_value(json!([node])).unwrap();
        assert!(matches!(
            collect_entries(&source, COMMIT, nodes, &mut |url, _| panic!(
                "Unexpected {url}"
            )),
            Err(GitHubError::InvalidResponse)
        ));
    }
}

fn commit_response() -> Vec<u8> {
    json_bytes(json!({"sha": COMMIT, "commit": {"tree": {"sha": ROOT}}}))
}

fn manifest_node() -> Value {
    json!({"path": "SKILL.md", "mode": "100644", "type": "blob", "sha": "b9ade0d47d0bf3bca315c02a68e987bf01617540", "size": DOCUMENT.len()})
}

fn json_bytes(value: Value) -> Vec<u8> {
    serde_json::to_vec(&value).unwrap()
}
