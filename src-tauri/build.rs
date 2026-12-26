fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "hub_locations",
            "hub_scan",
            "hub_github_preview",
            "hub_import",
            "hub_library",
            "hub_skill",
            "hub_target",
            "hub_manage",
            "hub_sync_preview",
            "hub_sync_apply",
            "hub_version_history",
            "hub_version_rollback",
            "hub_update_check",
            "hub_update_apply",
            "hub_watch_start",
            "hub_watch_poll",
            "hub_watch_stop",
            "hub_editor_load",
            "hub_editor_save",
            "hub_classify",
            "hub_dependencies",
        ]),
    ))
    .expect("failed to build the desktop command permissions");
}
