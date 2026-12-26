use serde::Serialize;
use serde_json::{Map, Value};

use crate::{
    core::installation::validate_target_skill, domain::skill::SkillManifest, platform::Platform,
    storage::PackageEntry,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Issue {
    message: String,
    path: String,
    pub(super) blocks_export: bool,
}

impl Issue {
    fn new(path: &str, message: impl Into<String>, blocks_export: bool) -> Self {
        Self {
            message: message.into(),
            path: path.into(),
            blocks_export,
        }
    }
}

pub(super) fn inspect(
    manifest: &SkillManifest,
    fields: &Map<String, Value>,
    entries: &[PackageEntry],
    target: Platform,
) -> Vec<Issue> {
    let mut issues = Vec::new();
    if validate_target_skill(manifest, target).is_err() {
        issues.push(Issue::new(
            "SKILL.md",
            "目前名稱無法用於目標平台的 Skill 資料夾。",
            true,
        ));
    }
    for (field, value) in fields {
        let message = match field.as_str() {
            "name" | "description" | "compatibility" => continue,
            "license" | "argument-hint" if value.is_string() => continue,
            "metadata"
                if value
                    .as_object()
                    .is_some_and(|entries| entries.values().all(Value::is_string)) =>
            {
                continue
            }
            "allowed-tools"
                if target == Platform::ClaudeCode
                    && (value.is_string() || plain_tool_list(value).is_some()) =>
            {
                continue
            }
            "allowed-tools" => "目標平台的工具授權方式或宣告語法需要人工確認。",
            "license" | "metadata" => "欄位的值不符合 Agent Skills 共用格式。",
            _ => "欄位沒有確認可安全轉換的對應設定。",
        };
        issues.push(Issue::new("SKILL.md", format!("{field} · {message}"), true));
    }
    if manifest.compatibility.is_some() {
        issues.push(Issue::new(
            "SKILL.md",
            "套件有宣告執行環境需求，請依原文核對目標環境。",
            false,
        ));
    }
    if target != Platform::Codex
        && entries.iter().any(|entry| {
            entry.contents.is_some()
                && ["agents/openai.yaml", "agents/openai.yml"]
                    .iter()
                    .any(|path| entry.relative_path.eq_ignore_ascii_case(path))
        })
    {
        issues.push(Issue::new(
            "agents/openai.yaml",
            "Codex 專用設定可能包含啟用政策或依賴，需要人工調整。",
            true,
        ));
    }
    if target != Platform::ClaudeCode {
        if let Some(path) = first_text_match(
            entries,
            &[
                "${CLAUDE_SKILL_DIR}",
                "${CLAUDE_PLUGIN_ROOT}",
                "${CLAUDE_PROJECT_DIR}",
                "$ARGUMENTS",
                "!\x60",
            ],
        ) {
            issues.push(Issue::new(
                path,
                "可能使用 Claude Code 的路徑變數、參數或動態內容語法。",
                true,
            ));
        }
    }
    for (platform, path, windows_path) in [
        (Platform::Codex, ".agents/skills/", ".agents\\skills\\"),
        (Platform::ClaudeCode, ".claude/skills/", ".claude\\skills\\"),
        (Platform::GeminiCli, ".gemini/skills/", ".gemini\\skills\\"),
    ] {
        if platform != target && !(platform == Platform::Codex && target == Platform::GeminiCli) {
            if let Some(source) = first_text_match(entries, &[path, windows_path]) {
                issues.push(Issue::new(
                    source,
                    format!("參照 {path}，請核對目標平台的路徑。"),
                    false,
                ));
            }
        }
    }
    if let Some(path) = entries.iter().find(|entry| {
        entry.contents.is_some()
            && matches!(
                entry.relative_path.rsplit('/').next().unwrap_or_default(),
                "requirements.txt"
                    | "pyproject.toml"
                    | "package.json"
                    | "Cargo.toml"
                    | "Gemfile"
                    | "go.mod"
            )
    }) {
        issues.push(Issue::new(
            &path.relative_path,
            "找到依賴清單，請確認目標機器的執行環境。",
            false,
        ));
    }
    issues
}

pub(super) fn plain_tool_list(value: &Value) -> Option<String> {
    let tools = value.as_array()?;
    if tools.is_empty() {
        return None;
    }
    let mut names = Vec::new();
    for tool in tools {
        let name = tool.as_str()?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        names.push(name);
    }
    Some(names.join(" "))
}

fn first_text_match<'a>(entries: &'a [PackageEntry], patterns: &[&str]) -> Option<&'a str> {
    entries.iter().find_map(|entry| {
        let bytes = entry.contents.as_deref()?;
        if bytes.len() > 1024 * 1024 || bytes.contains(&0) {
            return None;
        }
        let text = std::str::from_utf8(bytes).ok()?;
        patterns
            .iter()
            .any(|pattern| text.contains(pattern))
            .then_some(entry.relative_path.as_str())
    })
}
