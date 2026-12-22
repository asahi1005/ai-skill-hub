use std::path::Path;

use super::{add, Platform::GeminiCli, RootMap, Scope::*};

pub(super) fn add_roots(roots: &mut RootMap, home: &Path, workspace: Option<&Path>) {
    for relative in [".agents/skills", ".gemini/skills"] {
        add(roots, home, relative, GeminiCli, User);
        if let Some(workspace) = workspace {
            add(roots, workspace, relative, GeminiCli, Workspace);
        }
    }
}
