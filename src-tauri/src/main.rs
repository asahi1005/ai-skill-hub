#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use ai_skill_hub::storage::SkillCatalog;
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let directory = app.path().app_local_data_dir()?.join("catalog");
            std::fs::create_dir_all(&directory)?;
            app.manage(SkillCatalog::open(directory.join("skills.sqlite3"))?);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to start AI Skill Hub");
}
