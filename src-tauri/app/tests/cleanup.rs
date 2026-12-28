//! `--uninstall-cleanup`: what the executable does with it, and that nothing
//! can keep it from ending. What a disconnect does is in core/tests/cleanup.rs.
#![cfg(windows)]

use std::{
    fs,
    path::Path,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

use huddle_core::providers::{
    Account, Cache, Connection, ConnectionStatus, Context, Options, Plan, Provider, claude,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use token_huddle::{cleanup::clean, login_item::LoginItem};

const NAME: &str = "com.arkaslittlemind.tokenhuddle";
const LIMIT: Duration = Duration::from_secs(10);

/// The folders of a user, all empty.
struct Home(TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        for dir in ["Token Huddle/bridge", "claude", "no-runtime"] {
            fs::create_dir_all(home.0.path().join(dir)).unwrap();
        }
        home
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.0.path().join(file), text).unwrap();
    }

    fn read(&self, file: &str) -> Value {
        serde_json::from_str(&fs::read_to_string(self.0.path().join(file)).unwrap()).unwrap()
    }

    /// Claude Code as Connect leaves it for the card `key`.
    fn connect_claude(&self, key: &str) {
        let command = claude::bridge_command(&self.0.path().join("Token Huddle/bridge"), key);
        let line = json!({ "type": "command", "command": command });
        let settings = json!({ "theme": "dark", "statusLine": line });
        self.write("claude/settings.json", &settings.to_string());
    }

    /// A debug build never touches the login item, so this is safe to run.
    #[cfg(debug_assertions)]
    fn start(&self) -> Child {
        let home = self.0.path();
        Command::new(env!("CARGO_BIN_EXE_token-huddle"))
            .arg("--uninstall-cleanup")
            .env("APPDATA", home)
            .env("CLAUDE_CONFIG_DIR", home.join("claude"))
            .env("CODEX_HOME", home.join("codex"))
            .env("XDG_DATA_HOME", home.join("opencode"))
            .env("WEBVIEW2_USER_DATA_FOLDER", home.join("webview"))
            // As on a PC without the WebView2 runtime: an empty folder.
            .env(
                "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
                home.join("no-runtime"),
            )
            .spawn()
            .unwrap()
    }

    #[cfg(debug_assertions)]
    fn uninstall(&self) {
        let mut process = self.start();
        let deadline = Instant::now() + LIMIT;
        let status = loop {
            if let Some(status) = process.try_wait().unwrap() {
                break status;
            }
            if Instant::now() > deadline {
                process.kill().unwrap();
                panic!("the cleanup did not end");
            }
            thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(status.code(), Some(0));
        assert!(!self.0.path().join("webview").exists(), "no WebView2");
    }
}

#[cfg(debug_assertions)]
#[test]
fn the_executable_disconnects_claude_code_and_exits_0() {
    let home = Home::new();
    home.connect_claude("claude");
    let settings =
        json!({ "compact": true, "instances": [{ "key": "claude", "provider": "claude" }] });
    home.write("Token Huddle/settings.json", &settings.to_string());

    home.uninstall();

    assert_eq!(
        home.read("claude/settings.json"),
        json!({ "theme": "dark" })
    );
    assert_eq!(home.read("Token Huddle/settings.json"), settings, "kept");
}

#[cfg(debug_assertions)]
#[test]
fn the_executable_exits_0_when_the_settings_cannot_be_read() {
    for damage in ["{ not json", "[]", ""] {
        let home = Home::new();
        home.connect_claude("claude");
        home.write("Token Huddle/settings.json", damage);

        home.uninstall();

        assert!(home.read("claude/settings.json")["statusLine"].is_object());
    }
    let home = Home::new();
    fs::create_dir(home.0.path().join("Token Huddle/settings.json")).unwrap();
    home.uninstall();
    fs::remove_dir_all(home.0.path().join("Token Huddle")).unwrap();
    home.uninstall();
}

// ------------------------------------------------ with a login item of its own

fn reg(args: &[&str]) -> bool {
    Command::new("reg")
        .args(args)
        .output()
        .unwrap()
        .status
        .success()
}

/// A login item in a throwaway registry key.
struct Registry(String);

impl Registry {
    /// Turned on, for another copy of Token Huddle.
    fn new(test: &str) -> Self {
        let key = format!(r"Software\Token Huddle test {test} {}", std::process::id());
        let registry = Self(key);
        let run = registry.run();
        assert!(reg(&["add", &run, "/v", NAME, "/d", "other.exe", "/f"]));
        assert!(reg(&[
            "add",
            &run,
            "/v",
            "Another program",
            "/d",
            "x.exe",
            "/f"
        ]));
        registry
    }

    fn run(&self) -> String {
        format!(r"HKCU\{}\Run", self.0)
    }

    fn login_item(&self) -> LoginItem {
        LoginItem::at(&self.0, Path::new(r"C:\Token Huddle\token-huddle.exe"))
    }

    fn assert_turned_off(&self) {
        assert!(!reg(&["query", &self.run(), "/v", NAME]));
        assert!(reg(&["query", &self.run(), "/v", "Another program"]));
    }
}

impl Drop for Registry {
    fn drop(&mut self) {
        reg(&["delete", &format!(r"HKCU\{}", self.0), "/f"]);
    }
}

/// A tool whose disconnect never returns.
struct Hangs;

impl Provider for Hangs {
    fn id(&self) -> &str {
        "hangs"
    }
    fn name(&self) -> &str {
        "Hangs"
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
        unimplemented!()
    }
    fn connection(&self) -> Option<&dyn Connection> {
        Some(self)
    }
}

impl Connection for Hangs {
    fn status(&self, _account: &Account) -> ConnectionStatus {
        unimplemented!()
    }
    fn plan(&self, _account: &Account) -> Plan {
        unimplemented!()
    }
    fn connect(&self, _account: &Account) -> Result<(), String> {
        unimplemented!()
    }
    fn disconnect(&self, _account: &Account) -> Result<(), String> {
        loop {
            thread::park();
        }
    }
}

#[test]
fn the_login_item_is_turned_off_when_the_settings_cannot_be_read() {
    let registry = Registry::new("unreadable");
    let home = Home::new();
    home.write("Token Huddle/settings.json", "{ not json");

    clean(
        home.0.path().join("Token Huddle/settings.json"),
        Some(registry.login_item()),
        Vec::new(),
        LIMIT,
    );

    registry.assert_turned_off();
}

#[test]
fn a_disconnect_that_hangs_ends_at_the_limit_with_the_login_item_off() {
    let registry = Registry::new("hangs");
    let home = Home::new();
    let settings = json!({ "instances": [{ "key": "hangs", "provider": "hangs" }] });
    home.write("Token Huddle/settings.json", &settings.to_string());
    let limit = Duration::from_millis(500);
    let start = Instant::now();

    clean(
        home.0.path().join("Token Huddle/settings.json"),
        Some(registry.login_item()),
        vec![&Hangs],
        limit,
    );

    assert!(start.elapsed() >= limit, "it waits for a slow disconnect");
    assert!(start.elapsed() < LIMIT);
    registry.assert_turned_off();
}
