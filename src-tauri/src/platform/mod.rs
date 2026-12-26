use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

mod claude_code;
mod codex;
mod detection;
mod gemini_cli;

pub use detection::{detect_on_path, DetectedPlatform};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    Codex,
    ClaudeCode,
    GeminiCli,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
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

/// A platform's writable Skill directory in an explicitly selected user or workspace scope.
#[derive(Debug, Clone)]
pub struct InstallationTarget<'a> {
    pub(crate) platform: Platform,
    pub(crate) base: &'a Path,
    pub(crate) relative_root: &'static str,
}

impl<'a> InstallationTarget<'a> {
    pub fn select(
        owner: SkillOwner,
        home: &'a Path,
        workspace: Option<&'a Path>,
        codex_home: Option<&'a Path>,
    ) -> Option<Self> {
        let (base, relative_root) = match (owner.platform, owner.scope) {
            (Platform::Codex, Scope::User) => codex_home
                .map(|base| (base, "skills"))
                .unwrap_or((home, ".agents/skills")),
            (_, scope) => {
                let base = match scope {
                    Scope::User => home,
                    Scope::Workspace => workspace?,
                };
                let relative_root = match owner.platform {
                    Platform::Codex => ".agents/skills",
                    Platform::ClaudeCode => ".claude/skills",
                    Platform::GeminiCli => ".gemini/skills",
                };
                (base, relative_root)
            }
        };
        base.is_absolute().then_some(Self {
            platform: owner.platform,
            base,
            relative_root,
        })
    }

    pub fn root(&self) -> PathBuf {
        self.base.join(self.relative_root)
    }
}

impl Platform {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::ClaudeCode => "claude-code",
            Self::GeminiCli => "gemini-cli",
        }
    }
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
