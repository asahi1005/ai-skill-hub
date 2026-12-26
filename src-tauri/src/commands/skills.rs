use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

use crate::{
    compatibility::convert::{
        export as export_portable, preview as preview_compatibility, CompatibilityPreview,
    },
    core::{
        catalog::{check_dependencies, classify, DependencyIssue},
        discovery::DiscoveryReport,
        import::{import_local_folder, save_github_package},
        installation::install_skill,
        lifecycle::{
            create_skill_backup, list_skill_backups, restore_skill_backup, set_skill_enabled,
            uninstall_skill,
        },
        parser::parse_skill,
        profiles::{apply_profile, preview_profile, save_profile, ProfilePreview, ProfileSkill},
        sync::{apply_sync, preview_sync, SyncPlan, SyncRow},
        updates::{apply_update, check_update, CheckOutcome, CheckedUpdate},
        versions::{edit_local_manifest, rollback},
        watcher::{FileWatch, ScanScope},
    },
    domain::skill::{DeploymentState, SkillManifest, SkillSource},
    integrations::github::{fetch_public_skill, GitHubPackage},
    platform::{
        detect_on_path, skill_roots, InstallationTarget, Platform, Scope, SkillOwner, SkillRoot,
    },
    security::{
        security_diff::{compare_entries, SecurityDiff},
        static_scan::{scan_saved_skill, StaticReport},
    },
    storage::{
        EditorSnapshot, Organization, Profile, ProfileSelection, SkillBackup, SkillCatalog,
        VersionHistory,
    },
};

pub struct DesktopEnvironment {
    home: PathBuf,
    codex_home: Option<PathBuf>,
    #[cfg(debug_assertions)]
    test_root: Option<PathBuf>,
}

impl DesktopEnvironment {
    pub fn new(home: PathBuf) -> Self {
        #[cfg(debug_assertions)]
        let test_root = env::var_os("SKILL_HUB_TEST_ROOT")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.is_dir());
        #[cfg(debug_assertions)]
        if let Some(root) = test_root.as_ref() {
            return Self {
                home: root.clone(),
                codex_home: None,
                test_root,
            };
        }
        Self {
            home,
            codex_home: env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute()),
            #[cfg(debug_assertions)]
            test_root,
        }
    }

    pub fn catalog_directory(&self, app_data: PathBuf) -> PathBuf {
        #[cfg(debug_assertions)]
        if let Some(root) = &self.test_root {
            return root.join("catalog");
        }
        app_data.join("catalog")
    }
}

pub struct DesktopHub {
    environment: DesktopEnvironment,
    pub(super) catalog: SkillCatalog,
    github_preview: Mutex<Option<(Uuid, GitHubPackage)>>,
    sync_preview: Mutex<Option<PendingSync>>,
    checked_update: Mutex<Option<(Uuid, Box<CheckedUpdate>)>>,
    watch: Mutex<Option<(Uuid, FileWatch)>>,
    profile_preview: Mutex<Option<(Uuid, ProfilePreview)>>,
}

impl DesktopHub {
    pub fn new(environment: DesktopEnvironment, catalog: SkillCatalog) -> Self {
        Self {
            environment,
            catalog,
            github_preview: Mutex::new(None),
            sync_preview: Mutex::new(None),
            checked_update: Mutex::new(None),
            watch: Mutex::new(None),
            profile_preview: Mutex::new(None),
        }
    }

    fn known_roots(&self) -> Vec<SkillRoot> {
        skill_roots(
            &self.environment.home,
            None,
            self.environment.codex_home.as_deref(),
        )
    }

    fn scan_scope(&self, path: Option<&str>) -> Result<ScanScope, String> {
        match path {
            Some(path) => ScanScope::selected(Path::new(path)),
            None => Ok(ScanScope::Roots(self.known_roots())),
        }
    }

    fn target<'a>(&'a self, request: &'a TargetRequest) -> Result<InstallationTarget<'a>, String> {
        let workspace = request.workspace.as_deref().map(Path::new);
        if request.scope == Scope::Workspace
            && !workspace.is_some_and(|path| path.is_absolute() && path.is_dir())
        {
            return Err("請輸入已存在的工作區資料夾絕對路徑。".into());
        }
        InstallationTarget::select(
            SkillOwner {
                platform: request.platform,
                scope: request.scope,
            },
            &self.environment.home,
            workspace,
            self.environment.codex_home.as_deref(),
        )
        .ok_or_else(|| "無法解析所選的安裝位置。".to_owned())
    }
}

struct PendingSync {
    id: Uuid,
    requests: Vec<TargetRequest>,
    plan: SyncPlan,
}

#[derive(Deserialize)]
pub struct SyncRequest {
    platforms: Vec<Platform>,
    scope: Scope,
    workspace: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPreview {
    preview_id: String,
    targets: Vec<SyncRow>,
}

#[derive(Serialize)]
pub struct SyncResult {
    targets: Vec<SyncRow>,
}

#[tauri::command]
pub async fn hub_sync_preview(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    request: SyncRequest,
) -> Result<SyncPreview, String> {
    on_worker(hub.inner().clone(), move |hub| {
        if !(2..=3).contains(&request.platforms.len()) {
            return Err("請選擇至少兩個不同的平台。".into());
        }
        let requests = request
            .platforms
            .into_iter()
            .map(|platform| TargetRequest {
                platform,
                scope: request.scope,
                workspace: request.workspace.clone(),
            })
            .collect::<Vec<_>>();
        let targets = requests
            .iter()
            .map(|request| hub.target(request))
            .collect::<Result<Vec<_>, _>>()?;
        let plan = preview_sync(&hub.catalog, skill_id, &targets).map_err(error_text)?;
        let id = Uuid::new_v4();
        let response = SyncPreview {
            preview_id: id.to_string(),
            targets: plan.rows.clone(),
        };
        *hub.sync_preview.lock().map_err(error_text)? = Some(PendingSync { id, requests, plan });
        Ok(response)
    })
    .await
}

#[tauri::command]
pub async fn hub_sync_apply(
    hub: State<'_, Arc<DesktopHub>>,
    preview_id: String,
) -> Result<SyncResult, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let id = Uuid::parse_str(&preview_id).map_err(error_text)?;
        let pending = {
            let mut preview = hub.sync_preview.lock().map_err(error_text)?;
            if !preview.as_ref().is_some_and(|preview| preview.id == id) {
                return Err("預覽已過期，請重新預覽同步目標。".into());
            }
            preview.take().ok_or("預覽已過期。")?
        };
        let targets = pending
            .requests
            .iter()
            .map(|request| hub.target(request))
            .collect::<Result<Vec<_>, _>>()?;
        let targets = apply_sync(&hub.catalog, &pending.plan, &targets).map_err(error_text)?;
        Ok(SyncResult { targets })
    })
    .await
}

#[derive(Serialize)]
pub struct HubVersionHistory {
    history: VersionHistory,
}

#[tauri::command]
pub async fn hub_version_history(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
) -> Result<HubVersionHistory, String> {
    on_worker(hub.inner().clone(), move |hub| {
        Ok(HubVersionHistory {
            history: hub.catalog.versions(skill_id).map_err(error_text)?,
        })
    })
    .await
}

#[derive(Serialize)]
pub struct VersionDiffView {
    diff: SecurityDiff,
}

#[tauri::command]
pub async fn hub_version_diff(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    base_version: i64,
    target_version: i64,
) -> Result<VersionDiffView, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let base = hub
            .catalog
            .version_entries(skill_id, base_version)
            .map_err(error_text)?;
        let target = hub
            .catalog
            .version_entries(skill_id, target_version)
            .map_err(error_text)?;
        Ok(VersionDiffView {
            diff: compare_entries(&base, &target),
        })
    })
    .await
}

#[tauri::command]
pub async fn hub_version_rollback(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    active: Option<i64>,
    version_id: i64,
) -> Result<HubVersionHistory, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let history = rollback(&hub.catalog, skill_id, active, version_id).map_err(error_text)?;
        Ok(HubVersionHistory { history })
    })
    .await
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum UpdateCheck {
    Current {
        commit: String,
    },
    Available {
        preview_id: String,
        current_commit: Option<String>,
        commit: String,
        source: String,
        file_count: usize,
        diff: SecurityDiff,
    },
}

#[tauri::command]
pub async fn hub_update_check(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
) -> Result<UpdateCheck, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let result = check_update(&hub.catalog, skill_id).map_err(error_text)?;
        let mut slot = hub.checked_update.lock().map_err(error_text)?;
        match result {
            CheckOutcome::Current(commit) => {
                *slot = None;
                Ok(UpdateCheck::Current { commit })
            }
            CheckOutcome::Available(update, diff) => {
                let id = Uuid::new_v4();
                let response = UpdateCheck::Available {
                    preview_id: id.to_string(),
                    current_commit: update.basis.commit.clone(),
                    commit: update.package.commit.clone(),
                    source: update.source_text.clone(),
                    diff,
                    file_count: update
                        .package
                        .entries
                        .iter()
                        .filter(|entry| entry.contents.is_some())
                        .count(),
                };
                *slot = Some((id, update));
                Ok(response)
            }
        }
    })
    .await
}

#[tauri::command]
pub async fn hub_update_apply(
    hub: State<'_, Arc<DesktopHub>>,
    preview_id: String,
) -> Result<HubVersionHistory, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let id = Uuid::parse_str(&preview_id).map_err(error_text)?;
        let mut slot = hub.checked_update.lock().map_err(error_text)?;
        let (_, update) = slot
            .as_ref()
            .filter(|(preview, _)| *preview == id)
            .ok_or("預覽已過期，請重新檢查 GitHub 更新。")?;
        apply_update(&hub.catalog, update).map_err(error_text)?;
        let skill_id = update.skill_id;
        *slot = None;
        Ok(HubVersionHistory {
            history: hub.catalog.versions(skill_id).map_err(error_text)?,
        })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileList {
    profiles: Vec<Profile>,
    last_applied: Option<i64>,
}

#[tauri::command]
pub async fn hub_profiles(hub: State<'_, Arc<DesktopHub>>) -> Result<ProfileList, String> {
    on_worker(hub.inner().clone(), |hub| {
        Ok(ProfileList {
            profiles: hub.catalog.profiles().map_err(error_text)?,
            last_applied: hub.catalog.last_profile().map_err(error_text)?,
        })
    })
    .await
}

#[derive(Deserialize)]
pub struct ProfileRequest {
    id: Option<i64>,
    revision: Option<u32>,
    name: String,
    selection: ProfileSelection,
}

#[derive(Serialize)]
pub struct SavedProfile {
    profile: Profile,
}

#[tauri::command]
pub async fn hub_profile_save(
    hub: State<'_, Arc<DesktopHub>>,
    request: ProfileRequest,
) -> Result<SavedProfile, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let existing = match (request.id, request.revision) {
            (None, None) => None,
            (Some(id), Some(revision)) => Some((id, revision)),
            _ => return Err("請重新讀取情境。".into()),
        };
        let profile = save_profile(&hub.catalog, existing, &request.name, request.selection)
            .map_err(error_text)?;
        Ok(SavedProfile { profile })
    })
    .await
}

fn profile_target_requests(profile: &Profile) -> Vec<TargetRequest> {
    profile
        .selection
        .platforms
        .iter()
        .map(|platform| TargetRequest {
            platform: *platform,
            scope: profile.selection.scope,
            workspace: profile.selection.workspace.clone(),
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileDeploymentPreview {
    preview_id: String,
    skills: Vec<ProfileSkill>,
}

#[tauri::command]
pub async fn hub_profile_preview(
    hub: State<'_, Arc<DesktopHub>>,
    profile_id: i64,
    revision: u32,
) -> Result<ProfileDeploymentPreview, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let profile = hub.catalog.profile(profile_id).map_err(error_text)?;
        if profile.revision != revision {
            return Err("情境已變更，請重新讀取。".into());
        }
        let requests = profile_target_requests(&profile);
        let targets = requests
            .iter()
            .map(|request| hub.target(request))
            .collect::<Result<Vec<_>, _>>()?;
        let plan = preview_profile(&hub.catalog, profile, &targets).map_err(error_text)?;
        let id = Uuid::new_v4();
        let response = ProfileDeploymentPreview {
            preview_id: id.to_string(),
            skills: plan.skills.clone(),
        };
        *hub.profile_preview.lock().map_err(error_text)? = Some((id, plan));
        Ok(response)
    })
    .await
}

#[derive(Serialize)]
pub struct ProfileDeploymentResult {
    skills: Vec<ProfileSkill>,
    recorded: bool,
}

#[tauri::command]
pub async fn hub_profile_apply(
    hub: State<'_, Arc<DesktopHub>>,
    preview_id: String,
) -> Result<ProfileDeploymentResult, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let id = Uuid::parse_str(&preview_id).map_err(error_text)?;
        let (_, plan) = {
            let mut slot = hub.profile_preview.lock().map_err(error_text)?;
            if !slot.as_ref().is_some_and(|(candidate, _)| *candidate == id) {
                return Err("請重新預覽情境。".into());
            }
            slot.take().ok_or("請重新預覽情境。")?
        };
        let requests = profile_target_requests(&plan.profile);
        let targets = requests
            .iter()
            .map(|request| hub.target(request))
            .collect::<Result<Vec<_>, _>>()?;
        let (skills, recorded) =
            apply_profile(&hub.catalog, &plan, &targets).map_err(error_text)?;
        Ok(ProfileDeploymentResult { skills, recorded })
    })
    .await
}

pub(super) async fn on_worker<T: Send + 'static>(
    hub: Arc<DesktopHub>,
    operation: impl FnOnce(&DesktopHub) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || operation(&hub))
        .await
        .map_err(error_text)?
}

pub(super) fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Serialize)]
pub struct ScanLocation {
    path: PathBuf,
    platforms: BTreeSet<Platform>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillView {
    name: String,
    description: String,
    compatibility: String,
    path: String,
    source: String,
    issues: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    platforms: BTreeSet<Platform>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_folder: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    catalog_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    active_version_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    organization: Option<Organization>,
}

impl SkillView {
    fn new(manifest: SkillManifest) -> Self {
        let (SkillSource::Local(path) | SkillSource::GitHub(path)) = manifest.source;
        Self {
            name: manifest.name,
            description: manifest.description,
            compatibility: manifest.compatibility.unwrap_or_default(),
            path,
            source: String::new(),
            issues: Vec::new(),
            platforms: BTreeSet::new(),
            local_folder: None,
            catalog_id: None,
            preview_id: None,
            commit: None,
            file_count: None,
            active_version_id: None,
            organization: None,
        }
    }
}

#[derive(Serialize)]
pub struct ScanResponse {
    skills: Vec<SkillView>,
    notices: Vec<String>,
    detected: Vec<Platform>,
}

#[tauri::command]
pub fn hub_locations(hub: State<'_, Arc<DesktopHub>>) -> Vec<ScanLocation> {
    hub.known_roots()
        .into_iter()
        .map(|root| ScanLocation {
            path: root.path,
            platforms: root
                .owners
                .into_iter()
                .map(|owner| owner.platform)
                .collect(),
        })
        .collect()
}

fn scan_response(report: &DiscoveryReport) -> ScanResponse {
    let skills = report
        .skills
        .iter()
        .map(|skill| {
            let mut view = SkillView::new(skill.manifest.clone());
            view.source = skill.source_text.clone();
            view.platforms = skill.owners.iter().map(|owner| owner.platform).collect();
            view.local_folder = skill.path.parent().map(Path::to_path_buf);
            view
        })
        .collect();
    ScanResponse {
        skills,
        notices: report
            .issues
            .iter()
            .map(|issue| format!("{}　{}", issue.path.display(), issue.error))
            .collect(),
        detected: Vec::new(),
    }
}

const LAST_SCAN_SETTING: &str = "last-local-skill-scan";

#[tauri::command]
pub async fn hub_last_scan(
    hub: State<'_, Arc<DesktopHub>>,
) -> Result<Option<Vec<SkillView>>, String> {
    on_worker(hub.inner().clone(), |hub| {
        hub.catalog
            .setting(LAST_SCAN_SETTING)
            .map_err(error_text)?
            .map(|json| serde_json::from_str(&json).map_err(error_text))
            .transpose()
    })
    .await
}

#[tauri::command]
pub async fn hub_scan(
    hub: State<'_, Arc<DesktopHub>>,
    path: Option<String>,
) -> Result<ScanResponse, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let report = hub.scan_scope(path.as_deref())?.read();
        let mut response = scan_response(&report);
        if path.is_none() {
            let paths = env::var_os("PATH")
                .map(|value| env::split_paths(&value).collect::<Vec<_>>())
                .unwrap_or_default();
            response.detected = detect_on_path(&paths)
                .into_iter()
                .map(|tool| tool.platform)
                .collect();
            let mut saved = response.skills.clone();
            for skill in &mut saved {
                skill.source.clear();
            }
            let saved = serde_json::to_string(&saved).map_err(error_text)?;
            hub.catalog
                .set_setting(LAST_SCAN_SETTING, &saved)
                .map_err(error_text)?;
        }
        Ok(response)
    })
    .await
}

#[derive(Serialize)]
pub struct WatchStarted {
    token: String,
    scan: ScanResponse,
}

#[tauri::command]
pub async fn hub_watch_start(
    hub: State<'_, Arc<DesktopHub>>,
    path: Option<String>,
) -> Result<WatchStarted, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let watch = FileWatch::start(hub.scan_scope(path.as_deref())?);
        let id = Uuid::new_v4();
        let scan = scan_response(watch.current());
        *hub.watch.lock().map_err(error_text)? = Some((id, watch));
        Ok(WatchStarted {
            token: id.to_string(),
            scan,
        })
    })
    .await
}

#[tauri::command]
pub async fn hub_watch_poll(
    hub: State<'_, Arc<DesktopHub>>,
    token: String,
) -> Result<Option<ScanResponse>, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let token = Uuid::parse_str(&token).map_err(error_text)?;
        let mut slot = hub.watch.lock().map_err(error_text)?;
        let (_, watch) = slot
            .as_mut()
            .filter(|(id, _)| *id == token)
            .ok_or("監控已結束。")?;
        Ok(watch.refresh().map(scan_response))
    })
    .await
}

#[derive(Serialize)]
pub struct EditorView {
    draft: EditorSnapshot,
}

#[tauri::command]
pub async fn hub_watch_stop(hub: State<'_, Arc<DesktopHub>>, token: String) -> Result<(), String> {
    on_worker(hub.inner().clone(), move |hub| {
        let token = Uuid::parse_str(&token).map_err(error_text)?;
        let mut slot = hub.watch.lock().map_err(error_text)?;
        if slot.as_ref().is_some_and(|(id, _)| *id == token) {
            *slot = None;
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn hub_editor_load(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
) -> Result<EditorView, String> {
    on_worker(hub.inner().clone(), move |hub| {
        Ok(EditorView {
            draft: hub.catalog.editor_snapshot(skill_id).map_err(error_text)?,
        })
    })
    .await
}

#[tauri::command]
pub async fn hub_editor_save(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    active: i64,
    source: String,
) -> Result<(), String> {
    on_worker(hub.inner().clone(), move |hub| {
        edit_local_manifest(&hub.catalog, skill_id, active, &source).map_err(error_text)
    })
    .await
}

#[tauri::command]
pub async fn hub_github_preview(
    hub: State<'_, Arc<DesktopHub>>,
    url: String,
) -> Result<SkillView, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let package = fetch_public_skill(&url).map_err(error_text)?;
        let bytes = package
            .entries
            .iter()
            .find(|entry| entry.relative_path == "SKILL.md")
            .and_then(|entry| entry.contents.as_deref())
            .ok_or("找不到 SKILL.md。")?;
        let text = std::str::from_utf8(bytes).map_err(error_text)?;
        let manifest = parse_skill(
            text,
            SkillSource::GitHub(package.source_url.clone()),
            package.directory_name.as_deref(),
        )
        .map_err(error_text)?;
        let mut view = SkillView::new(manifest);
        let id = Uuid::new_v4();
        view.source = text.to_owned();
        view.commit = Some(package.commit.clone());
        view.file_count = Some(
            package
                .entries
                .iter()
                .filter(|entry| entry.contents.is_some())
                .count() as u32,
        );
        view.preview_id = Some(id.to_string());
        *hub.github_preview.lock().map_err(error_text)? = Some((id, package));
        Ok(view)
    })
    .await
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ImportRequest {
    Local { folder: PathBuf },
    Github { preview: String },
}

#[tauri::command]
pub async fn hub_import(
    hub: State<'_, Arc<DesktopHub>>,
    request: ImportRequest,
) -> Result<i64, String> {
    on_worker(hub.inner().clone(), move |hub| match request {
        ImportRequest::Local { folder } => {
            import_local_folder(&hub.catalog, &folder).map_err(error_text)
        }
        ImportRequest::Github { preview } => {
            let requested = Uuid::parse_str(&preview).map_err(error_text)?;
            let mut slot = hub.github_preview.lock().map_err(error_text)?;
            let (_, package) = slot
                .as_ref()
                .filter(|(id, _)| *id == requested)
                .ok_or("預覽已過期，請重新讀取 GitHub Skill。")?;
            let id = save_github_package(&hub.catalog, package).map_err(error_text)?;
            *slot = None;
            Ok(id)
        }
    })
    .await
}

#[tauri::command]
pub async fn hub_library(
    hub: State<'_, Arc<DesktopHub>>,
    archived: Option<bool>,
) -> Result<Vec<SkillView>, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let mut organization: BTreeMap<_, _> = hub
            .catalog
            .organized_skills()
            .map_err(error_text)?
            .into_iter()
            .map(|(id, _, data)| (id, data))
            .collect();
        Ok(hub
            .catalog
            .list_skills(archived.unwrap_or(false))
            .map_err(error_text)?
            .into_iter()
            .map(|(id, manifest)| {
                let mut view = SkillView::new(manifest);
                view.catalog_id = Some(id);
                view.organization = Some(organization.remove(&id).unwrap_or_default());
                view
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn hub_archive(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    archived: bool,
) -> Result<(), String> {
    on_worker(hub.inner().clone(), move |hub| {
        if !hub
            .catalog
            .set_archived(skill_id, archived)
            .map_err(error_text)?
        {
            return Err("匯入庫中找不到 Skill。".into());
        }
        Ok(())
    })
    .await
}

#[derive(Deserialize, Serialize)]
pub struct OrganizationPayload {
    organization: Organization,
}

#[tauri::command]
pub async fn hub_classify(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    request: OrganizationPayload,
) -> Result<OrganizationPayload, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let organization =
            classify(&hub.catalog, skill_id, request.organization).map_err(error_text)?;
        Ok(OrganizationPayload { organization })
    })
    .await
}

#[derive(Serialize)]
pub struct DependencyReport {
    issues: Vec<DependencyIssue>,
}

#[tauri::command]
pub async fn hub_dependencies(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
) -> Result<DependencyReport, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let issues = check_dependencies(&hub.catalog, skill_id)
            .map_err(error_text)?
            .ok_or("匯入庫中找不到此 Skill。")?;
        Ok(DependencyReport { issues })
    })
    .await
}

#[tauri::command]
pub async fn hub_skill(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
) -> Result<SkillView, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let mut view = SkillView::new(
            hub.catalog
                .skill(skill_id)
                .map_err(error_text)?
                .ok_or("匯入庫中找不到 Skill。")?,
        );
        let (text, count, version) = hub.catalog.package_preview(skill_id).map_err(error_text)?;
        view.source = text;
        view.file_count = Some(count);
        view.active_version_id = version;
        view.commit = hub
            .catalog
            .github_package_commit(skill_id)
            .map_err(error_text)?;
        view.catalog_id = Some(skill_id);
        Ok(view)
    })
    .await
}

#[tauri::command]
pub async fn hub_compatibility_preview(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    target: Platform,
) -> Result<CompatibilityPreview, String> {
    on_worker(hub.inner().clone(), move |hub| {
        preview_compatibility(&hub.catalog, skill_id, target).map_err(error_text)
    })
    .await
}

#[tauri::command]
pub async fn hub_compatibility_export(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    version: i64,
    target: Platform,
    folder: PathBuf,
) -> Result<PathBuf, String> {
    on_worker(hub.inner().clone(), move |hub| {
        export_portable(&hub.catalog, skill_id, version, target, &folder).map_err(error_text)
    })
    .await
}

#[derive(Serialize)]
pub struct StaticScanView {
    report: StaticReport,
}

#[tauri::command]
pub async fn hub_static_scan(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
) -> Result<StaticScanView, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let report = scan_saved_skill(&hub.catalog, skill_id).map_err(error_text)?;
        Ok(StaticScanView { report })
    })
    .await
}

#[derive(Deserialize)]
pub struct TargetRequest {
    platform: Platform,
    scope: Scope,
    workspace: Option<String>,
}

#[derive(Serialize)]
pub struct TargetView {
    path: PathBuf,
    state: Option<DeploymentState>,
    external: bool,
    backups: Vec<SkillBackup>,
}

fn catalog_target<'a>(
    hub: &'a DesktopHub,
    id: i64,
    request: &'a TargetRequest,
) -> Result<(SkillManifest, InstallationTarget<'a>), String> {
    let skill = hub
        .catalog
        .skill(id)
        .map_err(error_text)?
        .ok_or("匯入庫中找不到 Skill。")?;
    let target = hub.target(request)?;
    if let (Platform::Codex, Scope::User, SkillSource::Local(source)) =
        (request.platform, request.scope, &skill.source)
    {
        for relative_root in [".agents/skills", ".codex/skills"] {
            let candidate = InstallationTarget {
                platform: Platform::Codex,
                base: &hub.environment.home,
                relative_root,
            };
            if candidate
                .root()
                .canonicalize()
                .is_ok_and(|root| root.join(&skill.name).join("SKILL.md") == Path::new(source))
            {
                return Ok((skill, candidate));
            }
        }
    }
    Ok((skill, target))
}

fn target_view(hub: &DesktopHub, id: i64, request: &TargetRequest) -> Result<TargetView, String> {
    let (skill, target) = catalog_target(hub, id, request)?;
    let root = target.root();
    let mut view = TargetView {
        path: root.join(&skill.name),
        state: None,
        external: false,
        backups: Vec::new(),
    };
    match root.canonicalize() {
        Ok(path) => {
            let location = path.join(&skill.name);
            let location = location.to_str().ok_or("無法顯示所選的安裝路徑。")?;
            view.state = hub
                .catalog
                .deployment(request.platform.key(), location)
                .map_err(error_text)?
                .filter(|(owner, _)| *owner == id)
                .map(|(_, state)| state);
            view.external = view.state.is_none()
                && matches!(&skill.source, SkillSource::Local(source) if std::path::Path::new(source) == path.join(&skill.name).join("SKILL.md"))
                && path.join(&skill.name).join("SKILL.md").is_file();
            view.backups = list_skill_backups(&hub.catalog, id, &target).map_err(error_text)?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error_text(error)),
    }
    Ok(view)
}

#[tauri::command]
pub async fn hub_target(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    target: TargetRequest,
) -> Result<TargetView, String> {
    on_worker(hub.inner().clone(), move |hub| {
        target_view(hub, skill_id, &target)
    })
    .await
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ManageRequest {
    Install,
    Enable,
    Disable,
    Uninstall,
    Backup,
    Restore { backup: String },
}

#[tauri::command]
pub async fn hub_manage(
    hub: State<'_, Arc<DesktopHub>>,
    skill_id: i64,
    target: TargetRequest,
    request: ManageRequest,
) -> Result<TargetView, String> {
    on_worker(hub.inner().clone(), move |hub| {
        let (_, location) = catalog_target(hub, skill_id, &target)?;
        let catalog = &hub.catalog;
        match request {
            ManageRequest::Install => {
                install_skill(catalog, skill_id, &location).map_err(error_text)?;
            }
            ManageRequest::Enable => {
                set_skill_enabled(catalog, skill_id, &location, true).map_err(error_text)?
            }
            ManageRequest::Disable => {
                set_skill_enabled(catalog, skill_id, &location, false).map_err(error_text)?
            }
            ManageRequest::Uninstall => {
                uninstall_skill(catalog, skill_id, &location).map_err(error_text)?;
            }
            ManageRequest::Backup => {
                create_skill_backup(catalog, skill_id, &location).map_err(error_text)?;
            }
            ManageRequest::Restore { backup } => {
                restore_skill_backup(catalog, skill_id, &location, &backup).map_err(error_text)?
            }
        }
        target_view(hub, skill_id, &target)
    })
    .await
}
