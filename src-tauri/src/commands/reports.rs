use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use super::skills::{error_text, on_worker, DesktopHub};
use crate::{
    compatibility::convert::{preview_snapshot, CompatibilitySummary},
    domain::skill::SkillSource,
    platform::Platform,
    security::{
        risk::{assess, RiskAssessment},
        security_diff::{compare_entries, SecurityDiff},
    },
    storage::SkillCatalog,
};

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum SourceKind {
    Local,
    GitHub,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviousVersion {
    version: i64,
    diff: SecurityDiff,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillReport {
    name: String,
    version: i64,
    source: SourceKind,
    commit: Option<String>,
    target: Platform,
    risk: RiskAssessment,
    compatibility: CompatibilitySummary,
    previous_version: Option<PreviousVersion>,
}

fn build_report(catalog: &SkillCatalog, id: i64, target: Platform) -> Result<SkillReport, String> {
    let Some((manifest, entries, Some(version))) = catalog.sync_package(id).map_err(error_text)?
    else {
        return Err("請先將完整 Skill 套件匯入本機匯入庫。".into());
    };
    let (commit, previous) = catalog
        .version_report_context(id, version)
        .map_err(error_text)?;
    let compatibility = preview_snapshot(&manifest, &entries, version, target)
        .map_err(error_text)?
        .into_summary();
    let previous_version = if let Some(previous) = previous {
        let before = catalog.version_entries(id, previous).map_err(error_text)?;
        Some(PreviousVersion {
            version: previous,
            diff: compare_entries(&before, &entries),
        })
    } else {
        None
    };
    Ok(SkillReport {
        name: manifest.name,
        version,
        source: match manifest.source {
            SkillSource::Local(_) => SourceKind::Local,
            SkillSource::GitHub(_) => SourceKind::GitHub,
        },
        commit,
        target,
        risk: assess(&entries),
        compatibility,
        previous_version,
    })
}

#[tauri::command]
pub async fn hub_skill_report(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    target: Platform,
) -> Result<SkillReport, String> {
    on_worker(hub.inner().clone(), move |hub| {
        build_report(&hub.catalog, skill_id, target)
    })
    .await
}
