use serde::Serialize;
use thiserror::Error;

use crate::storage::{CatalogError, PackageEntry, SkillCatalog};

use super::permissions::{declared_tools, Access};
use super::prompt_injection::{instruction_override, internal_disclosure};

const MAX_TEXT_BYTES: usize = 1024 * 1024;
const MAX_FINDINGS: usize = 200;

#[derive(Debug, Error)]
pub(crate) enum ScanError {
    #[error("請先將完整 Skill 套件匯入本機匯入庫。")]
    MissingPackage,
    #[error(transparent)]
    Catalog(#[from] CatalogError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Rule {
    ProgramFile,
    ScriptFile,
    ProcessLaunch,
    DynamicCode,
    CredentialFile,
    PrivateKeyMaterial,
    CredentialAssignment,
    InstructionOverride,
    InternalDisclosure,
    DeclaredFileRead,
    DeclaredFileWrite,
    DeclaredNetwork,
    DeclaredShell,
    DeclaredOtherTool,
    InferredFileRead,
    InferredFileWrite,
    InferredNetwork,
    InferredShell,
}

#[derive(Debug, Serialize)]
pub(crate) struct Finding {
    pub(crate) rule: Rule,
    path: String,
    line: Option<usize>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StaticReport {
    version: Option<i64>,
    pub(crate) files: usize,
    pub(crate) text_scanned: usize,
    pub(crate) findings: Vec<Finding>,
    truncated: bool,
}

impl StaticReport {
    fn add(&mut self, rule: Rule, path: &str, line: Option<usize>) {
        if self.findings.len() >= MAX_FINDINGS {
            self.truncated = true;
            return;
        }
        self.findings.push(Finding {
            rule,
            path: path.into(),
            line,
        });
    }
}

/// Scan one SQLite snapshot. Findings contain locations and rule identifiers only.
pub(crate) fn scan_saved_skill(catalog: &SkillCatalog, id: i64) -> Result<StaticReport, ScanError> {
    let (_, entries, version) = catalog.sync_package(id)?.ok_or(ScanError::MissingPackage)?;
    if !entries
        .iter()
        .any(|entry| entry.relative_path == "SKILL.md" && entry.contents.is_some())
    {
        return Err(ScanError::MissingPackage);
    }
    Ok(scan_entries(&entries, version))
}

pub(crate) fn scan_entries(entries: &[PackageEntry], version: Option<i64>) -> StaticReport {
    let mut report = StaticReport {
        version,
        ..Default::default()
    };
    for entry in entries {
        let Some(contents) = &entry.contents else {
            continue;
        };
        report.files += 1;
        let path = &entry.relative_path;
        let name = path
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let ext = name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .unwrap_or_default();
        let program = matches!(
            ext,
            "exe" | "dll" | "msi" | "com" | "scr" | "so" | "dylib" | "appimage"
        );
        let script = matches!(
            ext,
            "sh" | "bash"
                | "zsh"
                | "ps1"
                | "cmd"
                | "bat"
                | "py"
                | "js"
                | "mjs"
                | "cjs"
                | "ts"
                | "vbs"
                | "rb"
                | "pl"
                | "php"
        );
        let executable_script = script || entry.executable || contents.starts_with(b"#!");
        if program {
            report.add(Rule::ProgramFile, path, None);
        } else if executable_script {
            report.add(Rule::ScriptFile, path, None);
        }
        if credential_filename(&name, ext) {
            report.add(Rule::CredentialFile, path, None);
        }
        if program || contents.len() > MAX_TEXT_BYTES || contents.contains(&0) {
            continue;
        }
        let Ok(text) = std::str::from_utf8(contents) else {
            continue;
        };
        report.text_scanned += 1;
        if path == "SKILL.md" {
            for access in declared_tools(text) {
                let rule = match access {
                    Access::FileRead => Rule::DeclaredFileRead,
                    Access::FileWrite => Rule::DeclaredFileWrite,
                    Access::Network => Rule::DeclaredNetwork,
                    Access::Shell => Rule::DeclaredShell,
                    Access::OtherTool => Rule::DeclaredOtherTool,
                };
                report.add(rule, path, None);
            }
        }
        scan_text(&mut report, path, &name, ext, executable_script, text);
    }
    report
}

fn credential_filename(name: &str, ext: &str) -> bool {
    let env = name == ".env"
        || (name.starts_with(".env.") && !matches!(ext, "example" | "sample" | "template"));
    env || matches!(
        name,
        "credentials.json" | ".netrc" | "id_rsa" | "id_ed25519"
    ) || matches!(ext, "p12" | "pfx" | "key")
}

fn scan_text(
    report: &mut StaticReport,
    path: &str,
    name: &str,
    ext: &str,
    script: bool,
    text: &str,
) {
    let mut private_key = None;
    let mut credential = None;
    let mut process = None;
    let mut dynamic = None;
    let mut override_line = None;
    let mut disclosure_line = None;
    let mut inferred = [
        (Access::FileRead, Rule::InferredFileRead, None),
        (Access::FileWrite, Rule::InferredFileWrite, None),
        (Access::Network, Rule::InferredNetwork, None),
        (Access::Shell, Rule::InferredShell, None),
    ];
    for (offset, text) in text.lines().enumerate() {
        let line = offset + 1;
        let trimmed = text.trim();
        let lower = trimmed.to_ascii_lowercase();
        if override_line.is_none() && instruction_override(&lower) {
            override_line = Some(line);
        }
        if disclosure_line.is_none() && internal_disclosure(&lower) {
            disclosure_line = Some(line);
        }
        if private_key.is_none()
            && lower.contains("-----begin ")
            && lower.contains("private key-----")
        {
            private_key = Some(line);
        }
        if trimmed.starts_with(['#', ';']) || trimmed.starts_with("//") {
            continue;
        }
        if script {
            for (access, _, found_line) in &mut inferred {
                if found_line.is_none() && access.inferred_from(&lower) {
                    *found_line = Some(line);
                }
            }
        }
        if credential.is_none()
            && credential_assignment(
                &lower,
                name.starts_with(".env") || matches!(ext, "ini" | "toml" | "yaml" | "yml"),
            )
        {
            credential = Some(line);
        }
        if script
            && process.is_none()
            && [
                "child_process",
                "subprocess",
                "os.system",
                "start-process",
                "shell.application",
            ]
            .iter()
            .any(|pattern| lower.contains(pattern))
        {
            process = Some(line);
        }
        if script
            && dynamic.is_none()
            && (["eval", "exec", "invoke-expression"]
                .iter()
                .any(|name| has_call(&lower, name))
                || lower.starts_with("invoke-expression "))
        {
            dynamic = Some(line);
        }
    }
    for (rule, line) in [
        (Rule::PrivateKeyMaterial, private_key),
        (Rule::CredentialAssignment, credential),
        (Rule::ProcessLaunch, process),
        (Rule::DynamicCode, dynamic),
        (Rule::InstructionOverride, override_line),
        (Rule::InternalDisclosure, disclosure_line),
    ]
    .into_iter()
    .chain(inferred.into_iter().map(|(_, rule, line)| (rule, line)))
    {
        if let Some(line) = line {
            report.add(rule, path, Some(line));
        }
    }
}

fn has_call(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(start, _)| {
        text.as_bytes()[..start]
            .last()
            .is_none_or(|&byte| !byte.is_ascii_alphanumeric() && byte != b'_')
            && text[start + name.len()..].trim_start().starts_with('(')
    })
}

fn credential_assignment(line: &str, allow_unquoted: bool) -> bool {
    let Some(split) = line.find(['=', ':']) else {
        return false;
    };
    let key = line[..split]
        .trim()
        .trim_start_matches("export ")
        .trim_matches(['"', '\'']);
    if !matches!(
        key,
        "api_key" | "access_token" | "secret_key" | "password" | "private_key"
    ) {
        return false;
    }
    let field = line[split + 1..].trim();
    let value = if let Some(quote) = field.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        field[1..]
            .split_once(quote)
            .map(|(value, _)| value)
            .unwrap_or_default()
    } else if allow_unquoted {
        field.split_whitespace().next().unwrap_or_default()
    } else {
        return false;
    };
    value.len() >= 8
        && !value.starts_with(['$', '<', '{'])
        && !["example", "placeholder", "changeme", "replace_me", "your_"]
            .iter()
            .any(|prefix| value.starts_with(prefix))
}

#[cfg(test)]
mod tests;
