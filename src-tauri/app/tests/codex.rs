//! The Codex card through the commands, on Tauri's mock runtime with the app's
//! real capabilities. A stand-in program leaves a trace each time it runs.

use std::{fs, path::Path};

use huddle_core::{providers::codex::Codex, snapshot::Launch};
use serde_json::{Value, json};
use tauri::{
    WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};
use token_huddle::refresh::Refresher;

/// The Codex card after the user pressed refresh, and whether Codex was started.
fn refreshed(local_only: bool, launch: Launch) -> (Value, bool) {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures");
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(home.join("sessions")).unwrap();
    fs::copy(
        fixtures.join("codex-rollout.jsonl"),
        home.join("sessions/rollout-a.jsonl"),
    )
    .unwrap();
    let trace = dir.path().join("runs.txt");
    let program = fixtures.join("fake-codex.js");
    let command = format!(
        r#"node "{}" answer "{}""#,
        program.display(),
        trace.display()
    );
    let settings = json!({
        "localOnly": local_only,
        "instances": [{
            "key": "codex",
            "provider": "codex",
            "options": { "home": home, "command": command },
        }],
    });
    let file = dir.path().join("settings.json");
    fs::write(&file, settings.to_string()).unwrap();

    let refresher = Refresher::new(vec![&Codex]);
    let app = token_huddle::builder_with(mock_builder(), file, launch, refresher)
        .build(tauri::generate_context!())
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "widget", Default::default())
        .build()
        .unwrap();
    let invoke = |cmd: &str| -> Value {
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "http://tauri.localhost".parse().unwrap(),
            body: InvokeBody::Json(json!({})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };
        let body = get_ipc_response(&window, request).unwrap();
        body.deserialize().unwrap()
    };
    invoke("huddle_refresh");
    let card = invoke("huddle_get")["providers"][0].take();
    (card, trace.exists())
}

#[test]
fn a_refresh_asks_codex_for_its_live_limits() {
    let (card, started) = refreshed(false, Launch::default());
    assert!(started);
    assert_eq!(card["name"], "Codex");
    assert_eq!(card["state"], "ok");
    assert_eq!(card["source"], "live");
    assert_eq!(card["plan"], "Plus");
}

#[test]
fn local_only_from_the_setting_or_the_environment_never_starts_codex() {
    let from_env = Launch::from_env(&[], |name| {
        (name == "TOKEN_HUDDLE_LOCAL_ONLY").then(|| "1".into())
    });
    for (setting, launch) in [(true, Launch::default()), (false, from_env)] {
        let (card, started) = refreshed(setting, launch);
        assert!(!started, "setting: {setting}");
        assert_eq!(card["source"], "local");
        assert_eq!(card["via"], "Codex session logs");
    }
}
