//! Claude Code: token totals from its local session records, and subscription
//! limits from the optional status line. Ported from src/main/providers/claude.js;
//! Connect, Disconnect and link come with #24.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};

use super::{
    Account, Cache, Connection, ConnectionStatus, Context, Options, Provider, State,
    claude_sessions::{SessionCache, read_sessions},
    util::{DAY, HOUR, Window, clamp_percent, roll_over},
};

const SCRIPT_NAME: &str = "token-huddle-statusline.ps1";
/// Ends the prefix in front of a user's own status line: their command then
/// gets Claude Code's input unchanged.
const PASS_THROUGH: &str = "-PassThrough";
const COMMAND_START: &str = "powershell -NoProfile -ExecutionPolicy Bypass -File \"";

pub struct Claude;

impl Provider for Claude {
    fn id(&self) -> &str {
        "claude"
    }

    fn name(&self) -> &str {
        "Claude Code"
    }

    fn accent(&self) -> &str {
        "#caf0f8"
    }

    fn about(&self) -> &str {
        "Token totals from local sessions; subscription limits through an optional status line."
    }

    fn detect(&self, options: &Options) -> bool {
        claude_home(options).exists()
    }

    fn read(&self, context: &Context, cache: &mut Cache) -> Result<Value, String> {
        Ok(read(context, cache.state()))
    }

    fn connection(&self) -> Option<&dyn Connection> {
        Some(self)
    }
}

fn claude_home(options: &Options) -> PathBuf {
    if let Some(home) = options.get("home").and_then(Value::as_str)
        && !home.is_empty()
    {
        return home.into();
    }
    env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| env::home_dir().unwrap_or_default().join(".claude"))
}

// ------------------------------------------------------------- connection

/// The file in which the status line script leaves this card's usage.
pub fn output_path(data_dir: &Path, key: &str) -> PathBuf {
    data_dir.join(format!("claude-{key}.json"))
}

/// Forward slashes: Claude Code may run this through Git Bash, which eats backslashes.
fn forward(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The status line command that Connect puts into Claude Code's settings.
pub fn bridge_command(data_dir: &Path, key: &str) -> String {
    let script = forward(&data_dir.join(SCRIPT_NAME));
    let output = forward(&output_path(data_dir, key));
    format!("{COMMAND_START}{script}\" \"{output}\"")
}

/// Whose status line a command is.
#[derive(PartialEq)]
enum Owner {
    /// Exactly a Token Huddle command, for any card and any install folder.
    Ours,
    /// The user's own command with a Token Huddle prefix.
    Linked,
    /// Anything else, including a user's own command that calls the script some other way.
    Other,
}

fn classify(command: &str) -> Owner {
    let quoted: Vec<&str> = command
        .strip_prefix(COMMAND_START)
        .map(|rest| rest.split('"').collect())
        .unwrap_or_default();
    if let [script, " ", output, ""] = quoted[..]
        && script.ends_with(&format!("/{SCRIPT_NAME}"))
        && output.ends_with(".json")
    {
        Owner::Ours
    } else if command.contains(SCRIPT_NAME) && command.contains(PASS_THROUGH) {
        Owner::Linked
    } else {
        Owner::Other
    }
}

/// A text file as JSON, with or without a byte order mark.
fn read_json(path: &Path) -> io::Result<Value> {
    let bytes = fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(serde_json::from_str(
        text.strip_prefix('\u{feff}').unwrap_or(&text),
    )?)
}

/// Claude Code's settings. A missing file is an empty object.
fn load_settings(home: &Path) -> io::Result<Map<String, Value>> {
    match read_json(&home.join("settings.json")) {
        Ok(Value::Object(settings)) => Ok(settings),
        Ok(_) => Err(io::Error::other("settings.json is not an object")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(error),
    }
}

/// JavaScript's idea of an empty value.
fn is_unset(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(on) => !on,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(text) => text.is_empty(),
        Value::Array(_) | Value::Object(_) => false,
    }
}

impl Connection for Claude {
    fn status(&self, account: &Account) -> ConnectionStatus {
        let status = |state, detail: &str| ConnectionStatus {
            state,
            detail: detail.into(),
        };
        if account.platform != "windows" {
            return status(
                "unsupported",
                "Connecting Claude Code works on Windows only for now. Hide this card in Settings if you do not need it.",
            );
        }
        let Ok(settings) = load_settings(&claude_home(account.options)) else {
            return status(
                "error",
                "Claude Code settings.json could not be read. Check it is valid JSON, then try again.",
            );
        };
        let Some(line) = settings.get("statusLine").filter(|line| !is_unset(line)) else {
            return status("disconnected", "");
        };
        let command = line["command"].as_str().unwrap_or_default();
        let output = output_path(account.data_dir, account.key);
        match classify(command) {
            Owner::Ours if command == bridge_command(account.data_dir, account.key) => {
                status("connected", "")
            }
            Owner::Ours => status(
                "disconnected",
                "Connected to a different Token Huddle card or an older install.",
            ),
            Owner::Linked if !command.contains(&format!("\"{}\"", forward(&output))) => status(
                "conflict",
                "Your status line is linked to a different Token Huddle card. Copy this card's prefix to link this one instead.",
            ),
            Owner::Linked if output.exists() => {
                status("linked", "Usage arrives through your own status line.")
            }
            Owner::Linked => status(
                "linked",
                "Linked. Send a message in Claude Code in a terminal to get the first reading.",
            ),
            Owner::Other => status(
                "conflict",
                "You already have your own status line. Token Huddle will not replace it: put Token Huddle's prefix in front of its command, and both will run.",
            ),
        }
    }
}

// ------------------------------------------------------------------ usage

struct Limits {
    state: State,
    source: Option<&'static str>,
    updated_at: Option<f64>,
    windows: Vec<Window>,
    message: String,
}

/// The windows in a saved snapshot and the time it was taken.
fn parse_snapshot(snapshot: &Value) -> (Vec<Window>, Option<f64>) {
    let window = |id: &str, label: &str, short: &str, window_ms: i64| {
        let value = &snapshot["rate_limits"][id];
        Some(Window {
            id: id.into(),
            label: label.into(),
            short: short.into(),
            window_ms: Some(window_ms as f64),
            used_percent: clamp_percent(value["used_percentage"].as_f64()?),
            resets_at: value["resets_at"].as_f64().map(|seconds| seconds * 1000.0),
            rolled_over: false,
        })
    };
    let windows = [
        window("five_hour", "Session", "5h", 5 * HOUR),
        window("seven_day", "Weekly", "7d", 7 * DAY),
    ];
    let taken_at = snapshot["captured_at"].as_f64();
    (
        windows.into_iter().flatten().collect(),
        taken_at.map(|seconds| seconds * 1000.0),
    )
}

fn read_limits(context: &Context) -> Limits {
    let account = &context.account;
    // No file means no snapshot yet; a damaged one is replaced by the next message.
    let snapshot = read_json(&output_path(account.data_dir, account.key)).unwrap_or_default();
    let (windows, taken_at) = parse_snapshot(&snapshot);
    let status = Claude.status(account);

    if !windows.is_empty() {
        let live = matches!(status.state, "connected" | "linked");
        return Limits {
            state: if live { State::Ok } else { State::Stale },
            source: Some("local"),
            updated_at: taken_at,
            windows: roll_over(windows, context.now),
            message: if live {
                String::new()
            } else {
                "No longer connected. Reconnect in Settings".into()
            },
        };
    }
    let message = match status.state {
        "connected" => "Connected. Send a message in Claude Code to get the first reading",
        "linked" => "Linked. Send a message in Claude Code in a terminal to get the first reading",
        "disconnected" => "Not connected yet. Open Settings to connect",
        "conflict" => "You have your own status line. Open Settings to add Token Huddle to it",
        _ => &status.detail,
    };
    Limits {
        state: State::Missing,
        source: None,
        updated_at: None,
        windows,
        message: message.into(),
    }
}

fn join(messages: [&str; 2]) -> String {
    let said: Vec<&str> = messages.into_iter().filter(|m| !m.is_empty()).collect();
    said.join(". ")
}

fn read(context: &Context, cache: &mut SessionCache) -> Value {
    let home = claude_home(context.account.options);
    let local = read_sessions(&home, cache, context.now);
    let limits = read_limits(context);
    let has_limits = !limits.windows.is_empty();

    let Some(stats) = local.stats else {
        let failed = !has_limits && local.state == State::Error;
        return json!({
            "state": if failed { State::Error } else { limits.state },
            "source": limits.source,
            "via": "Claude Code status line",
            "updatedAt": limits.updated_at,
            "windows": limits.windows,
            "message": join([&limits.message, local.message]),
        });
    };
    let about_limits = if has_limits {
        &limits.message
    } else {
        "Subscription limits are optional in Settings"
    };
    json!({
        "state": local.state,
        "source": "local",
        "via": "Claude Code session files",
        "updatedAt": local.updated_at,
        "stats": stats,
        "windows": limits.windows,
        "quotaUpdatedAt": limits.updated_at.filter(|at| *at != 0.0),
        "quotaState": limits.state,
        "message": join([local.message, about_limits]),
    })
}
