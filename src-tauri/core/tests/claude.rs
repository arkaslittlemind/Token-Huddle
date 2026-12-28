//! Ported from test/claude.test.js. The text of the files that Connect and
//! Disconnect write is compared with Electron's in connect_parity.rs.

use std::{fs, path::PathBuf};

use huddle_core::providers::{
    Account, Cache, Connection, ConnectionStatus, Context, Options, Provider,
    claude::{self, Claude},
};
use serde_json::{Value, json};
use tempfile::TempDir;

/// Before both reset times in the fixture.
const NOW: i64 = 1_794_690_000_000;

/// A throwaway Claude config folder and Token Huddle data folder.
struct Dirs {
    home: TempDir,
    data: TempDir,
}

impl Dirs {
    fn new() -> Self {
        Self {
            home: tempfile::tempdir().unwrap(),
            data: tempfile::tempdir().unwrap(),
        }
    }

    fn with_settings(settings: Value) -> Self {
        let dirs = Self::new();
        dirs.settings(&settings.to_string());
        dirs
    }

    /// As after Connect.
    fn connected() -> Self {
        let dirs = Self::new();
        dirs.status_line(&dirs.command("claude"));
        dirs
    }

    fn settings_file(&self) -> PathBuf {
        self.home.path().join("settings.json")
    }

    fn settings(&self, text: &str) {
        fs::write(self.settings_file(), text).unwrap();
    }

    fn saved_text(&self) -> String {
        fs::read_to_string(self.settings_file()).unwrap()
    }

    fn saved(&self) -> Value {
        serde_json::from_str(&self.saved_text()).unwrap()
    }

    fn files(&self) -> Vec<String> {
        let entries = fs::read_dir(self.home.path()).unwrap();
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort_unstable();
        names
    }

    fn connect(&self) -> Result<(), String> {
        self.with_account("claude", "windows", |account| {
            connection().connect(&account)
        })
    }

    fn disconnect(&self) -> Result<(), String> {
        self.with_account("claude", "windows", |account| {
            connection().disconnect(&account)
        })
    }

    fn status_line(&self, command: &str) {
        self.settings(
            &json!({ "statusLine": { "type": "command", "command": command } }).to_string(),
        );
    }

    fn command(&self, key: &str) -> String {
        claude::bridge_command(self.data.path(), key)
    }

    /// The user's own command with this card's prefix pasted in front.
    fn linked(&self, key: &str) -> String {
        format!(
            "{} -PassThrough | bash ~/.claude/my-line.sh",
            self.command(key)
        )
    }

    fn snapshot_file(&self) -> PathBuf {
        claude::output_path(self.data.path(), "claude")
    }

    fn snapshot(&self, snapshot: &Value) {
        fs::write(self.snapshot_file(), snapshot.to_string()).unwrap();
    }

    fn with_account<T>(&self, key: &str, platform: &str, run: impl FnOnce(Account) -> T) -> T {
        let mut options = Options::new();
        options.insert("home".into(), json!(self.home.path()));
        run(Account {
            options: &options,
            key,
            data_dir: self.data.path(),
            platform,
        })
    }

    fn status_of(&self, key: &str) -> ConnectionStatus {
        self.with_account(key, "windows", |account| connection().status(&account))
    }

    fn status(&self) -> ConnectionStatus {
        self.status_of("claude")
    }

    fn read_at(&self, now: i64) -> Value {
        self.read_on("windows", now)
    }

    fn read_on(&self, platform: &str, now: i64) -> Value {
        self.with_account("claude", platform, |account| {
            let context = Context {
                account,
                local_only: false,
                force: false,
                now,
            };
            Claude.read(&context, &mut Cache::default()).unwrap()
        })
    }

    fn read(&self) -> Value {
        self.read_at(NOW)
    }
}

fn connection() -> &'static dyn Connection {
    Claude.connection().expect("Claude Code has a connection")
}

/// What the status line script saves for the recorded input.
fn usage() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/claude-statusline-input.json");
    let input: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    json!({ "captured_at": 1_794_689_000, "rate_limits": input["rate_limits"] })
}

fn message(reading: &Value) -> &str {
    reading["message"].as_str().unwrap()
}

#[test]
fn the_status_follows_the_status_line_in_claude_codes_settings() {
    let dirs = Dirs::with_settings(json!({ "model": "example" }));
    assert_eq!(
        dirs.status(),
        ConnectionStatus {
            state: "disconnected",
            detail: String::new()
        }
    );
    assert_eq!(Dirs::new().status().state, "disconnected", "no file yet");

    dirs.status_line(&dirs.command("claude"));
    assert_eq!(dirs.status().state, "connected");
    assert!(!dirs.command("claude").contains('\\'), "forward slashes");
}

#[test]
fn the_users_own_status_line_is_a_conflict() {
    let dirs = Dirs::new();
    dirs.status_line("~/.claude/my-statusline.sh");
    let status = dirs.status();
    assert_eq!(status.state, "conflict");
    assert!(status.detail.contains("own status line"));
}

#[test]
fn a_settings_file_that_cannot_be_parsed_is_an_error() {
    let dirs = Dirs::new();
    for text in ["{ \"model\": \"example\", // comment\n}", "[]", "null", ""] {
        dirs.settings(text);
        assert_eq!(dirs.status().state, "error", "{text}");
    }
    dirs.settings("\u{feff}{}");
    assert_eq!(dirs.status().state, "disconnected", "a BOM is fine");
}

#[test]
fn a_second_account_connects_to_its_own_output_file() {
    let dirs = Dirs::new();
    let command = dirs.command("claude-abc123");
    assert!(command.ends_with("/claude-claude-abc123.json\""));
    dirs.status_line(&command);
    assert_eq!(dirs.status_of("claude-abc123").state, "connected");
    assert_eq!(dirs.status().state, "disconnected");
}

#[test]
fn connecting_is_offered_on_windows_only_for_now() {
    let dirs = Dirs::with_settings(json!({}));
    dirs.with_account("claude", "macos", |account| {
        let status = connection().status(&account);
        assert_eq!(status.state, "unsupported");
        assert_eq!(connection().connect(&account), Err(status.detail));
        let link = connection().link(&account);
        assert!(link.unwrap_err().contains("Windows only"));
    });
    assert_eq!(dirs.saved_text(), "{}");
    assert_eq!(fs::read_dir(dirs.data.path()).unwrap().count(), 0);
}

#[test]
fn reads_the_usage_claude_code_handed_over() {
    let dirs = Dirs::connected();
    dirs.snapshot(&usage());

    let reading = dirs.read();

    assert_eq!(reading["state"], "ok");
    assert_eq!(reading["source"], "local");
    assert_eq!(reading["via"], "Claude Code status line");
    assert_eq!(reading["updatedAt"].as_f64(), Some(1_794_689_000_000.0));
    let windows: Vec<_> = reading["windows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            (
                w["label"].as_str().unwrap(),
                w["short"].as_str().unwrap(),
                w["usedPercent"].as_f64().unwrap(),
                w["resetsAt"].as_f64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        windows,
        [
            ("Session", "5h", 23.5, 1_794_700_800_000.0),
            ("Weekly", "7d", 41.2, 1_794_960_000_000.0),
        ]
    );
}

#[test]
fn a_window_past_its_reset_time_reads_as_empty() {
    let dirs = Dirs::connected();
    dirs.snapshot(&usage());
    let reading = dirs.read_at(1_794_700_801_000);
    assert_eq!(reading["windows"][0]["usedPercent"], 0.0);
    assert_eq!(reading["windows"][1]["usedPercent"], 41.2);
}

#[test]
fn says_what_to_do_when_there_is_no_reading() {
    let dirs = Dirs::with_settings(json!({}));
    assert!(message(&dirs.read()).contains("Open Settings to connect"));

    let waiting = Dirs::connected().read();
    assert_eq!(waiting["state"], "missing");
    assert!(message(&waiting).contains("Send a message"));

    let blocked = Dirs::new();
    blocked.status_line("mine");
    assert!(message(&blocked.read()).contains("Open Settings to add Token Huddle"));
}

#[test]
fn old_usage_is_marked_stale_after_disconnecting_by_hand() {
    let dirs = Dirs::connected();
    dirs.snapshot(&usage());
    dirs.settings("{}");
    let reading = dirs.read();
    assert_eq!(reading["state"], "stale");
    assert_eq!(reading["windows"].as_array().unwrap().len(), 2);
}

#[test]
fn a_partial_or_damaged_snapshot_is_handled() {
    let dirs = Dirs::connected();
    for damaged in [json!(null), json!([]), json!({ "rate_limits": 5 })] {
        dirs.snapshot(&damaged);
        assert_eq!(dirs.read()["state"], "missing", "{damaged}");
    }
    fs::write(dirs.snapshot_file(), "{ cut").unwrap();
    assert_eq!(dirs.read()["state"], "missing");

    dirs.snapshot(
        &json!({ "rate_limits": { "seven_day": { "used_percentage": 130 }, "five_hour": {} } }),
    );
    let reading = dirs.read();
    assert_eq!(reading["updatedAt"], Value::Null);
    let windows = reading["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0]["id"], "seven_day");
    assert_eq!(windows[0]["usedPercent"], 100.0);
    assert_eq!(windows[0]["resetsAt"], Value::Null);
}

// ---------------------------------------------------- Connect and Disconnect

const BACKUP: &str = "settings.json.token-huddle-backup";

#[test]
fn connect_adds_the_status_line_and_disconnect_removes_only_that() {
    let dirs = Dirs::with_settings(json!({ "model": "example" }));
    dirs.connect().unwrap();
    assert_eq!(dirs.status().state, "connected");
    assert_eq!(dirs.saved()["model"], "example");
    let line = json!({ "type": "command", "command": dirs.command("claude") });
    assert_eq!(dirs.saved()["statusLine"], line);
    assert_eq!(dirs.files(), ["settings.json", BACKUP]);

    dirs.snapshot(&usage());
    dirs.disconnect().unwrap();
    assert_eq!(dirs.saved(), json!({ "model": "example" }));
    assert!(!dirs.snapshot_file().exists());
    assert_eq!(dirs.status().state, "disconnected");
}

#[test]
fn a_backup_is_the_original_file_and_is_made_only_when_there_is_one() {
    let dirs = Dirs::new();
    dirs.connect().unwrap();
    assert_eq!(dirs.files(), ["settings.json"]);

    let dirs = Dirs::new();
    let original = b"\xef\xbb\xbf{\r\n\t\"a\": \"not UTF-8: \xff\"\r\n}";
    fs::write(dirs.settings_file(), original).unwrap();
    dirs.connect().unwrap();
    let backup = fs::read(dirs.home.path().join(BACKUP)).unwrap();
    assert_eq!(backup, original);
}

#[test]
fn disconnect_without_a_settings_file_creates_none() {
    let dirs = Dirs::new();
    dirs.snapshot(&usage());
    dirs.disconnect().unwrap();
    assert!(dirs.files().is_empty());
    assert!(!dirs.snapshot_file().exists());
}

#[test]
fn a_status_line_of_the_user_stays_as_it_is_and_only_the_snapshot_goes() {
    let bridge = Dirs::new();
    for command in [
        "~/.claude/my-statusline.sh".to_owned(),
        bridge.linked("claude"),
        format!("{} | bash my-line.sh", bridge.command("claude")),
    ] {
        let text = json!({ "z": 1, "statusLine": { "command": command }, "a": 1.0 }).to_string();
        bridge.settings(&text);
        bridge.snapshot(&usage());
        assert!(bridge.connect().is_err(), "{command}");
        bridge.disconnect().unwrap();
        assert_eq!(bridge.saved_text(), text);
        assert_eq!(bridge.files(), ["settings.json"]);
        assert!(!bridge.snapshot_file().exists());
    }
}

#[test]
fn a_message_that_ends_with_a_full_stop_does_not_get_a_second_one() {
    const LOCAL: &str = "No local token records yet. Run a Claude Code turn";
    let dirs = Dirs::new();
    assert_eq!(
        message(&dirs.read()),
        format!("Not connected yet. Open Settings to connect. {LOCAL}")
    );
    assert_eq!(
        message(&dirs.read_on("macos", NOW)),
        format!(
            "Connecting Claude Code works on Windows only for now. Hide this card in Settings if you do not need it. {LOCAL}"
        )
    );
    dirs.settings("{ not json");
    assert_eq!(
        message(&dirs.read()),
        format!(
            "Claude Code settings.json could not be read. Check it is valid JSON, then try again. {LOCAL}"
        )
    );
}

#[test]
fn a_settings_file_that_cannot_be_parsed_is_left_untouched() {
    let dirs = Dirs::new();
    // The last two are JSON to JavaScript, which would change the values.
    for text in [
        "{ \"model\": \"example\", // comment\n}",
        "[]",
        "{ \"a\": \"\\ud800\" }",
        "{ \"a\": 1e999 }",
    ] {
        dirs.settings(text);
        dirs.snapshot(&usage());
        assert!(dirs.connect().unwrap_err().contains("could not be read"));
        assert!(dirs.disconnect().unwrap_err().contains("could not be read"));
        assert_eq!(dirs.saved_text(), text);
        assert_eq!(dirs.files(), ["settings.json"]);
        assert!(dirs.snapshot_file().exists());
    }
}

/// JavaScript writes the first as 12345678901234567000.
#[test]
fn a_number_that_javascript_cannot_hold_keeps_its_value() {
    let dirs = Dirs::new();
    for number in [
        "12345678901234567890",
        "-9007199254740993",
        "3.14159265358979323846",
        "1e-400",
    ] {
        dirs.settings(&format!("{{ \"n\": {number} }}"));
        dirs.connect().unwrap();
        dirs.disconnect().unwrap();
        assert_eq!(dirs.saved_text(), format!("{{\n  \"n\": {number}\n}}\n"));
    }
}

/// JavaScript moves these keys to the front.
#[test]
fn keys_that_are_numbers_keep_their_place() {
    let dirs = Dirs::new();
    dirs.settings(r#"{ "b": 1, "10": 2, "9": 3 }"#);
    dirs.connect().unwrap();
    dirs.disconnect().unwrap();
    assert_eq!(
        dirs.saved_text(),
        "{\n  \"b\": 1,\n  \"10\": 2,\n  \"9\": 3\n}\n"
    );
}

/// Another program has the file open and does not let it be replaced.
#[cfg(windows)]
#[test]
fn a_failed_write_leaves_the_original_and_no_temporary_file() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;

    for connected in [false, true] {
        let dirs = Dirs::with_settings(json!({ "model": "example" }));
        if connected {
            dirs.connect().unwrap();
        }
        dirs.snapshot(&usage());
        let before = dirs.saved_text();
        let open = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(dirs.settings_file())
            .unwrap();
        let result = if connected {
            dirs.disconnect()
        } else {
            dirs.connect()
        };
        assert!(result.is_err());
        drop(open);
        assert_eq!(dirs.saved_text(), before);
        assert_eq!(dirs.files(), ["settings.json", BACKUP]);
        assert!(dirs.snapshot_file().exists());
    }
}

#[test]
fn connect_reports_a_config_folder_that_is_not_there() {
    let dirs = Dirs::new();
    fs::remove_dir(dirs.home.path()).unwrap();
    assert!(dirs.connect().is_err());
    assert!(!dirs.home.path().exists());
}

/// Only possible by hand. The default folder belongs to another card.
#[test]
fn a_folder_that_is_not_a_text_never_means_the_default_folder() {
    let data = tempfile::tempdir().unwrap();
    for home in [json!(5), json!(true), json!(["x"])] {
        let options = Options::from_iter([("home".to_owned(), home)]);
        let account = Account {
            options: &options,
            key: "claude-abc123",
            data_dir: data.path(),
            platform: "windows",
        };
        assert!(!Claude.detect(&options));
        assert_eq!(connection().status(&account).state, "error");
    }
}

#[test]
fn link_writes_the_script_into_token_huddles_data_only_and_returns_the_prefix() {
    let dirs = Dirs::new();
    dirs.status_line("bash ~/.claude/my-line.sh");
    let before = dirs.saved_text();
    let link = dirs.with_account("claude", "windows", |account| connection().link(&account));
    let link = link.unwrap();
    assert_eq!(
        link.prefix,
        format!("{} -PassThrough | ", dirs.command("claude"))
    );
    assert_eq!(PathBuf::from(link.file), dirs.settings_file());
    assert_eq!(dirs.saved_text(), before);
    assert_eq!(dirs.files(), ["settings.json"]);
    assert!(
        dirs.data
            .path()
            .join("token-huddle-statusline.ps1")
            .exists()
    );
}

/// The command as Claude Code runs it, with PowerShell itself.
#[cfg(windows)]
mod script {
    use std::{
        io::Write,
        path::Path,
        process::{Command, Output, Stdio},
    };

    use super::*;

    fn run(dirs: &Dirs, output: &Path, pass_through: bool, input: &[u8]) -> Output {
        let mut command = Command::new("powershell");
        command
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(dirs.data.path().join("token-huddle-statusline.ps1"))
            .arg(output)
            .args(pass_through.then_some("-PassThrough"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut child = command.spawn().unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        output
    }

    fn recorded() -> Vec<u8> {
        let path = "../../test/fixtures/claude-statusline-input.json";
        fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
    }

    fn snapshot(dirs: &Dirs) -> Value {
        // Windows PowerShell writes no byte order mark here.
        serde_json::from_slice(&fs::read(dirs.snapshot_file()).unwrap()).unwrap()
    }

    #[test]
    fn it_saves_only_the_usage_numbers() {
        let dirs = Dirs::with_settings(json!({}));
        dirs.connect().unwrap();
        let line = |input: &[u8]| {
            let output = run(&dirs, &dirs.snapshot_file(), false, input);
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        assert_eq!(line(&recorded()), "5h 24% | 7d 41%");
        let saved = snapshot(&dirs);
        let keys: Vec<&String> = saved.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["captured_at", "rate_limits"]);
        assert_eq!(saved["rate_limits"], usage()["rate_limits"]);

        // Before the first response, or garbage: the last reading stays.
        assert_eq!(line(b"{\"session_id\":\"x\"}"), "");
        assert_eq!(line(b"not json"), "");
        assert_eq!(snapshot(&dirs), saved);

        let reading = dirs.read();
        assert_eq!(reading["state"], "ok");
        assert_eq!(reading["windows"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn in_pass_through_mode_it_hands_the_input_on_byte_for_byte() {
        let dirs = Dirs::new();
        dirs.with_account("claude", "windows", |account| connection().link(&account))
            .unwrap();
        let five_hour = || snapshot(&dirs)["rate_limits"]["five_hour"]["used_percentage"].clone();
        let unicode = "{\"cwd\":\"C:/Users/Ünïcode/项目\",\"rate_limits\":{\"five_hour\":{\"used_percentage\":5,\"resets_at\":1}}}";
        for (input, saved) in [
            (&recorded()[..], json!(23.5)),
            (unicode.as_bytes(), json!(5)),
            (b"not json", json!(5)),
        ] {
            let output = run(&dirs, &dirs.snapshot_file(), true, input);
            assert_eq!(output.stdout, input);
            assert_eq!(five_hour(), saved);
        }

        let missing = dirs.data.path().join("missing-folder/claude-claude.json");
        let output = run(&dirs, &missing, true, &recorded());
        assert_eq!(output.stdout, recorded(), "also when saving fails");
        assert!(!missing.exists());
    }
}

// ------------------------------------------------- the user's own status line

#[test]
fn a_prefixed_command_of_this_card_reads_as_linked() {
    let dirs = Dirs::new();
    dirs.status_line(&dirs.linked("claude"));
    assert_eq!(
        dirs.status(),
        ConnectionStatus {
            state: "linked",
            detail: "Linked. Send a message in Claude Code in a terminal to get the first reading."
                .into(),
        }
    );

    dirs.snapshot(&usage());
    assert_eq!(
        dirs.status().detail,
        "Usage arrives through your own status line."
    );
}

#[test]
fn a_user_command_built_from_the_script_without_the_switch_is_a_conflict() {
    let dirs = Dirs::new();
    let bridge = dirs.command("claude");
    for command in [
        format!("{bridge} | bash ~/.claude/my-line.sh"),
        format!("bash ~/.claude/my-line.sh; {bridge}"),
    ] {
        dirs.status_line(&command);
        assert_eq!(dirs.status().state, "conflict", "{command}");
    }
}

#[test]
fn an_older_install_of_token_huddle_is_still_recognised_as_ours() {
    let dirs = Dirs::new();
    let old = claude::bridge_command("C:/Old Place/Token Huddle/bridge".as_ref(), "claude");
    dirs.status_line(&old);
    let status = dirs.status();
    assert_eq!(status.state, "disconnected");
    assert!(status.detail.contains("older install"));
}

#[test]
fn another_cards_prefix_is_a_conflict_for_this_card() {
    let dirs = Dirs::new();
    dirs.status_line(&dirs.linked("claude-abc123"));
    let status = dirs.status();
    assert_eq!(status.state, "conflict");
    assert!(status.detail.contains("different Token Huddle card"));
    assert_eq!(dirs.status_of("claude-abc123").state, "linked");
}

#[test]
fn readings_for_an_own_status_line_linked_or_not() {
    let dirs = Dirs::new();
    dirs.status_line("bash ~/.claude/my-line.sh");
    let reading = dirs.read();
    assert_eq!(reading["state"], "missing");
    assert!(message(&reading).contains("own status line. Open Settings"));

    dirs.snapshot(&usage());
    let old = dirs.read();
    assert_eq!(old["state"], "stale", "not passed off as current");

    dirs.status_line(&dirs.linked("claude"));
    let linked = dirs.read();
    assert_eq!(linked["state"], "ok");
    assert_eq!(linked["windows"].as_array().unwrap().len(), 2);

    fs::remove_file(dirs.snapshot_file()).unwrap();
    let waiting = dirs.read();
    assert_eq!(waiting["state"], "missing");
    assert!(message(&waiting).starts_with("Linked. Send a message in Claude Code in a terminal"));
}

/// Ported from test/claude-sessions.test.js.
#[test]
fn limits_and_session_totals_keep_their_own_age_and_survive_each_other() {
    let dirs = Dirs::new();
    let project = dirs.home.path().join("projects/project");
    fs::create_dir_all(&project).unwrap();
    let session = project.join("session.jsonl");
    // 2026-11-17T12:00:00Z
    let now = 1_794_916_800_000_i64;
    let record = json!({
        "type": "assistant",
        "timestamp": "2026-11-17T12:00:00.000Z",
        "message": { "id": "m", "usage": { "input_tokens": 65 } },
    });
    fs::write(&session, record.to_string()).unwrap();
    dirs.snapshot(&json!({
        "captured_at": now / 1000 - 60,
        "rate_limits": { "five_hour": { "used_percentage": 25, "resets_at": now / 1000 + 3600 } },
    }));

    let reading = dirs.read_at(now);
    assert_eq!(reading["stats"][0]["value"], "65");
    assert_eq!(reading["via"], "Claude Code session files");
    assert_eq!(reading["updatedAt"], now);
    assert_eq!(
        reading["quotaUpdatedAt"].as_f64(),
        Some((now - 60_000) as f64)
    );
    assert_eq!(reading["quotaState"], "stale");
    assert_eq!(reading["windows"][0]["usedPercent"], 25.0);

    fs::write(&session, "{bad").unwrap();
    let no_totals = dirs.read_at(now);
    assert_eq!(no_totals["windows"][0]["usedPercent"], 25.0);
    assert!(message(&no_totals).contains("Could not read Claude usage"));

    fs::write(&session, record.to_string()).unwrap();
    dirs.settings("{bad");
    assert_eq!(dirs.read_at(now)["stats"][0]["value"], "65");
}

#[test]
fn detects_the_config_folder() {
    let dirs = Dirs::new();
    let detect = |home: PathBuf| {
        let mut options = Options::new();
        options.insert("home".into(), json!(home));
        Claude.detect(&options)
    };
    assert!(detect(dirs.home.path().into()));
    assert!(!detect(dirs.home.path().join("missing")));
}

#[test]
fn these_modules_never_touch_the_login_file_or_the_network() {
    for source in [
        include_str!("../src/providers/claude.rs"),
        include_str!("../src/providers/claude_sessions.rs"),
        include_str!("../src/providers/claude_settings.rs"),
    ] {
        for word in ["credentials", "accessToken", "std::net", "http:", "https:"] {
            assert!(!source.contains(word), "{word}");
        }
    }
}
