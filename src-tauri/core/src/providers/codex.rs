//! Codex: its rate limits. Ported from src/main/providers/codex.js.
//!
//! Token Huddle never reads or uses Codex's login. Two sources, tried in order:
//!
//! 1. Live: ask the installed `codex` program. Its app-server mode answers a
//!    "read rate limits" request, so Codex makes the call with its own login.
//! 2. Local: Codex records a rate-limit snapshot in its session logs after
//!    every turn. The newest one is read from `<home>/sessions`. No network,
//!    but only as fresh as the last Codex turn.

use std::{
    env,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{
    Cache, Context, Options, Provider, State,
    util::{Window, clamp_percent, describe_window, roll_over},
};

const CACHE_MS: i64 = 5 * 60 * 1000;
const FORCE_MIN_MS: i64 = 20 * 1000;
const ASK_TIMEOUT: Duration = Duration::from_secs(15);
/// How long Codex gets to stop by itself.
const STOP_GRACE: Duration = Duration::from_millis(1500);
const TAIL_BYTES: u64 = 512 * 1024;
const FILES_TO_CHECK: usize = 8;

pub struct Codex;

impl Provider for Codex {
    fn id(&self) -> &str {
        "codex"
    }

    fn name(&self) -> &str {
        "Codex"
    }

    fn accent(&self) -> &str {
        "#00b4d8"
    }

    fn about(&self) -> &str {
        "Read from the codex program on this computer, or from its session logs when it is not running."
    }

    fn detect(&self, options: &Options) -> bool {
        codex_home(options).exists()
    }

    fn read(&self, context: &Context, cache: &mut Cache) -> Result<Value, String> {
        Ok(read(context, cache.state()))
    }
}

/// A text option of the account; `None` when it is empty.
fn option<'a>(options: &'a Options, name: &str) -> Option<&'a str> {
    let text = options.get(name).and_then(Value::as_str);
    text.filter(|text| !text.is_empty())
}

fn codex_home(options: &Options) -> PathBuf {
    if let Some(home) = option(options, "home") {
        return home.into();
    }
    env::var_os("CODEX_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| env::home_dir().unwrap_or_default().join(".codex"))
}

fn plan_label(plan: &Value) -> String {
    let text = plan.as_str().unwrap_or_default().replace('_', " ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => text,
    }
}

/// Accepts the session-log shape (`used_percent`) and the app-server shape (`usedPercent`).
fn parse_rate_limits(limits: &Value) -> Vec<Window> {
    let window = |id: &str| {
        let number = |log: &str, live: &str| {
            let value = &limits[id];
            let logged = Some(&value[log]).filter(|value| !value.is_null());
            logged.unwrap_or(&value[live]).as_f64()
        };
        let set = |n: &f64| *n != 0.0;
        let used = number("used_percent", "usedPercent")?;
        let minutes = number("window_minutes", "windowDurationMins").filter(set);
        let window_ms = minutes.map(|minutes| minutes * 60.0 * 1000.0);
        let (label, short) = describe_window(window_ms);
        Some(Window {
            id: id.into(),
            label,
            short,
            window_ms,
            used_percent: clamp_percent(used),
            resets_at: number("resets_at", "resetsAt")
                .filter(set)
                .map(|seconds| seconds * 1000.0),
            rolled_over: false,
        })
    };
    ["primary", "secondary"]
        .into_iter()
        .filter_map(window)
        .collect()
}

#[derive(Clone)]
struct Snapshot {
    plan: String,
    updated_at: i64,
    windows: Vec<Window>,
}

impl Snapshot {
    /// As it reads at this later time.
    fn at(mut self, now: i64) -> Self {
        self.windows = roll_over(self.windows, now);
        self
    }
}

// --------------------------------------------------------- live, via codex

/// The command runs through a shell: on Windows an npm install of Codex is a
/// `.cmd` file, which only the shell finds under the name `codex`.
#[cfg(windows)]
fn shell(command: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut shell = hidden(env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into()));
    // Raw, because cmd does not read the quotes that `arg` would add.
    shell.raw_arg(format!("/d /s /c \"{command}\""));
    shell
}

#[cfg(not(windows))]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("/bin/sh");
    shell.args(["-c", command]);
    shell
}

/// A program that opens no console window.
#[cfg(windows)]
fn hidden(program: impl AsRef<std::ffi::OsStr>) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// The command runs through a shell, so the whole process tree has to go.
/// Killing only the shell would leave Codex behind without a parent.
#[cfg(windows)]
fn kill_tree(child: &mut Child) {
    let _ = hidden("taskkill")
        .args(["/pid", &child.id().to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(windows))]
fn kill_tree(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Lets Codex stop by itself, then stops it. Returns at once.
fn stop(mut child: Child) {
    drop(child.stdin.take()); // app-server exits when its input closes
    thread::spawn(move || {
        let deadline = Instant::now() + STOP_GRACE;
        while Instant::now() < deadline {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        kill_tree(&mut child);
    });
}

/// The next step of the conversation after a message from Codex.
enum Reply {
    Send(Vec<Value>),
    Done(Result<Value, String>),
}

fn reply(message: &Value) -> Reply {
    let failed = |fallback: &str| {
        let text = message["error"]["message"].as_str().unwrap_or(fallback);
        Reply::Done(Err(text.into()))
    };
    let result = Some(&message["result"]).filter(|result| !result.is_null());
    match (message["id"].as_i64(), result) {
        (Some(0), Some(_)) => Reply::Send(vec![
            json!({ "method": "initialized" }),
            // Background poll: skip the extra reset-credit lookup.
            json!({
                "method": "account/rateLimits/read",
                "id": 1,
                "params": { "excludeResetCreditDetails": true },
            }),
        ]),
        (Some(1), Some(result)) => Reply::Done(Ok(result.clone())),
        (Some(1), None) => failed("Codex refused the request"),
        (Some(0), None) => failed("Codex refused to start"),
        _ => Reply::Send(Vec::new()),
    }
}

/// Asks for the rate limits; `child` has its input and output piped.
fn talk(child: &mut Child, timeout: Duration) -> Result<Value, String> {
    let deadline = Instant::now() + timeout;
    let (Some(mut input), Some(output)) = (child.stdin.as_ref(), child.stdout.take()) else {
        return Err("Codex has no input or output".into());
    };
    let (sent, lines) = mpsc::channel();
    thread::spawn(move || {
        // Reads on after the answer, so Codex never waits for a full pipe.
        for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
            let _ = sent.send(line);
        }
    });
    // A failed write shows as an exit without an answer.
    let mut send = |message: &Value| {
        let _ = input.write_all(format!("{message}\n").as_bytes());
    };

    send(&json!({
        "method": "initialize",
        "id": 0,
        "params": {
            "clientInfo": { "name": "token-huddle", "title": "Token Huddle", "version": "0.1.0" },
        },
    }));
    loop {
        let line = match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => return Err("Codex did not answer in time".into()),
            Err(RecvTimeoutError::Disconnected) => {
                return Err("Codex exited before answering".into());
            }
        };
        let Ok(message) = serde_json::from_slice(&line) else {
            continue;
        };
        match reply(&message) {
            Reply::Send(messages) => messages.iter().for_each(&mut send),
            Reply::Done(answer) => return answer,
        }
    }
}

/// Starts `codex app-server`, asks for the rate limits, and shuts it down again.
pub fn ask_codex(options: &Options, timeout: Duration) -> Result<Value, String> {
    let mut command = shell(option(options, "command").unwrap_or("codex app-server"));
    if let Some(home) = option(options, "home") {
        command.env("CODEX_HOME", home);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    let answer = talk(&mut child, timeout);
    stop(child);
    answer
}

fn read_live(options: &Options, now: i64) -> Option<Snapshot> {
    let answer = ask_codex(options, ASK_TIMEOUT).ok()?;
    let limits = &answer["rateLimits"];
    let windows = parse_rate_limits(limits);
    (!windows.is_empty()).then(|| Snapshot {
        plan: plan_label(&limits["planType"]),
        updated_at: now,
        windows,
    })
}

// ------------------------------------------------------ local, from logs

fn modified(file: &Path) -> io::Result<SystemTime> {
    // Not `DirEntry::metadata`: on Windows that lags behind while Codex has the file open.
    fs::metadata(file)?.modified()
}

fn list_rollouts(dir: &Path, out: &mut Vec<(SystemTime, PathBuf)>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            list_rollouts(&entry.path(), out);
        } else if name.starts_with("rollout-")
            && name.ends_with(".jsonl")
            && let Ok(time) = modified(&entry.path())
        {
            out.push((time, entry.path()));
        }
    }
}

fn read_tail(file: &Path) -> io::Result<String> {
    let mut file = File::open(file)?;
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(TAIL_BYTES)))?;
    let mut bytes = Vec::new();
    file.take(TAIL_BYTES).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The snapshot in one line of a log, if it holds one. The first line of a
/// tail may be cut in the middle.
fn parse_line(line: &str, modified: SystemTime) -> Option<Snapshot> {
    if !line.contains("\"rate_limits\"") {
        return None;
    }
    let entry: Value = serde_json::from_str(line).ok()?;
    let in_payload = &entry["payload"]["rate_limits"];
    let limits = if in_payload.is_object() {
        in_payload
    } else {
        &entry["rate_limits"]
    };
    let windows = parse_rate_limits(limits);
    let written = entry["timestamp"]
        .as_str()
        .and_then(|text| OffsetDateTime::parse(text, &Rfc3339).ok())
        .map(|time| (time.unix_timestamp_nanos() / 1_000_000) as i64);
    (!windows.is_empty()).then(|| Snapshot {
        plan: plan_label(&limits["plan_type"]),
        updated_at: written.unwrap_or_else(|| {
            let since_epoch = modified.duration_since(UNIX_EPOCH);
            since_epoch.map_or(0, |time| time.as_millis() as i64)
        }),
        windows,
    })
}

/// The newest rate-limit snapshot in the session logs.
fn read_local(home: &Path) -> Option<Snapshot> {
    let mut files = Vec::new();
    list_rollouts(&home.join("sessions"), &mut files);
    files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    files.iter().take(FILES_TO_CHECK).find_map(|(time, file)| {
        let tail = read_tail(file).ok()?;
        tail.rsplit('\n').find_map(|line| parse_line(line, *time))
    })
}

// -------------------------------------------------------------- provider

/// What one account keeps between reads.
#[derive(Default)]
struct Asked {
    last_live: Option<Snapshot>,
    last_ask_at: Option<i64>,
    last_ask_failed: bool,
}

/// The live reading, if there is a fresh one or Codex gives one now.
fn live(context: &Context, asked: &mut Asked) -> Option<Snapshot> {
    let keep = if context.force {
        FORCE_MIN_MS
    } else {
        CACHE_MS
    };
    // A failed ask is not retried until the cache time has passed either.
    if asked.last_ask_at.is_some_and(|at| context.now - at < keep) {
        let answered = !asked.last_ask_failed;
        let kept = asked.last_live.clone().filter(|_| answered);
        return kept.map(|live| live.at(context.now));
    }
    asked.last_ask_at = Some(context.now);
    asked.last_ask_failed = true;
    let live = read_live(context.account.options, context.now)?;
    asked.last_ask_failed = false;
    asked.last_live = Some(live.clone());
    Some(live)
}

fn reading(snapshot: Snapshot, source: &str, via: &str) -> Value {
    json!({
        "plan": snapshot.plan,
        "state": State::Ok,
        "source": source,
        "via": via,
        "updatedAt": snapshot.updated_at,
        "windows": snapshot.windows,
    })
}

fn read(context: &Context, asked: &mut Asked) -> Value {
    let options = context.account.options;
    let from_codex = |snapshot| reading(snapshot, "live", "Codex");

    if !context.local_only
        && let Some(live) = live(context, asked)
    {
        return from_codex(live);
    }

    let home = codex_home(options);
    let local = read_local(&home);
    // A live reading newer than the last Codex turn (or with no turn to compare) is still the better one.
    let newer = |live: &&Snapshot| {
        let local = local.as_ref();
        local.is_none_or(|local| live.updated_at > local.updated_at)
    };
    if let Some(live) = asked.last_live.as_ref().filter(newer) {
        let mut stale = from_codex(live.clone().at(context.now));
        stale["state"] = json!(State::Stale);
        stale["message"] = json!(if context.local_only {
            "Local files only is on. Showing the last live reading. Turn it off in the options menu to ask Codex again"
        } else {
            "Codex did not answer just now. Showing the last live reading. Press Refresh to try again"
        });
        return stale;
    }
    if let Some(local) = local {
        return reading(local.at(context.now), "local", "Codex session logs");
    }

    let message = if home.exists() {
        "No usage recorded yet. Run a Codex turn"
    } else if option(options, "home").is_some() {
        "This account's folder was not found. Remove this card in Settings, or add the folder again"
    } else {
        "Codex not found. Install Codex, or hide this card in Settings"
    };
    json!({ "state": State::Missing, "message": message, "windows": [] })
}
