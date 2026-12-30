//! Ported from test/codex.test.js.

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime},
};

use huddle_core::providers::{
    Account, Cache, Context, Options, Provider,
    codex::{Codex, ask_codex},
};
use serde_json::{Value, json};
use tempfile::TempDir;

/// 2026-11-14T18:00:00.000Z
const NOW: i64 = 1_794_679_200_000;
const MINUTE: i64 = 60_000;
const PRIMARY_RESET: i64 = 1_794_696_202_000;
const SECONDARY_RESET: i64 = 1_794_780_664_000;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures")
        .join(name)
}

fn rollout() -> String {
    fs::read_to_string(fixture("codex-rollout.jsonl")).unwrap()
}

/// One account: a throwaway Codex home, and what is kept between its reads.
struct Home {
    dir: TempDir,
    cache: Cache,
}

impl Home {
    /// With these session files, oldest first.
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let day = dir.path().join("sessions/2026/11/14");
        fs::create_dir_all(&day).unwrap();
        for (age, (name, content)) in (1..).zip(files.iter().rev()) {
            let file = day.join(name);
            fs::write(&file, content).unwrap();
            let time = Duration::from_millis((NOW - age * MINUTE) as u64);
            let file = File::options().write(true).open(file).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH + time).unwrap();
        }
        Self {
            dir,
            cache: Cache::default(),
        }
    }

    /// With the recorded session log.
    fn recorded() -> Self {
        Self::new(&[("rollout-a.jsonl", &rollout())])
    }

    /// As `now`, with a stand-in for `codex app-server` that runs in this mode.
    fn ask(&mut self, mode: &str, now: i64) -> Value {
        self.ask_with(mode, |context| context.now = now)
    }

    fn ask_with(&mut self, mode: &str, change: impl FnOnce(&mut Context)) -> Value {
        let command = fake_codex(mode, &self.runs_file());
        read(self.dir.path(), Some(&command), &mut self.cache, change)
    }

    fn runs_file(&self) -> PathBuf {
        self.dir.path().join("runs.txt")
    }

    /// How often the stand-in was started.
    fn runs(&self) -> usize {
        fs::read_to_string(self.runs_file()).map_or(0, |pids| pids.lines().count())
    }

    fn read_local(&mut self, now: i64) -> Value {
        read(self.dir.path(), None, &mut self.cache, |context| {
            context.local_only = true;
            context.now = now;
        })
    }
}

fn fake_codex(mode: &str, runs_file: &Path) -> String {
    let program = fixture("fake-codex.js");
    format!(
        r#"node "{}" {mode} "{}""#,
        program.display(),
        runs_file.display()
    )
}

fn options(home: &Path, command: Option<&str>) -> Options {
    let mut options = Options::from_iter([("home".to_owned(), json!(home))]);
    if let Some(command) = command {
        options.insert("command".into(), json!(command));
    }
    options
}

fn read(
    home: &Path,
    command: Option<&str>,
    cache: &mut Cache,
    change: impl FnOnce(&mut Context),
) -> Value {
    let options = options(home, command);
    let mut context = Context {
        account: Account {
            options: &options,
            key: "codex",
            data_dir: Path::new("/data"),
            platform: std::env::consts::OS,
        },
        local_only: false,
        force: false,
        now: NOW,
    };
    change(&mut context);
    Codex.read(&context, cache).unwrap()
}

/// These fields of each window, as one JSON list per window.
fn windows(reading: &Value, names: &[&str]) -> Value {
    let row = |window: &Value| names.iter().map(|name| window[*name].clone()).collect();
    let windows = reading["windows"].as_array().unwrap();
    Value::Array(windows.iter().map(row).collect())
}

// ------------------------------------------------------ local, from logs

#[test]
fn reads_the_newest_rate_limit_snapshot_from_a_session_log() {
    let reading = Home::recorded().read_local(NOW);

    assert_eq!(reading["state"], "ok");
    assert_eq!(reading["source"], "local");
    assert_eq!(reading["plan"], "Plus");
    // 2026-11-14T17:58:51.224Z
    assert_eq!(reading["updatedAt"], 1_794_679_131_224_i64);
    assert_eq!(
        windows(&reading, &["label", "short", "usedPercent", "resetsAt"]),
        json!([
            ["Session", "5h", 8.0, PRIMARY_RESET as f64],
            ["Weekly", "7d", 42.0, SECONDARY_RESET as f64],
        ])
    );
}

#[test]
fn a_window_past_its_reset_time_reads_as_empty() {
    let reading = Home::recorded().read_local(PRIMARY_RESET + 1000);
    assert_eq!(
        windows(&reading, &["usedPercent", "rolledOver"]),
        json!([[0.0, true], [42.0, false]])
    );
}

#[test]
fn codex_is_found_by_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("gone");
    assert!(!Codex.detect(&options(&gone, None)));
    assert!(Codex.detect(&options(dir.path(), None)));
}

// --------------------------------------------------------- live, via codex

const LATER: i64 = NOW + 6 * MINUTE;

#[test]
fn asks_the_codex_program_for_live_limits() {
    let mut home = Home::recorded();
    let reading = home.ask("answer", NOW);

    assert_eq!(reading["state"], "ok");
    assert_eq!(reading["source"], "live");
    assert_eq!(reading["via"], "Codex");
    assert_eq!(reading["plan"], "Plus");
    assert_eq!(reading["updatedAt"], NOW);
    assert_eq!(
        windows(&reading, &["short", "usedPercent", "resetsAt"]),
        json!([
            ["5h", 21.0, 1_794_696_203_000_f64],
            ["7d", 44.0, SECONDARY_RESET as f64],
        ])
    );
}

#[test]
fn falls_back_to_the_session_logs_when_codex_cannot_answer() {
    for mode in ["fail", "error"] {
        let mut home = Home::recorded();
        let reading = home.ask(mode, NOW);
        assert_eq!(home.runs(), 1, "{mode}");
        assert_eq!(reading["source"], "local", "{mode}");
        assert_eq!(reading["via"], "Codex session logs");
        assert_eq!(windows(&reading, &["usedPercent"]), json!([[8.0], [42.0]]));
    }

    let home = Home::recorded();
    let missing = Some("token-huddle-no-such-program app-server");
    let reading = read(home.dir.path(), missing, &mut Cache::default(), |_| {});
    assert_eq!(reading["source"], "local");
}

#[test]
fn local_only_mode_never_starts_the_codex_program() {
    let mut home = Home::recorded();
    for force in [false, true] {
        let reading = home.ask_with("answer", |context| {
            context.local_only = true;
            context.force = force;
        });
        assert_eq!(reading["source"], "local");
    }
    assert_eq!(home.runs(), 0);

    home.ask("answer", NOW);
    assert_eq!(
        home.runs(),
        1,
        "the same program leaves a trace when it runs"
    );
}

#[test]
fn an_answer_is_kept_for_5_minutes_or_20_seconds_when_the_user_asks() {
    let mut home = Home::recorded();
    let mut runs_after = |seconds: i64, force: bool| {
        home.ask_with("answer", |context| {
            context.now = NOW + seconds * 1000;
            context.force = force;
        });
        home.runs()
    };
    assert_eq!(runs_after(0, true), 1);
    assert_eq!(runs_after(19, true), 1);
    assert_eq!(runs_after(20, true), 2);
    assert_eq!(runs_after(20 + 299, false), 2);
    assert_eq!(runs_after(20 + 300, false), 3);
}

#[test]
fn each_account_asks_its_own_codex() {
    let mut one = Home::recorded();
    let mut two = Home::recorded();
    one.ask("answer", NOW);
    assert_eq!(two.ask("fail", NOW)["source"], "local");
    assert_eq!((one.runs(), two.runs()), (1, 1));
}

#[test]
fn after_a_failed_ask_the_next_refresh_stays_stale_instead_of_calling_the_old_reading_live() {
    let mut home = Home::recorded();
    home.ask("answer", NOW);
    assert_eq!(home.ask("fail", LATER)["state"], "stale");
    assert_eq!(home.runs(), 2);

    // Inside the cache time the program is not asked again.
    assert_eq!(home.ask("answer", LATER + MINUTE)["state"], "stale");
    assert_eq!(home.runs(), 2);

    let recovered = home.ask("answer", LATER + 6 * MINUTE);
    assert_eq!(recovered["state"], "ok");
    assert_eq!(recovered["source"], "live");
}

fn is_running(pid: &str) -> bool {
    let probe = Command::new("node")
        .args(["-e", "process.kill(Number(process.argv[1]), 0)", pid])
        .stderr(Stdio::null())
        .status();
    probe.unwrap().success()
}

/// Waits until the only run of the stand-in is over.
fn assert_stops(home: &Home) {
    let pids = fs::read_to_string(home.runs_file()).unwrap();
    let pid = pids.trim();
    let start = Instant::now();
    while is_running(pid) {
        let waited = start.elapsed();
        assert!(waited < Duration::from_secs(10), "{pid} is still running");
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn codex_is_stopped_after_its_answer() {
    let mut home = Home::recorded();
    assert_eq!(home.ask("answer", NOW)["source"], "live");
    assert_stops(&home);
}

/// As npm installs Codex on Windows: `codex` is a `.cmd` file that starts the
/// real program, which outlives a kill of the shell alone.
#[cfg(windows)]
#[test]
fn a_codex_behind_an_npm_shim_that_never_answers_is_stopped_with_everything_it_started() {
    let home = Home::recorded();
    let program = fake_codex("hang", &home.runs_file());
    let shim = home.dir.path().join("codex.cmd");
    fs::write(&shim, format!("@ECHO off\r\n{program} %*\r\n")).unwrap();
    let command = format!("\"{}\" app-server", shim.with_extension("").display());

    let answer = ask_codex(
        &options(home.dir.path(), Some(&command)),
        Duration::from_secs(4),
    );

    assert_eq!(answer, Err("Codex did not answer in time".into()));
    assert_eq!(home.runs(), 1);
    assert_stops(&home);
}

#[test]
fn this_module_never_touches_the_login_file_or_the_network() {
    let source = include_str!("../src/providers/codex.rs");
    for word in ["auth", "credential", "std::net", "http:", "https:"] {
        assert!(!source.contains(word), "{word}");
    }
}
