#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use ai_skill_hub::{
    commands::{reports::*, skills::*},
    storage::SkillCatalog,
};
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            hub_locations,
            hub_scan,
            hub_github_preview,
            hub_import,
            hub_library,
            hub_archive,
            hub_last_scan,
            hub_skill,
            hub_target,
            hub_manage,
            hub_sync_preview,
            hub_sync_apply,
            hub_version_history,
            hub_version_diff,
            hub_version_rollback,
            hub_update_check,
            hub_update_apply,
            hub_watch_start,
            hub_watch_poll,
            hub_watch_stop,
            hub_editor_load,
            hub_editor_save,
            hub_classify,
            hub_dependencies,
            hub_profiles,
            hub_profile_save,
            hub_profile_preview,
            hub_profile_apply,
            hub_static_scan,
            hub_compatibility_preview,
            hub_compatibility_export,
            hub_skill_report,
        ])
        .setup(|app| {
            let environment = DesktopEnvironment::new(app.path().home_dir()?);
            let directory = environment.catalog_directory(app.path().app_local_data_dir()?);
            std::fs::create_dir_all(&directory)?;
            let catalog = SkillCatalog::open(directory.join("skills.sqlite3"))?;
            app.manage(Arc::new(DesktopHub::new(environment, catalog)));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to start AI Skill Hub");
}
