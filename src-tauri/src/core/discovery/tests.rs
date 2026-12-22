use super::*;
use crate::platform::{detect_on_path, skill_roots, Platform, Scope};

fn fixture(root: &Path, relative: &str, text: impl AsRef<[u8]>) {
    let file = root.join(relative);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn valid(name: &str) -> String {
    format!("---\nname: {name}\ndescription: 繁體中文描述。\n---\n# Instructions\n")
}

#[test]
fn discovers_user_workspace_and_custom_roots_and_combines_shared_owners() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let workspace = temp.path().join("project");
    let custom = temp.path().join("custom-codex");
    fixture(&home, ".agents/skills/shared/SKILL.md", valid("shared"));
    fixture(&home, ".claude/skills/notes/SKILL.md", valid("notes"));
    fixture(&home, ".gemini/skills/SKILL.md", valid("gemini-root"));
    fixture(
        &workspace,
        ".agents/skills/project-skill/SKILL.md",
        valid("project-skill"),
    );
    fixture(
        &workspace,
        ".claude/skills/workspace-notes/SKILL.md",
        valid("workspace-notes"),
    );
    fixture(
        &custom,
        "skills/.system/native-tool/SKILL.md",
        valid("native-tool"),
    );
    fixture(&home, ".agents/skills/other/deep/SKILL.md", valid("deep"));
    fixture(&home, ".agents/skills/.hidden/SKILL.md", valid("hidden"));
    fixture(&workspace, "elsewhere/SKILL.md", valid("outside"));
    let report = discover_skills(&skill_roots(&home, Some(&workspace), Some(&custom)));

    assert!(report.issues.is_empty());
    assert_eq!(report.skills.len(), 6);
    let owners = |name| {
        &report
            .skills
            .iter()
            .find(|skill| skill.manifest.name == name)
            .unwrap()
            .owners
    };
    assert_eq!(
        *owners("shared"),
        [
            SkillOwner {
                platform: Platform::Codex,
                scope: Scope::User
            },
            SkillOwner {
                platform: Platform::GeminiCli,
                scope: Scope::User
            }
        ]
        .into()
    );
    assert!(owners("project-skill")
        .iter()
        .all(|owner| owner.scope == Scope::Workspace));
    assert_eq!(
        *owners("native-tool"),
        [SkillOwner {
            platform: Platform::Codex,
            scope: Scope::User
        }]
        .into()
    );
}

#[test]
fn invalid_skills_are_reported_without_dropping_healthy_entries() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    fixture(home, ".agents/skills/healthy/SKILL.md", valid("healthy"));
    fixture(
        home,
        ".agents/skills/wrong-folder/SKILL.md",
        valid("other-name"),
    );
    fixture(home, ".agents/skills/bad-utf8/SKILL.md", [0xff]);
    fixture(
        home,
        ".agents/skills/oversized/SKILL.md",
        vec![b'a'; MAX_MANIFEST_BYTES + 1],
    );
    let report = discover_skills(&skill_roots(home, None, None));
    assert_eq!(report.skills.len(), 1);
    assert_eq!(report.issues.len(), 3);
    assert!(report.issues.iter().any(|issue| matches!(
        issue.error,
        DiscoveryError::Parse(ParseError::DirectoryMismatch)
    )));
    assert!(report
        .issues
        .iter()
        .any(|issue| matches!(issue.error, DiscoveryError::Parse(ParseError::TooLarge))));
    assert!(report
        .issues
        .iter()
        .any(|issue| matches!(issue.error, DiscoveryError::InvalidUtf8)));
}

#[test]
fn parses_bom_crlf_and_multiline_yaml_and_rejects_invalid_fields() {
    let source = || SkillSource::Local("fixtures/SKILL.md".into());
    let parsed = parse_skill(
        "\u{feff}---\r\nname: hello\r\ndescription: >-\r\n  line one\r\n  line two\r\ncompatibility: no\r\n---\r\n# Markdown\r\n",
        source(),
        Some("hello"),
    ).unwrap();
    assert_eq!(parsed.description, "line one line two");
    assert_eq!(parsed.compatibility.as_deref(), Some("no"));
    assert_eq!(
        parse_skill("---\nname: hello\ndescription: true\n---", source(), None),
        Err(ParseError::InvalidField("description"))
    );
    assert_eq!(
        parse_skill(
            "---\nname: hello\nname: other\ndescription: valid\n---",
            source(),
            None
        ),
        Err(ParseError::InvalidFrontmatter)
    );
    assert_eq!(
        parse_skill("---\nname: hello\ndescription: valid", source(), None),
        Err(ParseError::MissingFrontmatter)
    );
}

#[test]
fn detects_command_paths_without_executing_them() {
    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join("bin");
    let filenames = if cfg!(windows) {
        ["codex.cmd", "gemini.exe"]
    } else {
        ["codex", "gemini"]
    };
    for filename in filenames {
        fixture(&bin, filename, "this file is intentionally not a CLI");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(bin.join(filename), fs::Permissions::from_mode(0o700)).unwrap();
        }
    }
    let commands = detect_on_path(&[PathBuf::from("."), bin]);
    assert_eq!(
        commands
            .iter()
            .map(|entry| entry.platform)
            .collect::<Vec<_>>(),
        [Platform::Codex, Platform::GeminiCli]
    );
    assert!(commands.iter().all(|entry| entry.executable.is_absolute()));
}
