use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

mod claude_code;
mod codex;
mod detection;
mod gemini_cli;

pub use detection::{detect_on_path, DetectedPlatform};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Platform {
    Codex,
    ClaudeCode,
    GeminiCli,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    User,
    Workspace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SkillOwner {
    pub platform: Platform,
    pub scope: Scope,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillRoot {
    pub path: PathBuf,
    pub owners: BTreeSet<SkillOwner>,
}

type RootMap = BTreeMap<PathBuf, BTreeSet<SkillOwner>>;

pub fn skill_roots(
    home: &Path,
    workspace: Option<&Path>,
    codex_home: Option<&Path>,
) -> Vec<SkillRoot> {
    let mut roots = RootMap::new();
    codex::add_roots(&mut roots, home, codex_home, workspace);
    claude_code::add_roots(&mut roots, home, workspace);
    gemini_cli::add_roots(&mut roots, home, workspace);
    roots
        .into_iter()
        .map(|(path, owners)| SkillRoot { path, owners })
        .collect()
}

fn add(roots: &mut RootMap, base: &Path, relative: &str, platform: Platform, scope: Scope) {
    if base.is_absolute() {
        roots
            .entry(base.join(relative))
            .or_default()
            .insert(SkillOwner { platform, scope });
    }
}
