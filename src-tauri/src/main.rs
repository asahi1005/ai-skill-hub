#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use ai_skill_hub::{commands::skills::*, storage::SkillCatalog};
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
            hub_classify,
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
