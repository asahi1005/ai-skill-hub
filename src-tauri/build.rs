fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "hub_locations",
            "hub_scan",
            "hub_github_preview",
            "hub_import",
            "hub_library",
            "hub_archive",
            "hub_last_scan",
            "hub_skill",
            "hub_target",
            "hub_manage",
            "hub_classify",
        ]),
    ))
    .expect("failed to build the desktop command permissions");
}
