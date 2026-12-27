//! Ported from test/opencode.test.js.

use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

use huddle_core::providers::{Account, Cache, Context, Options, Provider, opencode::OpenCode};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use tempfile::TempDir;
use time::{OffsetDateTime, Time, UtcOffset};

/// 2026-11-17T12:00:00Z
const NOW: i64 = 1_794_916_800_000;
const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

const GONE: &str = "No OpenCode data was found in this account's folder. Remove this card in Settings, or add the folder again";

struct Database {
    dir: TempDir,
    db: Connection,
}

impl Database {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Connection::open(dir.path().join("opencode.db")).unwrap();
        db.execute_batch(
            "create table message (id text primary key, session_id text, time_created integer,
                                   time_updated integer, data text);
             create table session_message (id text primary key, session_id text, type text, seq integer,
                                           time_created integer, time_updated integer, data text);",
        )
        .unwrap();
        Self { dir, db }
    }

    /// With 300 more messages without tokens in both tables.
    fn large(build: impl FnOnce(&Self)) -> Self {
        let db = Self::new();
        db.db.execute_batch("begin").unwrap();
        build(&db);
        for row in 0..300 {
            let data = json!({ "role": "assistant", "tokens": tokens(0, 0) });
            db.v1(&format!("padding-{row}"), NOW - 29 * DAY, &data);
            db.v2(&format!("padding-{row}"), NOW - 29 * DAY, &data);
        }
        db.db.execute_batch("commit").unwrap();
        db
    }

    fn v1(&self, id: &str, at: i64, data: &Value) {
        let row = params![id, "s", at, at, data.to_string()];
        let sql = "insert into message values (?, ?, ?, ?, ?)";
        self.db.execute(sql, row).unwrap();
    }

    fn v2(&self, id: &str, at: i64, data: &Value) {
        self.typed(id, "assistant", at, data);
    }

    fn typed(&self, id: &str, kind: &str, at: i64, data: &Value) {
        let row = params![id, "s", kind, at, at, data.to_string()];
        let sql = "insert into session_message values (?, ?, ?, 0, ?, ?, ?)";
        self.db.execute(sql, row).unwrap();
    }

    fn exec(&self, sql: &str) {
        self.db.execute_batch(sql).unwrap();
    }

    fn read(&self) -> Value {
        read(self.dir.path(), NOW)
    }
}

fn tokens(input: i64, output: i64) -> Value {
    json!({ "input": input, "output": output, "reasoning": 0, "cache": { "read": 9999, "write": 0 } })
}

fn home(path: &Path) -> Options {
    let mut options = Options::new();
    options.insert("home".into(), json!(path));
    options
}

fn read_with(provider: &OpenCode, path: &Path, now: i64) -> Value {
    let context = Context {
        account: Account {
            options: &home(path),
            key: "opencode",
            data_dir: path,
            platform: "windows",
        },
        local_only: false,
        force: false,
        now,
    };
    provider.read(&context, &mut Cache::default()).unwrap()
}

fn read(path: &Path, now: i64) -> Value {
    read_with(&OpenCode::LOCAL, path, now)
}

fn message(reading: &Value) -> &str {
    reading["message"].as_str().unwrap()
}

#[test]
fn sums_tokens_for_today_7_days_and_30_days() {
    let db = Database::new();
    let used = |input, output, reasoning| json!({ "input": input, "output": output, "reasoning": reasoning });
    db.v2(
        "m1",
        NOW - HOUR,
        &json!({ "tokens": used(1000, 400, 100), "cost": 0, "model": { "id": "model-new" } }),
    );
    db.typed(
        "m2",
        "user",
        NOW - HOUR,
        &json!({ "tokens": tokens(50_000, 0) }),
    ); // not an assistant message
    db.v2(
        "m3",
        NOW - 3 * DAY,
        &json!({ "tokens": tokens(1500, 500), "cost": 0.25, "model": { "id": "model-mid" } }),
    );
    db.v1("m4", NOW - 20 * DAY, &json!({ "role": "assistant", "tokens": tokens(9000, 1000), "cost": 0.5, "modelID": "model-old" }));
    db.v1(
        "m5",
        NOW - 40 * DAY,
        &json!({ "role": "assistant", "tokens": tokens(70_000, 0) }),
    ); // older than 30 days
    db.v1(
        "m6",
        NOW - 2 * DAY,
        &json!({ "role": "user", "tokens": tokens(70_000, 0) }),
    ); // not an assistant message
    db.v1(
        "m1",
        NOW - HOUR,
        &json!({ "role": "assistant", "tokens": used(1000, 400, 100) }),
    ); // same id in both tables

    let reading = db.read();

    assert_eq!(reading["state"], "ok");
    assert_eq!(reading["source"], "local");
    assert_eq!(reading["via"], "OpenCode database");
    assert_eq!(reading["updatedAt"], NOW - HOUR);
    assert_eq!(
        reading["stats"],
        json!([
            { "label": "Today", "value": "1.5k" },
            { "label": "7 days", "value": "3.5k" },
            { "label": "30 days", "value": "13.5k" },
            { "label": "30d cost", "value": "$0.75" },
        ])
    );
    assert_eq!(reading["spark"], json!([0, 0, 0, 2000, 0, 0, 1500]));
    assert!(message(&reading).starts_with("model-new"));
}

#[test]
fn an_empty_database_reads_as_no_activity() {
    let reading = Database::new().read();
    assert_eq!(reading["state"], "ok");
    assert_eq!(reading["stats"][0]["value"], "0");
    assert!(message(&reading).contains("No activity"));
}

#[test]
fn a_missing_or_unreadable_database_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let absent = dir.path().join("absent");
    assert!(!OpenCode::LOCAL.detect(&home(&absent)));
    assert_eq!(read(&absent, NOW)["state"], "missing");

    let file = dir.path().join("opencode.db");
    fs::write(&file, "this is not a database").unwrap();
    assert!(OpenCode::LOCAL.detect(&home(dir.path())));
    // As Electron: neither table can be read, so there is no activity.
    assert_eq!(read(dir.path(), NOW)["state"], "ok");

    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    let reading = read(dir.path(), NOW);
    assert_eq!(reading["state"], "error");
    assert_eq!(
        message(&reading),
        "Could not read the OpenCode database. Press Refresh, or restart OpenCode if it keeps failing"
    );
}

#[test]
fn an_added_account_without_a_database_is_told_to_remove_it_not_to_install_opencode() {
    let dir = tempfile::tempdir().unwrap();
    for path in [dir.path().to_owned(), dir.path().join("absent")] {
        assert!(!OpenCode::LOCAL.detect(&home(&path)));
        let reading = read(&path, NOW);
        assert_eq!(reading["state"], "missing");
        assert_eq!(reading["windows"], json!([]));
        assert_eq!(message(&reading), GONE);
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn v2_replaces_v1_duplicates_in_their_place_and_the_database_is_not_changed() {
    let db = Database::large(|db| {
        db.v1(
            "first",
            NOW,
            &json!({ "role": "assistant", "tokens": tokens(1, 0), "modelID": "old" }),
        );
        db.v1(
            "second",
            NOW,
            &json!({ "role": "assistant", "tokens": tokens(2, 0), "modelID": "second" }),
        );
        db.v2(
            "first",
            NOW,
            &json!({ "tokens": tokens(10, 0), "modelID": "replacement" }),
        );
        db.v2(
            "new",
            NOW,
            &json!({ "tokens": tokens(3, 0), "modelID": "new" }),
        );
    });
    let file = db.dir.path().join("opencode.db");
    let before = fs::read(&file).unwrap();
    let reading = db.read();
    assert_eq!(reading["stats"][2]["value"], "15");
    assert!(message(&reading).starts_with("replacement"));
    assert!(fs::read(&file).unwrap() == before);
    assert_eq!(fs::read_dir(db.dir.path()).unwrap().count(), 1);
}

#[test]
fn v2_rows_that_do_not_count_never_hide_v1_usage() {
    let db = Database::large(|db| {
        db.v1(
            "user-copy",
            NOW,
            &json!({ "role": "assistant", "tokens": tokens(10, 0) }),
        );
        db.v1(
            "expired-copy",
            NOW,
            &json!({ "role": "assistant", "tokens": tokens(20, 0) }),
        );
        db.typed(
            "user-copy",
            "user",
            NOW,
            &json!({ "tokens": tokens(100, 0) }),
        );
        db.v2(
            "expired-copy",
            NOW - 31 * DAY,
            &json!({ "tokens": tokens(100, 0) }),
        );
    });
    assert_eq!(db.read()["stats"][2]["value"], "30");
}

#[test]
fn a_missing_or_broken_table_leaves_the_other_one() {
    let bad_v1 = format!("insert into message values ('bad', 's', {NOW}, 0, '{{bad')");
    let bad_v2 = format!(
        "insert into session_message values ('bad', 's', 'assistant', 0, {NOW}, 0, '{{bad')"
    );
    for (sql, expected) in [
        ("drop table session_message", "10"),
        ("drop table message", "20"),
        (&*bad_v1, "20"),
        (&*bad_v2, "10"),
    ] {
        let db = Database::large(|db| {
            db.v1(
                "old",
                NOW,
                &json!({ "role": "assistant", "tokens": tokens(10, 0), "modelID": "old" }),
            );
            db.v2(
                "new",
                NOW,
                &json!({ "tokens": tokens(20, 0), "modelID": "new" }),
            );
        });
        db.exec(sql);
        let reading = db.read();
        assert_eq!(reading["state"], "ok", "{sql}");
        assert_eq!(reading["stats"][2]["value"], expected, "{sql}");
    }
}

#[test]
fn rolling_boundaries_missing_token_fields_and_the_latest_model_stay_exact() {
    let offset = |at: i64| {
        let at = OffsetDateTime::from_unix_timestamp(at / 1000).unwrap();
        at.to_offset(UtcOffset::local_offset_at(at).unwrap())
    };
    let midnight = offset(NOW).replace_time(Time::MIDNIGHT).unix_timestamp() * 1000;
    let db = Database::large(|db| {
        db.v1(
            "month",
            NOW - 30 * DAY,
            &json!({ "role": "assistant", "tokens": tokens(1, 0), "cost": 0.01 }),
        );
        db.v1(
            "outside",
            NOW - 30 * DAY - 1,
            &json!({ "role": "assistant", "tokens": tokens(100, 0) }),
        );
        db.v1(
            "week",
            NOW - 7 * DAY,
            &json!({ "role": "assistant", "tokens": tokens(2, 0), "cost": 0.02 }),
        );
        db.v1(
            "yesterday",
            midnight - 1,
            &json!({ "role": "assistant", "tokens": tokens(4, 0) }),
        );
        db.v2(
            "today",
            midnight,
            &json!({ "tokens": { "output": 8 }, "cost": 0.03 }),
        );
        db.v2("missing", NOW, &json!({ "model": { "id": "latest" } }));
    });
    let reading = db.read();
    assert_eq!(
        reading["stats"],
        json!([
            { "label": "Today", "value": "8" },
            { "label": "7 days", "value": "14" },
            { "label": "30 days", "value": "15" },
            { "label": "30d cost", "value": "$0.06" },
        ])
    );
    assert_eq!(reading["spark"][5], 4);
    assert_eq!(reading["spark"][6], 8);
    assert!(message(&reading).starts_with("latest"));
}

#[test]
fn large_histories_count_a_message_in_both_tables_once() {
    let db = Database::large(|db| {
        for row in 0..300 {
            let id = format!("same-{row}");
            db.v1(
                &id,
                NOW,
                &json!({ "role": "assistant", "tokens": tokens(3, 1) }),
            );
            db.v2(&id, NOW, &json!({ "tokens": tokens(7, 1) }));
        }
    });
    assert_eq!(db.read()["stats"][2]["value"], "2.4k");
}

#[test]
fn null_replacement_data_and_token_counts_in_text_read_as_in_electron() {
    let db = Database::large(|db| {
        db.v1(
            "replaced",
            NOW,
            &json!({ "role": "assistant", "tokens": tokens(999, 0) }),
        );
        db.v2("replaced", NOW, &Value::Null);
    });
    db.exec("update session_message set data = null");
    assert_eq!(db.read()["stats"][2]["value"], "0");

    let text = json!({ "tokens": { "input": "10", "output": 5, "reasoning": 0 } });
    let db = Database::large(|db| db.v2("string", NOW, &text));
    assert_eq!(db.read()["stats"][2]["value"], "1.1k");
}

/// New York in 2026: clocks go forward on 8 March and back on 1 November.
fn new_york(at: i64) -> i64 {
    let summer = (1_772_953_200_000..1_793_512_800_000).contains(&at);
    if summer { -4 * HOUR } else { -5 * HOUR }
}

/// Local midnights and bars as Node gives them with TZ=America/New_York.
#[test]
fn spark_bars_keep_to_local_days_when_the_clocks_change() {
    let spring = [
        1_772_427_600_000,
        1_772_514_000_000,
        1_772_600_400_000,
        1_772_686_800_000,
        1_772_773_200_000,
        1_772_859_600_000,
        1_772_946_000_000,
        1_773_028_800_000,
    ];
    let autumn = [
        1_793_073_600_000,
        1_793_160_000_000,
        1_793_246_400_000,
        1_793_332_800_000,
        1_793_419_200_000,
        1_793_505_600_000,
        1_793_595_600_000,
        1_793_682_000_000,
    ];
    let provider = OpenCode {
        utc_offset: new_york,
    };
    for (now, midnights) in [(1_773_030_600_000, spring), (1_793_597_400_000, autumn)] {
        let db = Database::new();
        for (day, at) in midnights.into_iter().enumerate() {
            db.v2(
                &format!("day-{day}"),
                at,
                &json!({ "tokens": tokens(day as i64 + 1, 0) }),
            );
        }
        let reading = read_with(&provider, db.dir.path(), now);
        assert_eq!(reading["spark"], json!([1, 2, 3, 4, 5, 6, 15]), "{now}");
    }
}

#[test]
fn a_table_without_rowid_reads_the_same() {
    let db = Database::large(|_| {});
    db.exec(
        "alter table message rename to old_message;
         create table message (id text primary key, session_id text, time_created integer,
                               time_updated integer, data text) without rowid;
         insert into message select * from old_message;
         drop table old_message;",
    );
    db.v1(
        "unique",
        NOW,
        &json!({ "role": "assistant", "tokens": tokens(42, 0) }),
    );
    assert_eq!(db.read()["stats"][2]["value"], "42");
}

#[test]
fn a_cost_below_half_a_cent_rounds_down_as_in_javascript() {
    let db = Database::large(|db| {
        for row in 0..100 {
            db.v2(
                &format!("cost-{row}"),
                NOW,
                &json!({ "tokens": tokens(1, 0), "cost": 0.00005 }),
            );
        }
    });
    assert_eq!(
        db.read()["stats"][3],
        json!({ "label": "30d cost", "value": "$0.00" })
    );
}

#[test]
fn numbers_javascript_cannot_hold_drop_their_table_only() {
    let db = Database::large(|db| {
        for (id, input) in [
            ("huge", 9_007_199_254_740_992),
            ("negative", -9_007_199_254_740_992),
            ("normal", 42),
        ] {
            db.v1(
                id,
                NOW,
                &json!({ "role": "assistant", "tokens": tokens(input, 0) }),
            );
        }
    });
    assert_eq!(db.read()["stats"][2]["value"], "0");
}

#[test]
fn messages_with_the_same_latest_time_keep_the_scan_order() {
    let db = Database::large(|db| {
        db.v1(
            "first",
            NOW - DAY,
            &json!({ "role": "assistant", "tokens": tokens(1, 0) }),
        );
        db.v1(
            "second",
            NOW - 2 * DAY,
            &json!({ "role": "assistant", "tokens": tokens(2, 0) }),
        );
        db.v2(
            "first",
            NOW,
            &json!({ "tokens": tokens(10, 0), "modelID": "first-replacement" }),
        );
        db.v2(
            "second",
            NOW,
            &json!({ "tokens": tokens(20, 0), "modelID": "second-replacement" }),
        );
    });
    db.exec("create index message_time on message(time_created)");
    assert!(message(&db.read()).starts_with("second-replacement"));
}

/// OpenCode keeps its database in WAL mode, and new messages stay in the
/// `-wal` file for a while.
#[test]
fn reads_messages_that_a_running_opencode_has_just_written() {
    let db = Database::new();
    db.exec("pragma journal_mode = wal; pragma wal_autocheckpoint = 0;");
    db.v2(
        "live",
        NOW,
        &json!({ "tokens": tokens(7, 0), "modelID": "live" }),
    );
    let reading = db.read();
    assert_eq!(reading["stats"][0]["value"], "7");
    db.v2("later", NOW, &json!({ "tokens": tokens(5, 0) })); // reading left no lock behind
    assert_eq!(db.read()["stats"][0]["value"], "12");
}

/// As Electron: a refresh never waits for another program.
#[test]
fn a_locked_database_reads_as_no_activity_at_once() {
    let db = Database::new();
    db.v2("a", NOW, &json!({ "tokens": tokens(7, 0) }));
    db.exec("begin exclusive");
    let start = Instant::now();
    let reading = db.read();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(reading["state"], "ok");
    assert_eq!(reading["stats"][2]["value"], "0");
    assert_eq!(message(&reading), "No activity in the last 30 days");
}
