use serde_json::Value;

use crate::core::parser::manifest_fields;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    FileRead,
    FileWrite,
    Network,
    Shell,
    OtherTool,
}

impl Access {
    pub(super) fn inferred_from(self, lower: &str) -> bool {
        let patterns: &[&str] = match self {
            Self::FileRead => &[
                "readfile(",
                "readfilesync(",
                "read_text(",
                "read_bytes(",
                "get-content ",
                "get-childitem ",
                "read_to_string(",
            ],
            Self::FileWrite => &[
                "writefile(",
                "writefilesync(",
                "write_text(",
                "write_bytes(",
                "set-content ",
                "out-file ",
                "remove-item ",
            ],
            Self::Network => &[
                "fetch(",
                "requests.get(",
                "requests.post(",
                "urllib.request",
                "httpx.",
                "invoke-webrequest ",
                "invoke-restmethod ",
                "curl ",
                "wget ",
            ],
            Self::Shell => &[
                "child_process",
                "subprocess",
                "os.system(",
                "start-process ",
                "shell.application",
            ],
            Self::OtherTool => return false,
        };
        patterns.iter().any(|pattern| {
            lower.match_indices(pattern).any(|(start, _)| {
                lower.as_bytes()[..start]
                    .last()
                    .is_none_or(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_')
            })
        })
    }
}

pub(super) fn declared_tools(manifest: &str) -> Vec<Access> {
    let Ok(fields) = manifest_fields(manifest) else {
        return Vec::new();
    };
    let mut access = Vec::new();
    match fields.get("allowed-tools") {
        Some(Value::String(tools)) => collect_tools(tools, &mut access),
        Some(Value::Array(tools)) => {
            for entry in tools.iter().filter_map(Value::as_str) {
                collect_tools(entry, &mut access);
            }
        }
        _ => {}
    }
    access
}

// Keep a scoped entry together so words inside its arguments are not tool names.
fn collect_tools(tools: &str, access: &mut Vec<Access>) {
    let mut start = 0;
    let mut depth: usize = 0;
    for (index, character) in tools.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            character if depth == 0 && (character.is_ascii_whitespace() || character == ',') => {
                add_tool(&tools[start..index], access);
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    add_tool(&tools[start..], access);
}

fn add_tool(tool: &str, access: &mut Vec<Access>) {
    let name = tool.split('(').next().unwrap_or_default();
    let kind = match name {
        "" => return,
        "Read" | "Grep" | "Glob" | "NotebookRead" => Access::FileRead,
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => Access::FileWrite,
        "WebFetch" | "WebSearch" => Access::Network,
        "Bash" | "PowerShell" => Access::Shell,
        _ => Access::OtherTool,
    };
    if !access.contains(&kind) {
        access.push(kind);
    }
}
