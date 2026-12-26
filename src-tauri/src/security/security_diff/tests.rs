use super::*;
use crate::security::static_scan::Rule;

fn file(path: &str, data: &str, executable: bool) -> PackageEntry {
    PackageEntry {
        relative_path: path.into(),
        contents: Some(data.as_bytes().to_vec()),
        executable,
    }
}

#[test]
fn compares_only_changes_and_ignores_findings_that_move_within_a_file() {
    let before = [
        file("SKILL.md", "---\nallowed-tools: Bash\n---\n", false),
        file("tools.py", "import subprocess\n", false),
        file("run", "fixture command\n", false),
        file("old.txt", "removed file\n", false),
    ];
    let after = [
        file("run", "fixture command\n", true),
        file("SKILL.md", "---\nallowed-tools: WebFetch\n---\n", false),
        file("new.txt", "added file\n", false),
        file("tools.py", "# moved example\nimport subprocess\n", false),
    ];
    let diff = compare_entries(&before, &after);
    assert_eq!(diff.file_count, 5);
    assert_eq!(diff.finding_count, 3);
    assert!(diff
        .files
        .iter()
        .any(|row| row.path == "run" && row.executable_changed));
    assert!(diff
        .files
        .iter()
        .any(|row| row.path == "new.txt" && row.change == Change::Added));
    assert!(diff
        .files
        .iter()
        .any(|row| row.path == "old.txt" && row.change == Change::Removed));
    assert_eq!(diff.findings[0].finding.rule, Rule::DeclaredNetwork);
    assert_eq!(diff.findings[0].change, Change::Added);
    assert_eq!(diff.findings[1].finding.rule, Rule::DeclaredShell);
    assert_eq!(diff.findings[1].change, Change::Removed);
    assert_eq!(diff.findings[2].finding.rule, Rule::ScriptFile);
    let report = serde_json::to_string(&diff).unwrap();
    assert!(!report.contains("fixture command"));
    assert!(!report.contains("WebFetch"));
    assert!(!report.contains("moved example"));
}

#[test]
fn caps_each_output_list_but_still_counts_changes() {
    let files = (0..MAX_ITEMS + 3)
        .map(|index| file(&format!("fixture-{index:03}.py"), "pass\n", false))
        .collect::<Vec<_>>();
    let diff = compare_entries(&[], &files);
    assert_eq!(diff.files.len(), MAX_ITEMS);
    assert_eq!(diff.findings.len(), MAX_ITEMS);
    assert_eq!(diff.file_count, MAX_ITEMS + 3);
    assert_eq!(diff.finding_count, MAX_ITEMS + 3);
    assert_eq!(compare_entries(&files, &files).file_count, 0);
}
