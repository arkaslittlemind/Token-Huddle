//! Refreshing through the commands, on Tauri's mock runtime with the app's
//! real capabilities.

use std::{
    fs,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use huddle_core::{
    menu,
    providers::{Cache, Context, Options, Provider},
    snapshot::Launch,
};
use serde_json::{Value, json};
use tauri::{
    Listener, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};
use token_huddle::{
    refresh::{self, Refresher},
    tray,
};

const WAIT: Duration = Duration::from_secs(10);

struct Harness {
    app: tauri::App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    dir: tempfile::TempDir,
}

impl Harness {
    /// The app with this settings file; `None` for the real providers.
    fn new(settings: &Value, provider: Option<&'static dyn Provider>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        fs::write(&file, settings.to_string()).unwrap();
        let launch = Launch::default();
        let builder = match provider {
            Some(provider) => token_huddle::builder_with(
                mock_builder(),
                file,
                launch,
                Refresher::new(vec![provider]),
            ),
            None => token_huddle::builder(mock_builder(), file, launch),
        };
        let app = builder.build(tauri::generate_context!()).unwrap();
        let window = WebviewWindowBuilder::new(&app, "widget", Default::default())
            .build()
            .unwrap();
        Self { app, window, dir }
    }

    fn get(&self) -> Value {
        invoke(&self.window, "huddle_get")
    }

    fn saved(&self) -> Value {
        let text = fs::read_to_string(self.dir.path().join("settings.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }
}

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str) -> Value {
    let request = InvokeRequest {
        cmd: cmd.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "http://tauri.localhost".parse().unwrap(),
        body: InvokeBody::Json(json!({})),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.into(),
    };
    let body = get_ipc_response(window, request).unwrap();
    body.deserialize().unwrap()
}

type Read = Box<dyn Fn(&Context) + Send + Sync>;

/// A tool that is always found; `read` runs on every read.
struct Fake(Read);

fn fake(read: impl Fn(&Context) + Send + Sync + 'static) -> Option<&'static dyn Provider> {
    Some(Box::leak(Box::new(Fake(Box::new(read)))))
}

impl Provider for Fake {
    fn id(&self) -> &str {
        "fake"
    }
    fn name(&self) -> &str {
        "Fake"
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
    fn read(&self, context: &Context, _cache: &mut Cache) -> Result<Value, String> {
        (self.0)(context);
        Ok(json!({ "state": "ok", "source": "local" }))
    }
}

/// A tool whose reads wait: each one reports its start, then waits for a go.
fn waiting() -> (Option<&'static dyn Provider>, Receiver<()>, Sender<()>) {
    let (started, starts) = mpsc::channel();
    let (go, gate) = mpsc::channel();
    let gate = Mutex::new(gate);
    let provider = fake(move |_| {
        started.send(()).unwrap();
        gate.lock().unwrap().recv_timeout(WAIT).unwrap();
    });
    (provider, starts, go)
}

fn claude_home(tokens: u32) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("projects").join("project");
    fs::create_dir_all(&project).unwrap();
    let record = json!({
        "type": "assistant",
        "timestamp": "2026-11-17T12:00:00.000Z",
        "message": { "id": "m", "usage": { "input_tokens": tokens } },
    });
    fs::write(project.join("session.jsonl"), record.to_string()).unwrap();
    home
}

fn claude_card(key: &str, label: Option<&str>, home: &Path) -> Value {
    json!({
        "key": key,
        "provider": "claude",
        "label": label,
        "enabled": true,
        "alerts": true,
        "options": { "home": home },
    })
}

#[test]
fn a_refresh_reads_every_claude_account_as_its_own_card() {
    let (personal, work) = (claude_home(1), claude_home(2));
    let harness = Harness::new(
        &json!({ "instances": [
            claude_card("claude", None, personal.path()),
            claude_card("claude-abc123", Some("Work"), work.path()),
        ] }),
        None,
    );
    let (sent, updates) = mpsc::channel();
    harness.window.listen("huddle:update", move |event| {
        let _ = sent.send(event.payload().to_owned());
    });
    assert_eq!(harness.get()["ready"], false);

    invoke(&harness.window, "huddle_refresh");

    let snapshot = harness.get();
    assert_eq!(snapshot["ready"], true);
    let cards = snapshot["providers"].as_array().unwrap();
    let names: Vec<&Value> = cards.iter().map(|card| &card["name"]).collect();
    assert_eq!(names, ["Claude Code", "Claude Code · Work"]);
    // 2026-11-17T12:00:00Z
    assert_eq!(cards[0]["updatedAt"], 1_794_916_800_000_i64);
    assert_eq!(cards[0]["via"], "Claude Code session files");

    let update: Value = serde_json::from_str(&updates.recv_timeout(WAIT).unwrap()).unwrap();
    assert_eq!(update, snapshot, "the widget is told");
}

#[test]
fn a_refresh_keeps_the_settings_of_0_1_4() {
    let home = claude_home(1);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures")
        .join("settings-0.1.4.json");
    let mut settings: Value = serde_json::from_str(&fs::read_to_string(fixture).unwrap()).unwrap();
    // Not the developer's own folder.
    settings["instances"][0]["options"] = json!({ "home": home.path() });
    let harness = Harness::new(&settings, None);

    invoke(&harness.window, "huddle_refresh");
    invoke(&harness.window, "huddle_toggle_compact");

    settings["compact"] = json!(false);
    assert_eq!(harness.saved(), settings);
}

#[test]
fn a_tool_that_is_found_gets_a_card_in_the_settings_file() {
    let codex = json!({ "key": "codex", "provider": "codex", "options": {} });
    let harness = Harness::new(&json!({ "instances": [codex] }), fake(|_| {}));

    invoke(&harness.window, "huddle_refresh");

    let found = json!({
        "key": "fake",
        "provider": "fake",
        "label": null,
        "enabled": true,
        "alerts": true,
        "options": {},
    });
    assert_eq!(harness.saved()["instances"], json!([codex, found]));
    assert_eq!(harness.get()["providers"][0]["key"], "fake");
}

#[test]
fn the_window_answers_and_a_second_refresh_is_dropped_while_one_runs() {
    let (provider, starts, go) = waiting();
    let harness = Harness::new(&json!({}), provider);

    let window = harness.window.clone();
    let first = thread::spawn(move || invoke(&window, "huddle_refresh"));
    starts.recv_timeout(WAIT).unwrap();

    assert_eq!(harness.get()["ready"], false, "still reading");
    invoke(&harness.window, "huddle_toggle_compact");
    assert_eq!(harness.get()["compact"], true);
    invoke(&harness.window, "huddle_refresh");
    assert!(starts.try_recv().is_err(), "a second read started");
    assert_eq!(harness.get()["ready"], false);

    go.send(()).unwrap();
    first.join().unwrap();
    assert_eq!(harness.get()["ready"], true);
    assert_eq!(harness.get()["compact"], true);

    go.send(()).unwrap();
    invoke(&harness.window, "huddle_refresh");
    assert!(starts.try_recv().is_ok(), "the next refresh runs again");
}

/// A menu click arrives on the main thread, which must not wait for the reads.
#[test]
fn a_menu_click_that_refreshes_returns_while_the_cards_are_read() {
    let (sent, reads) = mpsc::channel();
    let (go, gate) = mpsc::channel();
    let gate = Mutex::new(gate);
    let harness = Harness::new(
        &json!({}),
        fake(move |context| {
            sent.send((context.force, context.local_only)).unwrap();
            gate.lock().unwrap().recv_timeout(WAIT).unwrap();
        }),
    );
    let (sent, updates) = mpsc::channel();
    harness.window.listen("huddle:update", move |_| {
        let _ = sent.send(());
    });

    for (item, local_only) in [(menu::REFRESH, false), ("local-only", true)] {
        tray::click(harness.app.handle(), item);

        assert_eq!(reads.recv_timeout(WAIT), Ok((true, local_only)), "{item}");
        assert!(updates.try_recv().is_err(), "{item} is still reading");
        go.send(()).unwrap();
        updates.recv_timeout(WAIT).unwrap();
    }
}

#[test]
fn only_a_refresh_by_the_user_is_forced() {
    let (sent, forced) = mpsc::channel();
    let harness = Harness::new(
        &json!({}),
        fake(move |context| {
            let _ = sent.send(context.force);
        }),
    );

    invoke(&harness.window, "huddle_refresh");
    assert_eq!(forced.recv_timeout(WAIT), Ok(true));

    refresh::start(harness.app.handle(), Duration::from_millis(20));
    for _ in 0..3 {
        assert_eq!(forced.recv_timeout(WAIT), Ok(false), "the poll goes on");
    }
}

#[test]
fn refreshes_that_take_longer_than_the_poll_never_overlap() {
    static RUNNING: AtomicUsize = AtomicUsize::new(0);
    static MOST: AtomicUsize = AtomicUsize::new(0);
    static READS: AtomicUsize = AtomicUsize::new(0);
    let harness = Harness::new(
        &json!({}),
        fake(|_| {
            MOST.fetch_max(RUNNING.fetch_add(1, SeqCst) + 1, SeqCst);
            thread::sleep(Duration::from_millis(30));
            RUNNING.fetch_sub(1, SeqCst);
            READS.fetch_add(1, SeqCst);
        }),
    );

    refresh::start(harness.app.handle(), Duration::from_millis(5));
    while READS.load(SeqCst) < 5 {
        invoke(&harness.window, "huddle_refresh");
        thread::sleep(Duration::from_millis(1));
    }

    assert_eq!(MOST.load(SeqCst), 1);
}

#[test]
fn local_only_reaches_the_provider() {
    let (sent, local) = mpsc::channel();
    let harness = Harness::new(
        &json!({ "localOnly": true }),
        fake(move |context| {
            let _ = sent.send(context.local_only);
        }),
    );
    invoke(&harness.window, "huddle_refresh");
    assert_eq!(local.recv_timeout(WAIT), Ok(true));
}
