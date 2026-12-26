use std::{collections::BTreeMap, slice};

use serde::Serialize;

use crate::storage::PackageEntry;

use super::static_scan::{scan_entries, Finding};

const MAX_ITEMS: usize = 200;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Change {
    Added,
    Removed,
    Modified,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileChange {
    path: String,
    change: Change,
    executable_changed: bool,
}

#[derive(Debug, Serialize)]
struct FindingChange {
    change: Change,
    finding: Finding,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityDiff {
    files: Vec<FileChange>,
    file_count: usize,
    findings: Vec<FindingChange>,
    finding_count: usize,
}

pub(crate) fn compare_entries(before: &[PackageEntry], after: &[PackageEntry]) -> SecurityDiff {
    let mut paths = BTreeMap::<&str, (Option<&PackageEntry>, Option<&PackageEntry>)>::new();
    for entry in before.iter().filter(|entry| entry.contents.is_some()) {
        paths.entry(&entry.relative_path).or_default().0 = Some(entry);
    }
    for entry in after.iter().filter(|entry| entry.contents.is_some()) {
        paths.entry(&entry.relative_path).or_default().1 = Some(entry);
    }

    let mut diff = SecurityDiff::default();
    for (path, (before, after)) in paths {
        if before == after {
            continue;
        }
        diff.file_count += 1;
        if diff.files.len() < MAX_ITEMS {
            let (change, executable_changed) = match (before, after) {
                (None, _) => (Change::Added, false),
                (_, None) => (Change::Removed, false),
                (Some(before), Some(after)) => {
                    (Change::Modified, before.executable != after.executable)
                }
            };
            diff.files.push(FileChange {
                path: path.into(),
                change,
                executable_changed,
            });
        }
        // Compare each changed file independently, so large packages cannot displace its findings.
        let before = scan_entries(before.map(slice::from_ref).unwrap_or_default(), None).findings;
        let after = scan_entries(after.map(slice::from_ref).unwrap_or_default(), None).findings;
        let before_rules = before
            .iter()
            .map(|finding| finding.rule)
            .collect::<Vec<_>>();
        let after_rules = after.iter().map(|finding| finding.rule).collect::<Vec<_>>();
        for new in after {
            if !before_rules.contains(&new.rule) {
                diff.add_finding(Change::Added, new);
            }
        }
        for old in before {
            if !after_rules.contains(&old.rule) {
                diff.add_finding(Change::Removed, old);
            }
        }
    }
    diff
}

impl SecurityDiff {
    fn add_finding(&mut self, change: Change, finding: Finding) {
        self.finding_count += 1;
        if self.findings.len() < MAX_ITEMS {
            self.findings.push(FindingChange { change, finding });
        }
    }
}

#[cfg(test)]
mod tests;
