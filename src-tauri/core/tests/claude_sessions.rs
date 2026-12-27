//! Ported from test/claude-sessions.test.js, through the Claude provider.

use std::{
    fs,
    path::{Path, PathBuf},
};

use huddle_core::providers::{Account, Cache, Context, Options, Provider, claude::Claude};
use serde_json::{Value, json};
use tempfile::TempDir;
use time::{OffsetDateTime, Time, UtcOffset, format_description::well_known::Rfc3339};

/// 2026-11-17T12:00:00Z
const NOW: i64 = 1_794_916_800_000;
const DAY: i64 = 86_400_000;

struct Home {
    dir: TempDir,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("projects/project")).unwrap();
        Self { dir }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn file(&self, name: &str) -> PathBuf {
        ["projects", "project", name]
            .iter()
            .fold(self.path().into(), |path: PathBuf, part| path.join(part))
    }

    fn write(&self, name: &str, rows: &[Value]) {
        write(&self.file(name), rows);
    }

    fn read(&self) -> Value {
        read(self.path(), &mut Cache::default())
    }
}

fn write(file: &Path, rows: &[Value]) {
    let text: String = rows.iter().map(|row| format!("{row}\n")).collect();
    fs::write(file, text).unwrap();
}

fn read(home: &Path, cache: &mut Cache) -> Value {
    let mut options = Options::new();
    options.insert("home".into(), json!(home));
    let context = Context {
        account: Account {
            options: &options,
            key: "claude",
            data_dir: home,
            platform: "windows",
        },
        local_only: true,
        force: false,
        now: NOW,
    };
    Claude.read(&context, cache).unwrap()
}

fn timestamp(ms: i64) -> String {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .unwrap()
        .format(&Rfc3339)
        .unwrap()
}

fn record_with(id: &str, time: i64, usage: Value) -> Value {
    json!({
        "type": "assistant",
        "timestamp": timestamp(time),
        "requestId": "request",
        "message": { "id": id, "usage": usage },
    })
}

/// 65 tokens.
fn record(id: &str, time: i64) -> Value {
    record_with(
        id,
        time,
        json!({
            "input_tokens": 10,
            "output_tokens": 5,
            "cache_creation_input_tokens": 20,
            "cache_read_input_tokens": 30,
        }),
    )
}

/// Today, 7 days, 30 days.
fn totals(reading: &Value) -> Vec<&str> {
    let stats = reading["stats"].as_array().expect("the reading has totals");
    stats.iter().map(|s| s["value"].as_str().unwrap()).collect()
}

#[test]
fn a_record_counts_every_token_field_once() {
    let home = Home::new();
    home.write("session.jsonl", &[record("m", NOW)]);
    let reading = home.read();
    assert_eq!(totals(&reading), ["65", "65", "65"]);
    assert_eq!(reading["state"], "ok");
    assert_eq!(reading["updatedAt"], NOW);

    home.write(
        "session.jsonl",
        &[record_with("m", NOW, json!({ "output_tokens": 5 }))],
    );
    assert_eq!(totals(&home.read())[0], "5");
}

#[test]
fn invalid_values_and_a_missing_identity_are_errors_not_zero() {
    let home = Home::new();
    let mut invalid = vec![
        record_with("m", NOW, json!({ "input_tokens": -1 })),
        record_with("m", NOW, json!({ "input_tokens": "2" })),
        record_with("m", NOW, json!({ "input_tokens": 1.5 })),
        record_with(
            "m",
            NOW,
            json!({ "input_tokens": 9_007_199_254_740_992_i64 }),
        ),
        record_with(
            "m",
            NOW,
            json!({ "input_tokens": null, "output_tokens": 5 }),
        ),
        record("", NOW),
        json!({ "type": "assistant", "timestamp": "soon", "message": { "id": "m", "usage": {} } }),
    ];
    for key in [
        "input_tokens",
        "output_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ] {
        invalid.push(record_with("m", NOW, json!({ key: null })));
    }
    for row in invalid {
        home.write("session.jsonl", std::slice::from_ref(&row));
        let reading = home.read();
        assert_eq!(reading["state"], "error", "{row}");
        assert_eq!(reading.get("stats"), None, "{row}");
    }
}

#[test]
fn deduplicates_copies_and_subagent_blocks_then_handles_replacement_and_deletion() {
    let home = Home::new();
    fs::create_dir(home.file("subagents")).unwrap();
    home.write("session.jsonl", &[record("m", NOW), record("m", NOW)]);
    home.write(
        "subagents/agent.jsonl",
        &[record("m", NOW), record("n", NOW)],
    );
    let mut cache = Cache::default();
    assert_eq!(totals(&read(home.path(), &mut cache))[0], "130");

    home.write(
        "session.jsonl",
        &[record_with("new", NOW, json!({ "input_tokens": 7 }))],
    );
    fs::remove_file(home.file("subagents/agent.jsonl")).unwrap();
    assert_eq!(totals(&read(home.path(), &mut cache))[0], "7");
    assert_eq!(totals(&read(home.path(), &mut cache))[0], "7");
}

#[test]
fn malformed_usage_is_rejected_without_hiding_valid_records() {
    let home = Home::new();
    for usage in [
        json!(true),
        json!(false),
        json!(1),
        json!(0),
        json!("invalid"),
        json!(""),
        json!([]),
        json!([1]),
        json!(null),
    ] {
        home.write("session.jsonl", &[record_with("bad", NOW, usage.clone())]);
        let invalid = home.read();
        assert_eq!(invalid["state"], "error", "{usage}");
        assert_eq!(invalid.get("stats"), None);

        home.write(
            "session.jsonl",
            &[record_with("bad", NOW, usage.clone()), record("good", NOW)],
        );
        let mixed = home.read();
        assert_eq!(mixed["state"], "stale", "{usage}");
        assert_eq!(totals(&mixed)[0], "65");
    }

    home.write("session.jsonl", &[record_with("empty", NOW, json!({}))]);
    let empty = home.read();
    assert_eq!(empty["state"], "ok");
    assert_eq!(totals(&empty)[0], "0");
}

#[test]
fn records_that_carry_no_usage_are_ignored() {
    let home = Home::new();
    let mut rows = vec![
        json!({ "type": "user", "message": { "usage": 5 } }),
        json!({ "type": "assistant", "message": { "id": "m" } }),
        json!({ "type": "assistant", "message": "text" }),
        json!({ "type": 5 }),
        json!([1]),
        json!("text"),
        json!(null),
    ];
    rows.push(record("m", NOW));
    home.write("session.jsonl", &rows);

    let reading = home.read();

    assert_eq!(reading["state"], "ok");
    assert_eq!(totals(&reading)[0], "65");
}

/// Claude Code cuts long tool output, sometimes in the middle of an emoji.
/// `JSON.parse` accepts the half that is left.
#[test]
fn half_an_emoji_in_the_conversation_does_not_break_a_record() {
    let home = Home::new();
    let row = record("m", NOW)
        .to_string()
        .replace(r#""requestId""#, r#""content":["cut \ud83d"],"requestId""#);
    fs::write(home.file("session.jsonl"), row).unwrap();

    let reading = home.read();

    assert_eq!(reading["state"], "ok");
    assert_eq!(totals(&reading)[0], "65");
}

#[test]
fn date_windows_leave_out_future_records_and_older_activity() {
    let home = Home::new();
    home.write(
        "session.jsonl",
        &[record("old", NOW - 8 * DAY), record("future", NOW + 1000)],
    );
    assert_eq!(totals(&home.read()), ["0", "0", "65"]);
}

#[test]
fn a_cache_is_not_reused_for_another_folder() {
    let mut cache = Cache::default();
    let home = Home::new();
    home.write("session.jsonl", &[record("a", NOW), record("b", NOW)]);
    assert_eq!(totals(&read(home.path(), &mut cache))[0], "130");

    let other = Home::new();
    other.write("session.jsonl", &[record("m", NOW)]);
    assert_eq!(totals(&read(other.path(), &mut cache))[0], "65");
}

#[test]
fn partial_writes_keep_valid_records_and_malformed_files_are_never_zero_usage() {
    let home = Home::new();
    let text = format!("{}\n{{incomplete", record("m", NOW));
    fs::write(home.file("session.jsonl"), text).unwrap();
    let reading = home.read();
    assert_eq!(totals(&reading)[0], "65");
    assert_eq!(reading["state"], "stale");

    fs::write(home.file("session.jsonl"), "{broken").unwrap();
    assert_eq!(home.read()["state"], "error");
}

#[test]
fn the_latest_duplicate_wins() {
    let home = Home::new();
    let newer = record_with("m", NOW, json!({ "output_tokens": 12 }));
    home.write("session.jsonl", &[record("m", NOW - 1000), newer.clone()]);
    assert_eq!(totals(&home.read())[0], "12");
    home.write("session.jsonl", &[newer, record("m", NOW - 1000)]);
    assert_eq!(totals(&home.read())[0], "12");
}

#[test]
fn empty_files_missing_folders_and_invalid_roots_are_told_apart() {
    let home = Home::new();
    fs::write(home.file("empty.jsonl"), "").unwrap();
    let empty = home.read();
    assert_eq!(totals(&empty)[0], "0");
    assert_eq!(empty["updatedAt"], Value::Null);

    let missing = read(&home.path().join("missing"), &mut Cache::default());
    assert_eq!(missing["state"], "missing");
    assert!(
        message(&missing).ends_with("No local token records yet. Run a Claude Code turn"),
        "{missing}"
    );

    fs::remove_dir_all(home.path().join("projects")).unwrap();
    fs::write(home.path().join("projects"), "invalid directory").unwrap();
    let invalid = home.read();
    assert_eq!(invalid["state"], "error");
    assert!(message(&invalid).contains("Press Refresh"), "{invalid}");
}

fn message(reading: &Value) -> &str {
    reading["message"].as_str().unwrap()
}

#[test]
fn local_midnight_and_rolling_window_boundaries_are_inclusive() {
    let home = Home::new();
    let now = OffsetDateTime::from_unix_timestamp(NOW / 1000).unwrap();
    let local = now.to_offset(UtcOffset::local_offset_at(now).unwrap());
    let midnight = local.replace_time(Time::MIDNIGHT).unix_timestamp() * 1000;
    home.write(
        "session.jsonl",
        &[
            record("today", midnight),
            record("yesterday", midnight - 1),
            record("week", NOW - 7 * DAY),
            record("month", NOW - 30 * DAY),
            record("expired", NOW - 31 * DAY),
        ],
    );
    assert_eq!(totals(&home.read()), ["65", "195", "260"]);
}

#[cfg(windows)]
#[test]
fn linked_files_and_folders_are_ignored() {
    let home = Home::new();
    let outside = tempfile::tempdir().unwrap();
    write(&outside.path().join("outside.jsonl"), &[record("m", NOW)]);

    let link = home.file("linked");
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(outside.path())
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    // Windows permits file links only to some users.
    let _ = std::os::windows::fs::symlink_file(
        outside.path().join("outside.jsonl"),
        home.file("link.jsonl"),
    );
    assert_eq!(home.read().get("stats"), None);

    fs::rename(&link, home.path().join("moved")).unwrap();
    fs::remove_dir_all(home.path().join("projects")).unwrap();
    fs::rename(home.path().join("moved"), home.path().join("projects")).unwrap();
    assert_eq!(home.read()["state"], "error", "a linked projects folder");
}
