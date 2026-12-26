use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use crate::platform::SkillRoot;

use super::discovery::{discover_skill_file, discover_skills, DiscoveryIssue, DiscoveryReport};

pub(crate) enum ScanScope {
    Roots(Vec<SkillRoot>),
    File(PathBuf),
}

impl ScanScope {
    pub(crate) fn selected(path: &Path) -> Result<Self, String> {
        if !path.is_absolute() {
            return Err("請輸入資料夾或 SKILL.md 的絕對路徑。".into());
        }
        if path.file_name().is_some_and(|name| name == "SKILL.md") {
            return Ok(Self::File(path.to_owned()));
        }
        if !path.is_dir() {
            return Err("找不到所選的資料夾。".into());
        }
        Ok(Self::Roots(vec![SkillRoot {
            path: path.to_owned(),
            owners: BTreeSet::new(),
        }]))
    }

    pub(crate) fn read(&self) -> DiscoveryReport {
        match self {
            Self::Roots(roots) => discover_skills(roots),
            Self::File(path) => match discover_skill_file(path) {
                Ok(skill) => DiscoveryReport {
                    skills: skill.into_iter().collect(),
                    issues: Vec::new(),
                },
                Err(error) => DiscoveryReport {
                    skills: Vec::new(),
                    issues: vec![DiscoveryIssue {
                        path: path.clone(),
                        error,
                    }],
                },
            },
        }
    }
}

pub(crate) struct FileWatch {
    scope: ScanScope,
    report: DiscoveryReport,
}

impl FileWatch {
    pub(crate) fn start(scope: ScanScope) -> Self {
        let report = scope.read();
        Self { scope, report }
    }

    pub(crate) fn current(&self) -> &DiscoveryReport {
        &self.report
    }

    pub(crate) fn refresh(&mut self) -> Option<&DiscoveryReport> {
        let next = self.scope.read();
        if unchanged(&self.report, &next) {
            return None;
        }
        self.report = next;
        Some(&self.report)
    }
}

fn unchanged(left: &DiscoveryReport, right: &DiscoveryReport) -> bool {
    left.skills.len() == right.skills.len()
        && left.issues.len() == right.issues.len()
        && left.skills.iter().zip(&right.skills).all(|(a, b)| {
            a.path == b.path && a.source_text == b.source_text && a.owners == b.owners
        })
        && left
            .issues
            .iter()
            .zip(&right.issues)
            .all(|(a, b)| a.path == b.path && a.error.to_string() == b.error.to_string())
}

#[cfg(test)]
mod tests;
