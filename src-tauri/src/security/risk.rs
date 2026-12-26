use std::{collections::BTreeMap, slice};

use serde::Serialize;

use super::static_scan::{scan_entries, Finding, Rule};
use crate::storage::PackageEntry;

const MAX_FINDINGS: usize = 200;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Category {
    Credentials,
    PromptInjection,
    Execution,
    Network,
    FileWrite,
    FileRead,
    OtherTools,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Level {
    NoFindings,
    Low,
    Review,
    High,
}

#[derive(Debug, Serialize)]
struct Contribution {
    category: Category,
    points: u8,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RiskAssessment {
    score: u8,
    level: Level,
    contributions: Vec<Contribution>,
    files: usize,
    text_scanned: usize,
    findings: Vec<Finding>,
    finding_count: usize,
}

pub(crate) fn assess(entries: &[PackageEntry]) -> RiskAssessment {
    let mut files = 0;
    let mut text_scanned = 0;
    let mut finding_count = 0;
    let mut points_by_category = BTreeMap::new();
    let mut findings_by_points = BTreeMap::<u8, Vec<Finding>>::new();
    for entry in entries {
        // Each individual file fits within the scanner's finding cap.
        let scan = scan_entries(slice::from_ref(entry), None);
        files += scan.files;
        text_scanned += scan.text_scanned;
        finding_count += scan.findings.len();
        for finding in scan.findings {
            let (category, points) = weight(finding.rule);
            let score = points_by_category.entry(category).or_insert(0);
            *score = points.max(*score);
            let priority = findings_by_points.entry(points).or_default();
            if priority.len() < MAX_FINDINGS {
                priority.push(finding);
            }
        }
    }
    let mut contributions: Vec<_> = points_by_category
        .into_iter()
        .map(|(category, points)| Contribution { category, points })
        .collect();
    contributions.sort_by_key(|row| std::cmp::Reverse(row.points));
    let score = contributions
        .iter()
        .map(|row| u16::from(row.points))
        .sum::<u16>()
        .min(100) as u8;
    let level = match score {
        0 => Level::NoFindings,
        1..=14 => Level::Low,
        15..=49 => Level::Review,
        _ => Level::High,
    };
    let findings = findings_by_points
        .into_values()
        .rev()
        .flatten()
        .take(MAX_FINDINGS)
        .collect();

    RiskAssessment {
        score,
        level,
        contributions,
        files,
        text_scanned,
        findings,
        finding_count,
    }
}

fn weight(rule: Rule) -> (Category, u8) {
    use Category::*;
    use Rule::*;
    match rule {
        CredentialAssignment | PrivateKeyMaterial => (Credentials, 50),
        CredentialFile => (Credentials, 15),
        InstructionOverride | InternalDisclosure => (PromptInjection, 20),
        DynamicCode | ProgramFile => (Execution, 20),
        ProcessLaunch | DeclaredShell | InferredShell => (Execution, 15),
        ScriptFile => (Execution, 3),
        DeclaredNetwork | InferredNetwork => (Network, 15),
        DeclaredFileWrite | InferredFileWrite => (FileWrite, 15),
        DeclaredFileRead | InferredFileRead => (FileRead, 3),
        DeclaredOtherTool => (OtherTools, 10),
    }
}

#[cfg(test)]
mod tests;
