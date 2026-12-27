//! Threshold alerts after a refresh, on Tauri's mock runtime with a stand-in
//! for the Windows toasts.

use std::{
    fs,
    path::Path,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use huddle_core::{
    alerts::Alert,
    providers::{Cache, Context, Options, Provider},
    snapshot::Launch,
};
use serde_json::{Value, json};
use tauri::{
    Manager,
    test::{MockRuntime, mock_builder},
};
use token_huddle::{
    refresh::{Refresher, refresh},
    toasts::Toaster,
};

const WAIT: Duration = Duration::from_secs(10);
/// Long enough for a toast that should not be there.
const QUIET: Duration = Duration::from_millis(200);
/// In the year 2100.
const RESETS_AT: i64 = 4_102_444_800_000;

/// A tool whose session is at 85 %.
struct Busy;

impl Provider for Busy {
    fn id(&self) -> &str {
        "busy"
    }
    fn name(&self) -> &str {
        "Busy"
    }
    fn accent(&self) -> &str {
        "#123456"
    }
    fn about(&self) -> &str {
        "For the tests."
    }
    fn detect(&self, _options: &Options) -> bool {
        true
    }
    fn read(&self, _context: &Context, _cache: &mut Cache) -> Result<Value, String> {
        Ok(json!({
            "state": "ok",
            "source": "local",
            "windows": [
                { "id": "session", "label": "Session", "usedPercent": 85, "resetsAt": RESETS_AT },
            ],
        }))
    }
}

fn app(file: &Path, launch: Launch) -> tauri::App<MockRuntime> {
    let refresher = Refresher::new(vec![&Busy]);
    token_huddle::builder_with(mock_builder(), file.into(), launch, refresher)
        .build(tauri::generate_context!())
        .unwrap()
}

/// The app starts to show toasts; their titles arrive here.
fn titles(app: &tauri::App<MockRuntime>) -> Receiver<String> {
    let (sent, titles) = mpsc::channel();
    app.manage(Toaster(Box::new(move |alert: &Alert| {
        let _ = sent.send(alert.title.clone());
    })));
    titles
}

fn settings(value: Value) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    fs::write(&file, value.to_string()).unwrap();
    (dir, file)
}

fn saved(file: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

#[test]
fn a_crossed_level_shows_one_toast_also_after_a_restart() {
    let (_dir, file) = settings(json!({}));

    let running = app(&file, Launch::default());
    let toasts = titles(&running);
    refresh(running.handle(), false);
    assert_eq!(
        toasts.recv_timeout(WAIT).as_deref(),
        Ok("Busy · Session at 85%")
    );
    assert_eq!(
        saved(&file)["alertsSent"],
        json!({ "busy/session": { "level": 80, "resetsAt": RESETS_AT } })
    );
    refresh(running.handle(), true);
    assert!(toasts.recv_timeout(QUIET).is_err(), "sent twice");

    let restarted = app(&file, Launch::default());
    let toasts = titles(&restarted);
    refresh(restarted.handle(), false);
    assert!(
        toasts.recv_timeout(QUIET).is_err(),
        "sent again after a restart"
    );
}

#[test]
fn the_levels_and_the_switch_in_the_settings_count() {
    let quiet = [
        json!({ "thresholds": [90] }),
        json!({ "instances": [{ "key": "busy", "provider": "busy", "alerts": false }] }),
    ];
    for value in quiet {
        let (_dir, file) = settings(value.clone());
        let app = app(&file, Launch::default());
        let toasts = titles(&app);
        refresh(app.handle(), false);
        assert!(toasts.recv_timeout(QUIET).is_err(), "{value}");
    }
}

#[test]
fn demo_mode_never_alerts() {
    let (_dir, file) = settings(json!({ "thresholds": [1] }));
    let launch = Launch {
        demo: true,
        ..Launch::default()
    };
    let app = app(&file, launch);
    let toasts = titles(&app);
    refresh(app.handle(), false);
    assert!(toasts.recv_timeout(QUIET).is_err());
    assert_eq!(saved(&file)["alertsSent"], Value::Null);
}

/// So the alerts still fire once toasts work.
#[test]
fn without_toasts_nothing_is_recorded_as_sent() {
    let (_dir, file) = settings(json!({}));
    let app = app(&file, Launch::default());
    refresh(app.handle(), false);
    assert_eq!(saved(&file)["alertsSent"], Value::Null);

    let toasts = titles(&app);
    refresh(app.handle(), false);
    assert!(toasts.recv_timeout(WAIT).is_ok());
}

#[test]
fn a_toast_that_hangs_or_fails_does_not_stop_the_refreshes() {
    let hangs: fn(&Alert) = |_| thread::sleep(WAIT * 6);
    let fails: fn(&Alert) = |_| panic!("no toast today");
    for toast in [hangs, fails] {
        let (_dir, file) = settings(json!({}));
        let app = app(&file, Launch::default());
        app.manage(Toaster(Box::new(toast)));
        let handle = app.handle().clone();
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            refresh(&handle, false);
            refresh(&handle, true);
            let _ = done.send(());
        });
        assert_eq!(finished.recv_timeout(WAIT), Ok(()));
        assert!(saved(&file)["alertsSent"]["busy/session"].is_object());
    }
}
