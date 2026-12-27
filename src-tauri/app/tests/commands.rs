//! The command layer, on Tauri's mock runtime with the app's real capabilities.

use huddle_core::snapshot::Launch;
use serde_json::{Value, json};
use tauri::{
    WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

fn widget(
    launch: Launch,
) -> (
    tauri::App<MockRuntime>,
    tauri::WebviewWindow<MockRuntime>,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().unwrap();
    let app = token_huddle::builder(mock_builder(), dir.path().join("settings.json"), launch)
        .build(tauri::generate_context!())
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "widget", Default::default())
        .build()
        .unwrap();
    (app, window, dir)
}

fn invoke(
    window: &tauri::WebviewWindow<MockRuntime>,
    cmd: &str,
    body: Value,
) -> Result<Value, Value> {
    get_ipc_response(
        window,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "http://tauri.localhost".parse().unwrap(),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        },
    )
    .map(|body| body.deserialize().unwrap())
}

#[test]
fn huddle_get_returns_the_snapshot_that_electron_sends() {
    let (_app, window, _dir) = widget(Launch {
        demo: true,
        force_local: false,
    });

    let snapshot = invoke(&window, "huddle_get", json!({})).unwrap();

    let mut keys: Vec<&str> = snapshot
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "compact",
            "demo",
            "localOnly",
            "providers",
            "ready",
            "size",
            "style",
            "theme"
        ]
    );
    assert_eq!(snapshot["demo"], true);
    assert_eq!(snapshot["compact"], false);
    assert_eq!(snapshot["style"], "solid");
    assert_eq!(snapshot["size"], 100);
    assert_eq!(snapshot["theme"], "dark");
}

#[test]
fn a_refresh_fills_the_demo_cards() {
    let (_app, window, _dir) = widget(Launch {
        demo: true,
        force_local: false,
    });
    assert_eq!(
        invoke(&window, "huddle_get", json!({})).unwrap()["ready"],
        false
    );

    invoke(&window, "huddle_refresh", json!({})).unwrap();

    let snapshot = invoke(&window, "huddle_get", json!({})).unwrap();
    assert_eq!(snapshot["ready"], true);
    let ids: Vec<&str> = snapshot["providers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["claude", "codex", "opencode"]);
}

#[test]
fn toggle_compact_is_saved_to_the_settings_file() {
    let (_app, window, dir) = widget(Launch::default());

    invoke(&window, "huddle_toggle_compact", json!({})).unwrap();

    assert_eq!(
        invoke(&window, "huddle_get", json!({})).unwrap()["compact"],
        true
    );
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("settings.json")).unwrap())
            .unwrap();
    assert_eq!(saved["compact"], true);
}

#[test]
fn local_only_from_the_environment_shows_without_changing_the_setting() {
    let (_app, window, _dir) = widget(Launch {
        demo: false,
        force_local: true,
    });

    assert_eq!(
        invoke(&window, "huddle_get", json!({})).unwrap()["localOnly"],
        true
    );
}

#[test]
fn a_resize_without_a_known_screen_keeps_the_saved_position() {
    // The mock runtime has no monitors, as Windows can have while the last one is off.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::write(&file, r#"{ "x": 40, "y": 50 }"#).unwrap();
    let app = token_huddle::builder(mock_builder(), file.clone(), Launch::default())
        .build(tauri::generate_context!())
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "widget", Default::default())
        .build()
        .unwrap();

    invoke(&window, "huddle_resize", json!({ "height": 412.5 })).unwrap();
    // This saves the file.
    invoke(&window, "huddle_toggle_compact", json!({})).unwrap();

    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!((&saved["x"], &saved["y"]), (&json!(40), &json!(50)));
}
