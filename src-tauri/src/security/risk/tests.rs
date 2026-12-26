use super::*;

fn file(path: &str, contents: impl Into<Vec<u8>>) -> PackageEntry {
    PackageEntry {
        relative_path: path.into(),
        contents: Some(contents.into()),
        executable: false,
    }
}

#[test]
fn counts_overlapping_rules_once_per_category_and_preserves_coverage() {
    let value = "fixture-content-70417";
    let assessment = assess(&[
        file("SKILL.md", "---\nallowed-tools: Bash WebFetch Write\n---\n"),
        file(
            "helpers/tool.py",
            "import subprocess\nimport requests\nrequests.get(address)\n",
        ),
        file(".env", format!("{}={value}\n", "api_key")),
        file("assets/data.bin", [0, 255, 1]),
    ]);
    assert_eq!(assessment.score, 95);
    assert_eq!(assessment.level, Level::High);
    assert_eq!((assessment.files, assessment.text_scanned), (4, 3));
    assert_eq!(assessment.contributions.len(), 4);
    assert_eq!(assessment.contributions[0].category, Category::Credentials);
    assert_eq!(assessment.findings[0].rule, Rule::CredentialAssignment);
    let json = serde_json::to_string(&assessment).unwrap();
    assert!(!json.contains(value));
    assert!(!json.contains("requests.get"));

    let only_binary = assess(&[file("assets/data.bin", [0, 255, 1])]);
    assert_eq!(only_binary.score, 0);
    assert_eq!(only_binary.level, Level::NoFindings);
    assert_eq!((only_binary.files, only_binary.text_scanned), (1, 0));
}

#[test]
fn includes_later_high_priority_findings_when_the_display_is_full() {
    let mut entries = (0..MAX_FINDINGS + 1)
        .map(|index| file(&format!("helper-{index:03}.py"), "pass\n"))
        .collect::<Vec<_>>();
    entries.push(file(
        "z-review.env",
        format!("{}=\"{}\"\n", "api_key", "fixture-content-1100"),
    ));
    let assessment = assess(&entries);
    assert_eq!(assessment.score, 53);
    assert_eq!(assessment.finding_count, MAX_FINDINGS + 2);
    assert_eq!(assessment.findings.len(), MAX_FINDINGS);
    assert_eq!(assessment.findings[0].rule, Rule::CredentialAssignment);
}
