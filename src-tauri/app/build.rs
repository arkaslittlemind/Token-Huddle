// The app's own commands, so each window's capability can allow only its own.
const COMMANDS: &[&str] = &[
    "huddle_get",
    "huddle_refresh",
    "huddle_resize",
    "huddle_hide",
    "huddle_toggle_compact",
    "huddle_menu",
    "huddle_open_settings",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run the Tauri build script");
}
