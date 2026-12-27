// The app's own commands, so each window's capability can allow only its own.
const COMMANDS: &[&str] = &[
    "huddle_get",
    "huddle_refresh",
    "huddle_resize",
    "huddle_hide",
    "huddle_toggle_compact",
    "huddle_menu",
    "huddle_open_settings",
    "settings_get",
    "settings_finish_onboarding",
    "settings_set_enabled",
    "settings_set_alerts",
    "settings_set_thresholds",
    "settings_move",
    "settings_remove",
    "settings_add",
    "settings_pick_folder",
    "settings_connect",
    "settings_disconnect",
    "settings_link",
    "settings_set_check_updates",
    "settings_check_updates",
    "settings_update_action",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run the Tauri build script");
}
