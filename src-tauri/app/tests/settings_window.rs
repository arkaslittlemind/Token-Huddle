//! The settings window's commands and its update event, on Tauri's mock
//! runtime with the app's real capabilities.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use huddle_core::{
    menu,
    providers::{
        Account, Cache, Connection, ConnectionStatus, Context, Link, Options, PROVIDERS, Plan,
        Provider,
        claude::{self, Claude},
    },
    snapshot::Launch,
};
use serde_json::{Map, Value, json};
use tauri::{
    App, Listener, Manager, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};
use token_huddle::{
    clipboard::Clipboard,
    consent::ConsentDialog,
    folder_picker::FolderPicker,
    refresh::{self, Refresher},
    settings_window, tray,
};

const WAIT: Duration = Duration::from_secs(10);

// --------------------------------------------------------------- providers

type Hook = Box<dyn Fn() + Send + Sync>;

/// What Alpha's connection did, what the dialog showed and what was copied.
type Calls = Arc<Mutex<Vec<Value>>>;

/// The same tools as in scripts/settings-parity.js: an account is found by
/// its file `data`, and only Alpha has a connection.
struct Fake {
    id: &'static str,
    name: &'static str,
    found: bool,
    /// Runs on every look into an account's folder.
    on_look: Hook,
    on_read: Hook,
    on_status: Hook,
    calls: Calls,
}

fn alpha() -> Fake {
    Fake {
        id: "alpha",
        name: "Alpha",
        found: true,
        on_look: Box::new(|| {}),
        on_read: Box::new(|| {}),
        on_status: Box::new(|| {}),
        calls: Calls::default(),
    }
}

fn beta() -> Fake {
    Fake {
        id: "beta",
        name: "Beta",
        found: false,
        ..alpha()
    }
}

impl Provider for Fake {
    fn id(&self) -> &str {
        self.id
    }
    fn name(&self) -> &str {
        self.name
    }
    fn accent(&self) -> &str {
        "#123456"
    }
    fn about(&self) -> &str {
        match self.id {
            "alpha" => "About Alpha.",
            _ => "About Beta.",
        }
    }
    fn detect(&self, options: &Options) -> bool {
        match options.get("home").and_then(Value::as_str) {
            Some(home) => {
                (self.on_look)();
                Path::new(home).join("data").exists()
            }
            None => self.found,
        }
    }
    fn read(&self, _context: &Context, _cache: &mut Cache) -> Result<Value, String> {
        (self.on_read)();
        Ok(json!({ "state": "ok", "source": "local" }))
    }
    fn connection(&self) -> Option<&dyn Connection> {
        (self.id == "alpha").then_some(self)
    }
}

impl Connection for Fake {
    fn status(&self, account: &Account) -> ConnectionStatus {
        (self.on_status)();
        match account.key {
            "alpha" => ConnectionStatus {
                state: "disconnected",
                detail: String::new(),
            },
            key => ConnectionStatus {
                state: "conflict",
                detail: format!("Card {key}"),
            },
        }
    }
    fn plan(&self, account: &Account) -> Plan {
        let home = account.options.get("home").and_then(Value::as_str);
        Plan {
            file: home.unwrap_or("file").into(),
            adds: "{\n  \"b\": 1,\n  \"a\": \"é\"\n}".into(),
            backup: "backup".into(),
        }
    }
    fn connect(&self, account: &Account) -> Result<(), String> {
        self.act("connect", account)
    }
    fn disconnect(&self, account: &Account) -> Result<(), String> {
        self.act("disconnect", account)
    }
    fn link(&self, account: &Account) -> Result<Link, String> {
        self.act("link", account)?;
        Ok(Link {
            prefix: "run \"C:\\é\"\t| ".into(),
            file: "file".into(),
        })
    }
}

impl Fake {
    /// Fails for the account in the folder `home`.
    fn act(&self, name: &str, account: &Account) -> Result<(), String> {
        let home = account.options.get("home");
        let data = account.data_dir.file_name().unwrap().to_str();
        let call = json!([name, account.key, home, data]);
        self.calls.lock().unwrap().push(call);
        match home.and_then(Value::as_str) {
            Some(home) if home.ends_with("home") => Err(format!("Could not {name}")),
            _ => Ok(()),
        }
    }
}

/// A hook that reports each call, then waits for a go.
fn gate() -> (Hook, Receiver<()>, Sender<()>) {
    let (called, calls) = mpsc::channel();
    let (go, gate) = mpsc::channel();
    let gate = Mutex::new(gate);
    let hook = move || {
        called.send(()).unwrap();
        gate.lock().unwrap().recv_timeout(WAIT).unwrap();
    };
    (Box::new(hook), calls, go)
}

// ----------------------------------------------------------------- harness

type Answer = Box<dyn FnMut() -> Result<bool, String> + Send>;

struct Huddle {
    app: App<MockRuntime>,
    widget: WebviewWindow<MockRuntime>,
    calls: Calls,
    /// What the user does in the consent dialog: agrees, unless a test sets another.
    answer: Arc<Mutex<Answer>>,
    copied: Arc<Mutex<Result<(), String>>>,
}

impl Huddle {
    /// The app on this settings file, without a settings window.
    fn on(file: PathBuf, providers: [Fake; 2]) -> Self {
        let calls = Calls::default();
        let providers = providers.map(|mut fake| {
            fake.calls = calls.clone();
            Box::leak(Box::new(fake)) as &'static dyn Provider
        });
        Self::with(file, &providers, calls)
    }

    /// No test reaches the real dialog or the real clipboard.
    fn with(file: PathBuf, providers: &[&'static dyn Provider], calls: Calls) -> Self {
        let app = token_huddle::builder_with(
            mock_builder(),
            file,
            Launch::default(),
            Refresher::new(providers.to_vec()),
        )
        .build(tauri::generate_context!())
        .unwrap();
        let answer: Arc<Mutex<Answer>> = Arc::new(Mutex::new(Box::new(|| Ok(true))));
        let copied = Arc::new(Mutex::new(Ok(())));
        let (log, answer_now) = (calls.clone(), answer.clone());
        app.manage(ConsentDialog(Box::new(move |consent| {
            let shown = json!(["ask", consent.title, consent.message, consent.detail]);
            log.lock().unwrap().push(shown);
            (answer_now.lock().unwrap())()
        })));
        let (log, copied_now) = (calls.clone(), copied.clone());
        app.manage(Clipboard(Box::new(move |text| {
            log.lock().unwrap().push(json!(["copy", text]));
            copied_now.lock().unwrap().clone()
        })));
        let widget = WebviewWindowBuilder::new(&app, "widget", Default::default())
            .build()
            .unwrap();
        Self {
            app,
            widget,
            calls,
            answer,
            copied,
        }
    }

    fn answer(&self, answer: impl FnMut() -> Result<bool, String> + Send + 'static) {
        *self.answer.lock().unwrap() = Box::new(answer);
    }

    /// The names of the calls since the last look.
    fn called(&self) -> Vec<String> {
        let calls = std::mem::take(&mut *self.calls.lock().unwrap());
        let name = |call: &Value| call[0].as_str().unwrap().to_owned();
        calls.iter().map(name).collect()
    }

    fn settings_window(&self) -> WebviewWindow<MockRuntime> {
        self.app.get_webview_window("settings").unwrap()
    }

    fn open_settings(&self) -> WebviewWindow<MockRuntime> {
        invoke(&self.widget, "huddle_open_settings", json!({})).unwrap();
        wait_for(|| self.app.get_webview_window("settings").is_some());
        self.settings_window()
    }
}

/// An app with a settings window, on a file with these cards.
fn huddle(instances: Value, providers: [Fake; 2]) -> (Huddle, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    fs::write(&file, json!({ "instances": instances }).to_string()).unwrap();
    let huddle = Huddle::on(file, providers);
    huddle.open_settings();
    (huddle, dir)
}

fn wait_for(condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < WAIT, "timed out");
        thread::sleep(Duration::from_millis(5));
    }
}

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str, body: Value) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: cmd.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "http://tauri.localhost".parse().unwrap(),
        body: InvokeBody::Json(body),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.into(),
    };
    get_ipc_response(window, request).map(|body| body.deserialize().unwrap())
}

/// The states sent to the settings window from now on.
fn updates(window: &WebviewWindow<MockRuntime>) -> Receiver<Value> {
    let (send, receive) = mpsc::channel();
    window.listen("settings:update", move |event| {
        let _ = send.send(serde_json::from_str(event.payload()).unwrap());
    });
    receive
}

fn saved(dir: &tempfile::TempDir) -> Value {
    let text = fs::read_to_string(dir.path().join("settings.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

// ------------------------------------------------------------------ parity

/// `settings:set-enabled` with its arguments, as src/renderer/bridge.js calls
/// it: by name, and without the ones that are undefined.
fn command(channel: &str, args: &[Value]) -> (String, Value) {
    let names: &[&str] = match channel {
        "settings:set-enabled" => &["key", "enabled"],
        "settings:set-alerts" => &["key", "on"],
        "settings:set-thresholds" => &["values"],
        "settings:move" => &["key", "direction"],
        "settings:remove" | "settings:connect" | "settings:disconnect" | "settings:link" => {
            &["key"]
        }
        "settings:add" => &["account"],
        "settings:set-check-updates" => &["on"],
        _ => &[],
    };
    assert!(args.len() <= names.len(), "{channel}");
    let names = names.iter().map(|name| (*name).to_owned());
    let body: Map<String, Value> = names.zip(args.iter().cloned()).collect();
    (channel.replace([':', '-'], "_"), body.into())
}

fn map_text(value: &Value, change: &dyn Fn(&str) -> String) -> Value {
    match value {
        Value::String(text) => change(text).into(),
        Value::Array(items) => items.iter().map(|item| map_text(item, change)).collect(),
        Value::Object(fields) => {
            let field = |(key, item): (&String, &Value)| (key.clone(), map_text(item, change));
            fields.iter().map(field).collect::<Map<_, _>>().into()
        }
        value => value.clone(),
    }
}

/// The same as `mask` in scripts/settings-parity.js.
fn mask(value: &Value, root: &str, version: &str) -> Value {
    let key = |text: &str, id: &str| {
        let Some((before, rest)) = text.split_once(&format!("{id}-")) else {
            return text.to_owned();
        };
        let is_key = rest.len() == 6 && rest.bytes().all(|b| b.is_ascii_hexdigit());
        let rest = if is_key { "######" } else { rest };
        format!("{before}{id}-{rest}")
    };
    map_text(value, &|text| {
        if text == version {
            return "{version}".into();
        }
        key(&key(&text.replace(root, "{root}"), "alpha"), "beta")
    })
}

/// Runs the steps of one case and compares every result and update with Electron's.
fn compare(case: &Value, expected: &Value) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_str().unwrap();
    for folder in ["work", "home", "empty"] {
        fs::create_dir(dir.path().join(folder)).unwrap();
    }
    for folder in ["work", "home"] {
        fs::write(dir.path().join(folder).join("data"), "").unwrap();
    }
    // The script joins with a forward slash, and Windows takes both.
    let fill = |value: &Value, added: &str| {
        map_text(value, &|text| {
            text.replace("{root}", root).replace("{added}", added)
        })
    };
    let file = dir.path().join("settings.json");
    if case["settings"].is_object() {
        fs::write(&file, fill(&case["settings"], "").to_string()).unwrap();
    }

    let huddle = Huddle::on(file.clone(), [alpha(), beta()]);
    let picked = fill(&case["picked"], "").as_str().map(str::to_owned);
    huddle
        .app
        .manage(FolderPicker(Box::new(move || picked.clone())));
    let agree = case["agree"] != false;
    huddle.answer(move || Ok(agree));
    let version = huddle.app.package_info().version.to_string();
    invoke(&huddle.widget, "huddle_refresh", json!({})).unwrap();
    let window = huddle.open_settings();
    let updates = updates(&window);

    let mut added = String::new();
    let steps = case["steps"].as_array().unwrap();
    let expected_steps = expected["steps"].as_array().unwrap();
    assert_eq!(steps.len(), expected_steps.len());
    for (step, expected) in steps.iter().zip(expected_steps) {
        let name = format!("{}: {step}", case["name"]);
        let step = fill(step, &added);
        let (channel, args) = step.as_array().unwrap().split_first().unwrap();
        let result = if channel == "close" {
            settings_window::closed(huddle.app.handle());
            Value::Null
        } else {
            let (cmd, body) = command(channel.as_str().unwrap(), args);
            invoke(&window, &cmd, body).unwrap()
        };
        assert_eq!(mask(&result, root, &version), expected[0], "{name}");
        let calls = json!(std::mem::take(&mut *huddle.calls.lock().unwrap()));
        let none = json!([]);
        let expected_calls = expected.get(2).unwrap_or(&none);
        assert_eq!(&mask(&calls, root, &version), expected_calls, "{name}");
        if channel == "close" {
            // The mock window is still there, so it gets an update that Electron cannot send.
            updates.recv_timeout(WAIT).unwrap();
            continue;
        }

        if expected[1].is_null() {
            let update = updates.recv_timeout(Duration::from_millis(30));
            assert!(update.is_err(), "{name} pushed {update:?}");
            continue;
        }
        let update = updates.recv_timeout(WAIT).unwrap();
        assert_eq!(mask(&update, root, &version), expected[1], "{name}");
        let cards = update["cards"].as_array().unwrap();
        if let Some(card) = cards.iter().rfind(|card| card["removable"] == true) {
            added = card["key"].as_str().unwrap().into();
        }
    }

    let again = Huddle::on(file, [alpha(), beta()]);
    invoke(&again.widget, "huddle_refresh", json!({})).unwrap();
    let state = invoke(&again.open_settings(), "settings_get", json!({})).unwrap();
    assert_eq!(
        mask(&state, root, &version),
        expected["restarted"],
        "{} after a restart",
        case["name"]
    );
}

#[test]
fn every_step_gives_the_result_and_the_state_that_electron_gives() {
    let fixture = |name: &str| -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test/fixtures/settings-parity")
            .join(name);
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    };
    let cases = fixture("cases.json");
    let expected: BTreeMap<String, Value> =
        serde_json::from_value(fixture("expected.json")).unwrap();
    let cases = cases.as_array().unwrap();
    assert_eq!(cases.len(), expected.len());
    for case in cases {
        compare(case, &expected[case["name"].as_str().unwrap()]);
    }
}

// ---------------------------------------------------------------- commands

const WIDGET_COMMANDS: [&str; 7] = [
    "huddle_get",
    "huddle_refresh",
    "huddle_resize",
    "huddle_hide",
    "huddle_toggle_compact",
    "huddle_menu",
    "huddle_open_settings",
];

const SETTINGS_COMMANDS: [&str; 15] = [
    "settings_get",
    "settings_set_enabled",
    "settings_set_alerts",
    "settings_set_thresholds",
    "settings_move",
    "settings_remove",
    "settings_pick_folder",
    "settings_add",
    "settings_connect",
    "settings_disconnect",
    "settings_link",
    "settings_finish_onboarding",
    "settings_set_check_updates",
    "settings_check_updates",
    "settings_update_action",
];

/// The updater plugin's own commands, which could install without the offer.
const UPDATER_COMMANDS: [&str; 4] = [
    "plugin:updater|check",
    "plugin:updater|download",
    "plugin:updater|install",
    "plugin:updater|download_and_install",
];

/// The commands that the page can call are the first two lists above.
#[test]
fn the_bridge_calls_only_known_commands() {
    let bridge = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/renderer/bridge.js");
    let bridge = fs::read_to_string(bridge).unwrap();
    let mut called: Vec<String> = bridge
        .split("call('")
        .skip(1)
        .map(|rest| rest.split('\'').next().unwrap().replace([':', '-'], "_"))
        .collect();
    let mut known = [&WIDGET_COMMANDS[..], &SETTINGS_COMMANDS[..]].concat();
    called.sort_unstable();
    known.sort_unstable();
    assert_eq!(called, known);
}

#[test]
fn each_window_can_call_only_its_own_commands() {
    let (huddle, _dir) = huddle(json!([]), [alpha(), beta()]);
    let settings = huddle.settings_window();
    for (window, commands) in [
        (&huddle.widget, &SETTINGS_COMMANDS[..]),
        (&settings, &WIDGET_COMMANDS[..]),
        (&huddle.widget, &UPDATER_COMMANDS[..]),
        (&settings, &UPDATER_COMMANDS[..]),
    ] {
        for command in commands {
            let error = invoke(window, command, json!({})).unwrap_err();
            let error = error.as_str().unwrap();
            assert!(
                error.contains("not allowed"),
                "{command} from {}: {error}",
                window.label()
            );
        }
    }
}

// -------------------------------------------------------------- connection

fn work_account() -> Value {
    json!([
        { "key": "alpha", "provider": "alpha" },
        { "key": "alpha-0a0a0a", "provider": "alpha", "label": "Work", "options": { "home": "work" } },
    ])
}

/// The dialog can stay open for long, so the app works on meanwhile.
#[test]
fn a_card_that_is_removed_while_the_dialog_is_open_is_not_connected() {
    let (huddle, dir) = huddle(work_account(), [alpha(), beta()]);
    let window = huddle.settings_window();
    let page = window.clone();
    huddle.answer(move || {
        let key = json!({ "key": "alpha-0a0a0a" });
        assert_eq!(
            invoke(&page, "settings_remove", key),
            Ok(json!({ "ok": true }))
        );
        Ok(true)
    });

    let result = invoke(
        &window,
        "settings_connect",
        json!({ "key": "alpha-0a0a0a" }),
    );
    let error = "This card has nothing to connect";
    assert_eq!(result, Ok(json!({ "ok": false, "error": error })));
    assert_eq!(huddle.called(), ["ask", "disconnect"]);
    assert_eq!(saved(&dir)["instances"].as_array().unwrap().len(), 1);
}

#[test]
fn nothing_changes_when_the_dialog_or_the_clipboard_fails() {
    let (huddle, _dir) = huddle(work_account(), [alpha(), beta()]);
    let window = huddle.settings_window();
    let updates = updates(&window);
    let failed = Ok(json!({ "ok": false, "error": "Not now" }));

    huddle.answer(|| Err("Not now".into()));
    let connect = invoke(&window, "settings_connect", json!({ "key": "alpha" }));
    assert_eq!(connect, failed);
    assert_eq!(huddle.called(), ["ask"]);

    *huddle.copied.lock().unwrap() = Err("Not now".into());
    let link = invoke(&window, "settings_link", json!({ "key": "alpha" }));
    assert_eq!(link, failed);
    assert_eq!(huddle.called(), ["link", "copy"]);
    assert!(updates.recv_timeout(Duration::from_millis(30)).is_err());
}

/// The real provider, on temporary folders only: both cards have a folder of
/// their own, so nothing looks for Claude Code on this machine.
#[cfg(windows)]
#[test]
fn claude_code_is_connected_only_after_the_user_agrees_and_disconnected_with_its_card() {
    let dir = tempfile::tempdir().unwrap();
    let homes = ["one", "two"].map(|name| dir.path().join(name));
    let original = "{\n\t\"b\": 1,\n\t\"a\": 2\n}\n";
    for home in &homes {
        fs::create_dir(home).unwrap();
        fs::write(home.join("settings.json"), original).unwrap();
    }
    let app_dir = dir.path().join("Token Huddle");
    fs::create_dir(&app_dir).unwrap();
    let cards = json!({ "instances": [
        { "key": "claude", "provider": "claude", "options": { "home": homes[0] } },
        { "key": "claude-0a0a0a", "provider": "claude", "label": "Two", "options": { "home": homes[1] } },
    ] });
    fs::write(app_dir.join("settings.json"), cards.to_string()).unwrap();
    let huddle = Huddle::with(app_dir.join("settings.json"), &[&Claude], Calls::default());
    let window = huddle.open_settings();
    let key = json!({ "key": "claude-0a0a0a" });
    let file = homes[1].join("settings.json");
    let read = || fs::read_to_string(&file).unwrap();

    huddle.answer(|| Ok(false));
    let cancelled = invoke(&window, "settings_connect", key.clone());
    assert_eq!(cancelled, Ok(json!({ "ok": true, "cancelled": true })));
    assert_eq!(read(), original);
    assert_eq!(fs::read_dir(&homes[1]).unwrap().count(), 1);
    assert!(!app_dir.join("bridge").exists());
    let shown = huddle.calls.lock().unwrap()[0].clone();
    let shown = shown[3].as_str().unwrap();
    assert!(shown.contains(file.to_str().unwrap()), "{shown}");

    huddle.answer(|| Ok(true));
    let connected = invoke(&window, "settings_connect", key.clone());
    assert_eq!(connected, Ok(json!({ "ok": true })));
    let settings: Value = serde_json::from_str(&read()).unwrap();
    let command = claude::bridge_command(&app_dir.join("bridge"), "claude-0a0a0a");
    assert_eq!(settings["statusLine"]["command"], command);

    let removed = invoke(&window, "settings_remove", key);
    assert_eq!(removed, Ok(json!({ "ok": true })));
    assert_eq!(read(), original);
    let other = fs::read_to_string(homes[0].join("settings.json")).unwrap();
    assert_eq!(other, original);
}

// ----------------------------------------------------------------- updates

#[test]
fn a_change_during_a_refresh_is_saved_and_shown_when_it_ends() {
    let (hook, reads, go) = gate();
    let slow = Fake {
        on_read: hook,
        ..alpha()
    };
    let (huddle, dir) = huddle(
        json!([{ "key": "alpha", "provider": "alpha" }, { "key": "beta", "provider": "beta" }]),
        [slow, beta()],
    );
    fs::write(dir.path().join("data"), "").unwrap();
    let window = huddle.settings_window();
    let updates = updates(&window);

    refresh::spawn(huddle.app.handle(), false);
    reads.recv_timeout(WAIT).unwrap();
    let ok = Ok(json!({ "ok": true }));
    let change = |cmd: &str, body: Value| invoke(&window, cmd, body);
    let off = json!({ "key": "beta", "enabled": false });
    assert_eq!(change("settings_set_enabled", off), ok);
    let up = json!({ "key": "beta", "direction": -1 });
    assert_eq!(change("settings_move", up), ok);
    let account = json!({ "provider": "beta", "label": "Work", "home": dir.path() });
    assert_eq!(change("settings_add", json!({ "account": account })), ok);
    let levels = json!({ "values": ["50", "60"] });
    assert_eq!(change("settings_set_thresholds", levels), ok);
    assert!(updates.try_recv().is_err(), "the first refresh still runs");
    go.send(()).unwrap();

    let update = updates.recv_timeout(WAIT).unwrap();
    assert_eq!(update["thresholds"], json!([50, 60]));
    let cards = update["cards"].as_array().unwrap();
    let cards: Vec<Value> = cards
        .iter()
        .map(|c| json!([c["name"], c["enabled"]]))
        .collect();
    assert_eq!(
        json!(cards),
        json!([["Beta", false], ["Alpha", true], ["Beta · Work", true]])
    );
    let file = saved(&dir);
    assert_eq!(file["thresholds"], json!([50, 60]));
    assert_eq!(file["instances"][0]["enabled"], false);
    assert_eq!(file["instances"][2]["label"], "Work");
}

#[test]
fn a_change_while_the_folder_of_a_new_account_is_checked_is_not_lost() {
    let (hook, looks, go) = gate();
    let slow = Fake {
        on_look: hook,
        ..beta()
    };
    let cards =
        json!([{ "key": "alpha", "provider": "alpha" }, { "key": "beta", "provider": "beta" }]);
    let (huddle, dir) = huddle(cards, [alpha(), slow]);
    fs::write(dir.path().join("data"), "").unwrap();
    let window = huddle.settings_window();

    let account = json!({ "provider": "beta", "label": "Work", "home": dir.path() });
    let adding = {
        let window = window.clone();
        thread::spawn(move || invoke(&window, "settings_add", json!({ "account": account })))
    };
    looks.recv_timeout(WAIT).unwrap();
    let off = json!({ "key": "alpha", "enabled": false });
    invoke(&window, "settings_set_enabled", off).unwrap();
    go.send(()).unwrap();
    // The list has changed, so it looks again.
    go.send(()).unwrap();
    assert_eq!(adding.join().unwrap(), Ok(json!({ "ok": true })));

    let file = saved(&dir);
    assert_eq!(file["instances"][0]["enabled"], false);
    assert_eq!(file["instances"][2]["label"], "Work");
}

/// The state reads files, so it is built on another thread than the changes.
#[test]
fn a_slow_state_holds_up_no_click_and_never_replaces_a_newer_one() {
    let (hook, statuses, go) = gate();
    let first = AtomicBool::new(true);
    let slow_once = Fake {
        on_status: Box::new(move || {
            if first.swap(false, SeqCst) {
                hook();
            }
        }),
        ..alpha()
    };
    let cards = json!([{ "key": "alpha", "provider": "alpha" }]);
    let (huddle, _dir) = huddle(cards, [slow_once, beta()]);
    let updates = updates(&huddle.settings_window());
    let toggle = || tray::click(huddle.app.handle(), "check-updates");

    toggle();
    statuses.recv_timeout(WAIT).unwrap();
    toggle();
    let snapshot = invoke(&huddle.widget, "huddle_get", json!({}));
    assert!(snapshot.is_ok(), "the widget still answers");
    let early = updates.recv_timeout(Duration::from_millis(100));
    assert!(early.is_err(), "the second update overtook the first");
    go.send(()).unwrap();

    let enabled = || updates.recv_timeout(WAIT).unwrap()["updates"]["enabled"].clone();
    assert_eq!([enabled(), enabled()], [false, true]);
}

#[test]
fn only_the_settings_window_gets_its_state() {
    let (huddle, _dir) = huddle(json!([]), [alpha(), beta()]);
    let (widget, settings) = (updates(&huddle.widget), updates(&huddle.settings_window()));

    invoke(&huddle.widget, "huddle_toggle_compact", json!({})).unwrap();

    settings.recv_timeout(WAIT).unwrap();
    assert!(widget.try_recv().is_err());
}

// ------------------------------------------------------------------ window

#[test]
fn the_tray_menu_opens_the_window_and_opening_twice_is_harmless() {
    let dir = tempfile::tempdir().unwrap();
    let huddle = Huddle::on(dir.path().join("settings.json"), [alpha(), beta()]);
    assert!(huddle.app.get_webview_window("settings").is_none());

    tray::click(huddle.app.handle(), menu::OPEN_SETTINGS);
    tray::click(huddle.app.handle(), menu::OPEN_SETTINGS);

    // The tray alone has to open it, before the widget's own button does.
    wait_for(|| huddle.app.get_webview_window("settings").is_some());
    huddle.open_settings();
    assert_eq!(huddle.app.webview_windows().len(), 2);
}

#[test]
fn the_window_opens_by_itself_after_the_first_refresh_of_a_first_run_only() {
    for first_run in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        if !first_run {
            fs::write(&file, "{}").unwrap();
        }
        let (sent, reads) = mpsc::channel();
        let provider = Fake {
            on_read: Box::new(move || sent.send(()).unwrap()),
            ..alpha()
        };
        let huddle = Huddle::on(file, [provider, beta()]);
        let is_open = || huddle.app.get_webview_window("settings").is_some();

        refresh::start(huddle.app.handle(), Duration::from_millis(20));
        reads.recv_timeout(WAIT).unwrap();
        if first_run {
            wait_for(is_open);
            let state = invoke(&huddle.settings_window(), "settings_get", json!({}));
            assert_eq!(state.unwrap()["welcome"]["tools"][0]["found"], true);
        } else {
            // The third read starts long after the first refresh has ended.
            reads.recv_timeout(WAIT).unwrap();
            reads.recv_timeout(WAIT).unwrap();
            assert!(!is_open());
        }
    }
}

/// #21 and #22 add providers; the window lists them without a change here.
#[test]
fn the_real_providers_are_offered_for_a_new_account() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    // No card, so that nothing on this machine is read.
    fs::write(&file, "{}").unwrap();
    let app = token_huddle::builder(mock_builder(), file, Launch::default())
        .build(tauri::generate_context!())
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "settings", Default::default())
        .build()
        .unwrap();
    let state = invoke(&window, "settings_get", json!({})).unwrap();
    let ids: Vec<&Value> = (state["providers"].as_array().unwrap().iter())
        .map(|provider| &provider["id"])
        .collect();
    let known: Vec<&str> = PROVIDERS.iter().map(|provider| provider.id()).collect();
    assert_eq!(ids, known);
}
