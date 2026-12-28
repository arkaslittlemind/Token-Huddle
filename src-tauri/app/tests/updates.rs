//! In-app updates through the settings window's commands and the tray menu, on
//! Tauri's mock runtime with the app's real capabilities and a fake updater.
//! Ported from scripts/check-updates.js.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use huddle_core::{menu, snapshot::Launch};
use serde_json::{Value, json};
use tauri::{
    App, Manager, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    menu::MenuItemKind,
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};
use token_huddle::{
    refresh::Refresher,
    tray,
    updates::{self, Install, Package, Updater},
};

const WAIT: Duration = Duration::from_secs(10);
/// Long enough for a thread that should do nothing to do it anyway.
const QUIET: Duration = Duration::from_millis(100);
const NEVER: Duration = Duration::from_secs(60 * 60);

// ------------------------------------------------------------ fake updater

/// What the server does next.
enum Answer {
    Found(&'static str),
    UpToDate,
    Progress(f64),
    Downloaded,
    Error,
}
use Answer::{Downloaded, Error, Found, Progress, UpToDate};

type Calls = Arc<Mutex<Vec<String>>>;

/// Writes down every call and waits for an answer from the test.
struct Fake {
    calls: Calls,
    answers: Mutex<Receiver<Answer>>,
    installer_starts: bool,
}

impl Fake {
    fn called(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    /// When the test has ended there is no answer any more.
    fn answer(&self) -> Answer {
        self.answers.lock().unwrap().recv().unwrap_or(Error)
    }
}

impl Updater for Fake {
    fn check(&self) -> Result<Option<String>, String> {
        self.called("check".into());
        match self.answer() {
            Found(version) => Ok(Some(version.into())),
            UpToDate => Ok(None),
            _ => Err("offline".into()),
        }
    }

    fn download(&self, version: &str, progress: &dyn Fn(f64)) -> Result<Install, String> {
        self.called(format!("download {version}"));
        loop {
            match self.answer() {
                Progress(percent) => progress(percent),
                Downloaded => break,
                _ => return Err("offline".into()),
            }
        }
        let (calls, starts) = (self.calls.clone(), self.installer_starts);
        Ok(Box::new(move || {
            calls.lock().unwrap().push("install".into());
            starts
                .then_some(())
                .ok_or("Windows did not start it".into())
        }))
    }

    fn open(&self, url: &str) {
        self.called(format!("open {url}"));
    }
}

// ----------------------------------------------------------------- harness

struct Huddle {
    app: App<MockRuntime>,
    settings: WebviewWindow<MockRuntime>,
    calls: Calls,
    server: Sender<Answer>,
    dir: tempfile::TempDir,
}

/// How the app under test differs from the installed app.
#[derive(Clone, Copy)]
struct Setup {
    packaged: bool,
    portable: bool,
    demo: bool,
    checks_on: bool,
    installer_starts: bool,
}

const INSTALLED: Setup = Setup {
    packaged: true,
    portable: false,
    demo: false,
    checks_on: true,
    installer_starts: true,
};

impl Huddle {
    fn new(setup: Setup) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let saved = json!({ "onboarded": true, "checkUpdates": setup.checks_on });
        std::fs::write(&file, saved.to_string()).unwrap();
        let launch = Launch {
            demo: setup.demo,
            force_local: false,
        };
        let refresher = Refresher::new(Vec::new());
        let app = token_huddle::builder_with(mock_builder(), file, launch, refresher)
            .build(tauri::generate_context!())
            .unwrap();
        let calls = Calls::default();
        let (server, answers) = mpsc::channel();
        if setup.packaged {
            app.manage(Package {
                portable: setup.portable,
                updater: Box::new(Fake {
                    calls: calls.clone(),
                    answers: Mutex::new(answers),
                    installer_starts: setup.installer_starts,
                }),
            });
        }
        let settings = WebviewWindowBuilder::new(&app, "settings", Default::default())
            .build()
            .unwrap();
        Self {
            app,
            settings,
            calls,
            server,
            dir,
        }
    }

    fn invoke(&self, command: &str, body: Value) -> Value {
        let request = InvokeRequest {
            cmd: command.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "http://tauri.localhost".parse().unwrap(),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };
        let answer = get_ipc_response(&self.settings, request).unwrap();
        answer.deserialize().unwrap()
    }

    fn click_check(&self) -> Value {
        self.invoke("settings_check_updates", json!({}))
    }

    fn click_action(&self) -> Value {
        self.invoke("settings_update_action", json!({}))
    }

    fn switch(&self, on: bool) {
        let result = self.invoke("settings_set_check_updates", json!({ "on": on }));
        assert_eq!(result, json!({ "ok": true }));
    }

    /// The Updates section of the settings window.
    fn section(&self) -> Value {
        self.invoke("settings_get", json!({}))["updates"].clone()
    }

    fn shows(&self, status: &str) -> Value {
        wait_for(status, || self.section()["status"] == status);
        self.section()
    }

    /// The update item of the tray menu, with whether it can be clicked.
    fn tray_item(&self) -> Option<(String, bool)> {
        let items = tray::menu(self.app.handle()).unwrap().items().unwrap();
        items.iter().find_map(|item| match item {
            MenuItemKind::MenuItem(item) if item.id() == menu::UPDATE => {
                Some((item.text().unwrap(), item.is_enabled().unwrap()))
            }
            _ => None,
        })
    }

    fn tray_shows(&self, label: &str, clickable: bool) {
        let item = Some((label.to_owned(), clickable));
        wait_for(label, || self.tray_item() == item);
    }

    fn click_tray(&self) {
        tray::click(self.app.handle(), menu::UPDATE);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn called(&self, expected: &[&str]) {
        wait_for(&format!("{expected:?}"), || self.calls() == expected);
    }

    fn server(&self, answer: Answer) {
        self.server.send(answer).unwrap();
    }

    fn settings_file(&self) -> PathBuf {
        self.dir.path().join("settings.json")
    }
}

fn wait_for(what: &str, condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < WAIT, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn ok() -> Value {
    json!({ "ok": true })
}

fn nothing_to_install() -> Value {
    json!({ "ok": false, "error": "There is no update to install right now." })
}

// ------------------------------------------------------------------- tests

#[test]
fn settings_checks_offers_and_installs_only_on_a_click() {
    let huddle = Huddle::new(Setup {
        checks_on: false,
        ..INSTALLED
    });
    assert_eq!(huddle.section()["canCheck"], true);

    assert_eq!(huddle.click_check(), ok());
    let checking = huddle.shows("Checking for updates.");
    assert_eq!(checking["checking"], true);
    assert_eq!(checking["canCheck"], false);
    assert_eq!(huddle.click_check(), ok());
    huddle.server(UpToDate);
    huddle.shows("Token Huddle is up to date.");
    assert_eq!(
        huddle.calls(),
        ["check"],
        "a repeated click starts no check"
    );

    huddle.click_check();
    huddle.shows("Checking for updates.");
    huddle.server(Error);
    huddle.shows("Could not check for updates. Try again.");
    assert_eq!(huddle.click_action(), nothing_to_install());

    huddle.click_check();
    huddle.server(Found("99.0.0"));
    let offer = huddle.shows("Version 99.0.0 is available.");
    assert_eq!(offer["label"], "Install update 99.0.0");
    assert_eq!(offer["action"], "install");
    thread::sleep(QUIET);
    assert_eq!(huddle.calls(), ["check"; 3], "a check downloads nothing");

    assert_eq!(huddle.click_action(), ok());
    let downloading = huddle.shows("Downloading version 99.0.0.");
    assert_eq!(downloading["clickable"], false);
    assert_eq!(downloading["canCheck"], false);
    assert_eq!(huddle.click_action(), nothing_to_install());
    huddle.click_tray();
    huddle.click_check();
    huddle.server(Progress(41.6));
    huddle.tray_shows("Downloading update 99.0.0 (42%)", false);
    huddle.server(Downloaded);

    let all = ["check", "check", "check", "download 99.0.0", "install"];
    huddle.called(&all);
    huddle.shows("Restarting to install version 99.0.0.");
    huddle.tray_shows("Restarting to install 99.0.0", false);
    let saved = std::fs::read_to_string(huddle.settings_file()).unwrap();
    let saved: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["checkUpdates"], false);
}

#[test]
fn the_tray_offers_an_update_without_a_window_and_a_failed_download_can_be_tried_again() {
    let huddle = Huddle::new(INSTALLED);
    let settings = huddle.settings.clone();
    settings.destroy().unwrap();
    updates::start(huddle.app.handle(), Duration::ZERO, NEVER);
    huddle.server(Found("99.0.0"));
    huddle.tray_shows("Install update 99.0.0", true);

    huddle.click_tray();
    huddle.tray_shows("Downloading update 99.0.0 (0%)", false);
    huddle.server(Progress(70.0));
    huddle.tray_shows("Downloading update 99.0.0 (70%)", false);
    huddle.server(Error);
    huddle.tray_shows("Install update 99.0.0", true);

    huddle.click_tray();
    huddle.server(Downloaded);
    huddle.called(&["check", "download 99.0.0", "download 99.0.0", "install"]);
}

#[test]
fn an_installer_that_does_not_start_is_told_and_can_be_tried_again() {
    let huddle = Huddle::new(Setup {
        installer_starts: false,
        ..INSTALLED
    });
    huddle.click_check();
    huddle.server(Found("99.0.0"));
    huddle.shows("Version 99.0.0 is available.");
    huddle.click_action();
    huddle.server(Downloaded);

    let failed = huddle.shows("Update failed. Try again from the tray or Settings.");
    assert_eq!(failed["action"], "install");
    assert_eq!(huddle.click_action(), ok());
    huddle.shows("Downloading version 99.0.0.");
}

#[test]
fn background_checks_run_after_the_delay_and_then_at_the_interval_and_fail_quietly() {
    let huddle = Huddle::new(INSTALLED);
    let every = Duration::from_secs(1);
    let start = Instant::now();
    updates::start(huddle.app.handle(), Duration::from_millis(50), every);
    assert_eq!(huddle.calls().len(), 0);

    huddle.called(&["check"]);
    assert!(start.elapsed() >= Duration::from_millis(50));
    huddle.server(Error);
    wait_for("the end of the check", || {
        huddle.section()["checking"] == false
    });
    assert_eq!(huddle.section()["status"], "");
    assert_eq!(huddle.tray_item(), None);

    huddle.called(&["check", "check"]);
    // From the start, not from the first check.
    assert!(start.elapsed() >= every);
    huddle.server(Found("99.0.0"));
    huddle.tray_shows("Install update 99.0.0", true);
}

#[test]
fn the_switch_stops_the_checks_at_once_and_starts_them_with_one_check() {
    let huddle = Huddle::new(INSTALLED);
    let soon = Duration::from_millis(500);
    updates::start(huddle.app.handle(), soon, soon);

    huddle.switch(false);
    thread::sleep(soon + QUIET);
    assert!(huddle.calls().is_empty(), "{:?}", huddle.calls());
    assert_eq!(huddle.section()["status"], "Update checks are off.");

    updates::start(huddle.app.handle(), NEVER, NEVER);
    // The tray menu has the same switch.
    tray::click(huddle.app.handle(), "check-updates");
    huddle.called(&["check"]);
    huddle.server(Found("99.0.0"));
    huddle.tray_shows("Install update 99.0.0", true);

    // Off takes the offer away, also one that arrives late.
    huddle.click_check();
    huddle.shows("Checking for updates.");
    tray::click(huddle.app.handle(), "check-updates");
    huddle.server(Found("99.0.0"));
    thread::sleep(QUIET);
    huddle.shows("Update checks are off.");
    assert_eq!(huddle.tray_item(), None);
    assert_eq!(huddle.click_action(), nothing_to_install());
}

#[test]
fn turning_checks_off_does_not_stop_an_install_the_user_started() {
    let huddle = Huddle::new(INSTALLED);
    huddle.click_check();
    huddle.server(Found("99.0.0"));
    huddle.shows("Version 99.0.0 is available.");
    huddle.click_action();
    huddle.switch(false);
    huddle.server(Progress(73.0));
    huddle.tray_shows("Downloading update 99.0.0 (73%)", false);
    huddle.server(Downloaded);
    huddle.called(&["check", "download 99.0.0", "install"]);
}

#[test]
fn an_app_from_the_source_and_the_demo_never_ask_the_server() {
    let error = "Update checks require the installed or portable app.";
    let refused = json!({ "ok": false, "error": error });
    for (setup, status) in [
        (
            Setup {
                packaged: false,
                ..INSTALLED
            },
            "Updates are checked only in the installed and portable app.",
        ),
        (
            Setup {
                demo: true,
                ..INSTALLED
            },
            "",
        ),
    ] {
        let huddle = Huddle::new(setup);
        let soon = Duration::from_millis(1);
        updates::start(huddle.app.handle(), soon, soon);
        assert_eq!(huddle.click_check(), refused);
        huddle.switch(false);
        huddle.switch(true);
        assert_eq!(huddle.click_action(), nothing_to_install());
        thread::sleep(QUIET);
        assert!(huddle.calls().is_empty(), "{:?}", huddle.calls());
        let section = huddle.section();
        assert_eq!(section["status"], status);
        assert_eq!(section["canCheck"], false);
    }
}

#[test]
fn the_portable_app_opens_the_release_page_and_never_installs() {
    let huddle = Huddle::new(Setup {
        portable: true,
        ..INSTALLED
    });
    huddle.click_check();
    huddle.server(Found("99.0.0"));
    huddle.tray_shows("Download 99.0.0", true);
    assert_eq!(huddle.section()["action"], "open-release");

    let page = "open https://github.com/arkaslittlemind/token-huddle/releases/tag/v99.0.0";
    huddle.click_tray();
    huddle.called(&["check", page]);
    assert_eq!(huddle.click_action(), ok());
    huddle.called(&["check", page, page]);
    huddle.tray_shows("Download 99.0.0", true);
}

#[test]
fn a_version_that_is_not_valid_is_not_shown_or_opened() {
    for portable in [true, false] {
        let huddle = Huddle::new(Setup {
            portable,
            ..INSTALLED
        });
        huddle.click_check();
        huddle.server(Found("99.0.0/../../evil"));
        let section = huddle.shows("Could not check for updates. Try again.");
        assert!(!section.to_string().contains("evil"));
        assert_eq!(huddle.tray_item(), None);
        assert_eq!(huddle.click_action(), nothing_to_install());
        assert_eq!(huddle.calls(), ["check"]);
    }
}
