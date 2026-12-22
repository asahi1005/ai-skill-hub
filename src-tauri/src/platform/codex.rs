use std::path::Path;

use super::{add, Platform::Codex, RootMap, Scope::*};

pub(super) fn add_roots(
    roots: &mut RootMap,
    home: &Path,
    codex_home: Option<&Path>,
    workspace: Option<&Path>,
) {
    add(roots, home, ".agents/skills", Codex, User);
    add(roots, home, ".codex/skills", Codex, User);
    add(roots, home, ".codex/skills/.system", Codex, User);
    if let Some(codex_home) = codex_home {
        add(roots, codex_home, "skills", Codex, User);
        add(roots, codex_home, "skills/.system", Codex, User);
    }
    if let Some(workspace) = workspace {
        add(roots, workspace, ".agents/skills", Codex, Workspace);
    }
}
