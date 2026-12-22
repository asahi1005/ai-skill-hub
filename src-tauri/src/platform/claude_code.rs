use std::path::Path;

use super::{add, Platform::ClaudeCode, RootMap, Scope::*};

pub(super) fn add_roots(roots: &mut RootMap, home: &Path, workspace: Option<&Path>) {
    add(roots, home, ".claude/skills", ClaudeCode, User);
    if let Some(workspace) = workspace {
        add(roots, workspace, ".claude/skills", ClaudeCode, Workspace);
    }
}
