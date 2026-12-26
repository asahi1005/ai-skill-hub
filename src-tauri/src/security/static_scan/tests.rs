use super::*;

fn file(path: &str, contents: impl Into<Vec<u8>>) -> PackageEntry {
    PackageEntry {
        relative_path: path.into(),
        contents: Some(contents.into()),
        executable: false,
    }
}

#[test]
fn detects_defensive_signals_without_serializing_sensitive_values() {
    let value = "fixture-data-842330";
    let sample = format!("# sample fixture\n{} = {:?}\n", "api_key", value);
    let report = scan_entries(
        &[
            file("SKILL.md", "Overview"),
            file(
                "scripts/sample.py",
                "import subprocess\nresult = eval(expression)\n",
            ),
            file("config/.env", sample),
            file("assets/sample.exe", [0, 255, 42]),
        ],
        Some(17),
    );
    assert_eq!((report.files, report.text_scanned), (4, 3));
    assert!(report
        .findings
        .iter()
        .any(|item| item.rule == Rule::ScriptFile));
    assert!(report
        .findings
        .iter()
        .any(|item| item.rule == Rule::ProcessLaunch && item.line == Some(1)));
    assert!(report
        .findings
        .iter()
        .any(|item| item.rule == Rule::DynamicCode && item.line == Some(2)));
    assert!(report
        .findings
        .iter()
        .any(|item| item.rule == Rule::CredentialFile && item.path == "config/.env"));
    assert!(report
        .findings
        .iter()
        .any(|item| item.rule == Rule::CredentialAssignment && item.line == Some(2)));
    assert!(report
        .findings
        .iter()
        .any(|item| item.rule == Rule::ProgramFile && item.path == "assets/sample.exe"));
    let response = serde_json::to_string(&report).unwrap();
    assert!(!response.contains(value));
    assert!(!response.contains("result ="));
}

#[test]
fn reports_key_markers_and_ignores_sample_placeholders_and_unrelated_identifiers() {
    let marker = ["-----BEGIN ", "PRIVATE KEY", "-----"].concat();
    let entries = [
        file("archive/key.txt", format!("Document\n{marker}\n")),
        file(
            ".env.example",
            format!("{}={}\n", "api_key", "placeholder-value"),
        ),
        file("sample.py", "# eval(one)\nreeval(other)\n"),
    ];
    let report = scan_entries(&entries, None);
    assert_eq!(report.findings.len(), 2);
    assert_eq!(report.findings[0].rule, Rule::PrivateKeyMaterial);
    assert_eq!(report.findings[0].line, Some(2));
    assert_eq!(report.findings[1].rule, Rule::ScriptFile);
}

#[test]
fn bounds_text_processing_and_output_but_keeps_coverage_counts() {
    let mut entries = (0..205)
        .map(|index| file(&format!("script-{index}.py"), "print(1)"))
        .collect::<Vec<_>>();
    entries.push(file("large.txt", vec![b'x'; MAX_TEXT_BYTES + 1]));
    entries.push(file("binary.dat", [0, 255, 42]));
    let report = scan_entries(&entries, None);
    assert_eq!(report.findings.len(), MAX_FINDINGS);
    assert!(report.truncated);
    assert_eq!((report.files, report.text_scanned), (207, 205));
}

#[test]
fn scans_the_saved_version_without_changing_the_catalog() {
    use crate::core::import::import_local_folder;
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("review-fixture");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(
        folder.join("SKILL.md"),
        "---\nname: review-fixture\ndescription: Synthetic review fixture\n---\n",
    )
    .unwrap();
    std::fs::write(folder.join("helper.py"), "print(1)").unwrap();
    let catalog = SkillCatalog::open(":memory:").unwrap();
    let id = import_local_folder(&catalog, &folder).unwrap();
    assert!(matches!(
        scan_saved_skill(&catalog, id + 1),
        Err(ScanError::MissingPackage)
    ));
    let before = catalog.sync_package(id).unwrap();
    let report = scan_saved_skill(&catalog, id).unwrap();
    assert_eq!(report.version, before.as_ref().unwrap().2);
    assert_eq!(report.findings.len(), 1);
    assert_eq!(catalog.sync_package(id).unwrap(), before);
}
