//! Ported from test/cleanup.test.js.

use std::{fs, path::Path, sync::Mutex};

use huddle_core::{
    cleanup::{Disconnected, disconnect_all},
    providers::{
        Account, Cache, Connection, ConnectionStatus, Context, Options, PROVIDERS, Plan, Provider,
        claude,
    },
};
use serde_json::{Value, json};
use tempfile::TempDir;

/// A throwaway Claude config folder holding `settings` (or none).
fn claude_home(settings: Option<Value>) -> TempDir {
    let home = tempfile::tempdir().unwrap();
    if let Some(settings) = settings {
        let text = serde_json::to_string_pretty(&settings).unwrap();
        fs::write(home.path().join("settings.json"), text).unwrap();
    }
    home
}

fn status_line(command: &str) -> Value {
    json!({ "statusLine": { "type": "command", "command": command } })
}

fn read_settings(home: &TempDir) -> String {
    fs::read_to_string(home.path().join("settings.json")).unwrap()
}

fn claude_card(key: &str, home: &TempDir) -> Value {
    json!({ "key": key, "provider": "claude", "options": { "home": home.path() } })
}

fn ok(key: &str) -> Disconnected {
    Disconnected {
        key: key.into(),
        result: Ok(()),
    }
}

fn failed(key: &str, error: &str) -> Disconnected {
    Disconnected {
        key: key.into(),
        result: Err(error.into()),
    }
}

#[test]
fn removes_token_huddle_status_lines_and_keeps_every_other_setting() {
    let data = tempfile::tempdir().unwrap();
    let mut settings = status_line(&claude::bridge_command(data.path(), "claude"));
    settings["theme"] = json!("dark");
    let home = claude_home(Some(settings));
    let snapshot = data.path().join("claude-claude.json");
    fs::write(&snapshot, "{}").unwrap();

    let results = disconnect_all(
        &json!([claude_card("claude", &home)]),
        PROVIDERS,
        data.path(),
    );

    assert_eq!(results, [ok("claude")]);
    let saved: Value = serde_json::from_str(&read_settings(&home)).unwrap();
    assert_eq!(saved, json!({ "theme": "dark" }));
    assert!(!snapshot.exists());
}

#[test]
fn leaves_a_users_own_and_a_linked_status_line_byte_for_byte() {
    let data = tempfile::tempdir().unwrap();
    let ours = claude::bridge_command(data.path(), "claude");
    let linked = claude_home(Some(status_line(&format!(
        "{ours} -PassThrough | my-script.sh"
    ))));
    let other = claude_home(Some(status_line("my-own-status-line.sh")));
    let before = [read_settings(&linked), read_settings(&other)];

    let results = disconnect_all(
        &json!([
            claude_card("claude", &linked),
            claude_card("claude-2", &other)
        ]),
        PROVIDERS,
        data.path(),
    );

    assert_eq!(results, [ok("claude"), ok("claude-2")]);
    assert_eq!([read_settings(&linked), read_settings(&other)], before);
}

#[test]
fn a_missing_settings_json_is_fine_and_is_not_created() {
    let data = tempfile::tempdir().unwrap();
    let home = claude_home(None);

    let results = disconnect_all(
        &json!([claude_card("claude", &home)]),
        PROVIDERS,
        data.path(),
    );

    assert_eq!(results, [ok("claude")]);
    assert!(!home.path().join("settings.json").exists());
}

type Disconnect = Box<dyn Fn(&Account) -> Result<(), String> + Send + Sync>;

struct Fake {
    id: &'static str,
    disconnect: Option<Disconnect>,
}

fn bridged(
    id: &'static str,
    disconnect: impl Fn(&Account) -> Result<(), String> + Send + Sync + 'static,
) -> Fake {
    Fake {
        id,
        disconnect: Some(Box::new(disconnect)),
    }
}

impl Provider for Fake {
    fn id(&self) -> &str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn accent(&self) -> &str {
        "#123456"
    }
    fn about(&self) -> &str {
        ""
    }
    fn detect(&self, _options: &Options) -> bool {
        panic!("the cleanup looks for no tools")
    }
    fn read(&self, _context: &Context, _cache: &mut Cache) -> Result<Value, String> {
        panic!("the cleanup reads no usage")
    }
    fn connection(&self) -> Option<&dyn Connection> {
        self.disconnect.as_ref().map(|_| self as &dyn Connection)
    }
}

impl Connection for Fake {
    fn status(&self, _account: &Account) -> ConnectionStatus {
        unimplemented!()
    }
    fn plan(&self, _account: &Account) -> Plan {
        unimplemented!()
    }
    fn connect(&self, _account: &Account) -> Result<(), String> {
        unimplemented!()
    }
    fn disconnect(&self, account: &Account) -> Result<(), String> {
        self.disconnect.as_ref().unwrap()(account)
    }
}

#[test]
fn skips_providers_without_a_connection_and_keeps_going_after_a_failure() {
    static CALLS: Mutex<Vec<Value>> = Mutex::new(Vec::new());
    let broken = bridged("broken", |_| Err("boom".into()));
    let worse = bridged("worse", |_| panic!("bang"));
    let fine = bridged("fine", |account| {
        CALLS.lock().unwrap().push(json!({
            "options": account.options,
            "key": account.key,
            "dataDir": account.data_dir,
        }));
        Ok(())
    });
    let auto = Fake {
        id: "auto",
        disconnect: None,
    };

    let results = disconnect_all(
        &json!([
            { "key": "broken", "provider": "broken", "options": {} },
            { "key": "auto", "provider": "auto", "options": {} },
            { "key": "gone", "provider": "unknown", "options": {} },
            { "key": "worse", "provider": "worse", "options": {} },
            // A card that the user has hidden is still connected.
            { "key": "fine-2", "provider": "fine", "enabled": false, "options": { "home": "x" } },
        ]),
        &[&broken, &worse, &fine, &auto],
        Path::new("D"),
    );

    assert_eq!(
        results,
        [
            failed("broken", "boom"),
            failed("worse", "The provider panicked"),
            ok("fine-2"),
        ]
    );
    assert_eq!(
        *CALLS.lock().unwrap(),
        [json!({ "options": { "home": "x" }, "key": "fine-2", "dataDir": "D" })]
    );
}

#[test]
fn tolerates_a_missing_or_malformed_instance_list() {
    for saved in [Value::Null, json!([null, "x"]), json!("x"), json!({})] {
        assert_eq!(disconnect_all(&saved, PROVIDERS, Path::new("D")), []);
    }
}

#[test]
fn checks_saved_card_keys_before_any_of_them_becomes_a_file_name() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("bridge");
    // Unchecked, claude-<key>.json would resolve to the file next to the data folder.
    fs::create_dir_all(data.join("claude-x")).unwrap();
    let outside = root.path().join("victim.json");
    fs::write(&outside, "keep me").unwrap();
    let home = claude_home(None);

    let results = disconnect_all(
        &json!([claude_card("x/../../victim", &home)]),
        PROVIDERS,
        &data,
    );

    // An invalid key falls back to the provider id, as on a normal start.
    assert_eq!(results, [ok("claude")]);
    assert_eq!(fs::read_to_string(&outside).unwrap(), "keep me");
}
