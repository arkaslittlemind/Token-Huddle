//! Claude Code: token totals from its local session records, and subscription
//! limits from the optional status line. Ported from src/main/providers/claude.js.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use super::{
    Account, Cache, Connection, ConnectionStatus, Context, Link, Options, Plan, Provider, State,
    claude_sessions::{SessionCache, read_sessions},
    claude_settings::{self, Additions, Settings, StatusLine},
    util::{DAY, HOUR, Window, clamp_percent, roll_over},
};
use crate::js;

const SCRIPT_NAME: &str = "token-huddle-statusline.ps1";
/// Ends the prefix in front of a user's own status line: their command then
/// gets Claude Code's input unchanged.
const PASS_THROUGH: &str = "-PassThrough";
const COMMAND_START: &str = "powershell -NoProfile -ExecutionPolicy Bypass -File \"";

const UNREADABLE: &str =
    "Claude Code settings.json could not be read. Check it is valid JSON, then try again.";

/// Saves only the usage numbers and the time. Normally it prints a short line
/// for Claude Code to show. With -PassThrough it prints the input exactly as
/// received instead, also when saving fails. The same text as in 0.1.x.
const SCRIPT: &str = r#"param([string]$Out, [switch]$PassThrough)
$ErrorActionPreference = 'Stop'
$bytes = [byte[]]@()
try {
  $buffer = New-Object IO.MemoryStream
  [Console]::OpenStandardInput().CopyTo($buffer)
  $bytes = $buffer.ToArray()
} catch {}
$summary = ''
try {
  $data = [Text.Encoding]::UTF8.GetString($bytes).TrimStart([char]0xFEFF) | ConvertFrom-Json
  $limits = $data.rate_limits
  if ($limits) {
    $payload = @{ captured_at = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds(); rate_limits = $limits }
    $tmp = "$Out.$PID.tmp"
    [IO.File]::WriteAllText($tmp, ($payload | ConvertTo-Json -Depth 6 -Compress))
    Move-Item -Force $tmp $Out
    $parts = @()
    if ($limits.five_hour) { $parts += "5h $([math]::Round($limits.five_hour.used_percentage))%" }
    if ($limits.seven_day) { $parts += "7d $([math]::Round($limits.seven_day.used_percentage))%" }
    $summary = $parts -join ' | '
  }
} catch {}
if ($PassThrough) {
  try {
    $stdout = [Console]::OpenStandardOutput()
    $stdout.Write($bytes, 0, $bytes.Length)
    $stdout.Flush()
  } catch {}
} elseif ($summary) {
  Write-Output $summary
}
exit 0
"#;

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
    if let Some(home) = options.get("home").filter(|home| js::truthy(home)) {
        // Not a path at all: nothing is found there, and nothing is written.
        return home.as_str().unwrap_or("\0").into();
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

/// Claude Code's settings and what they say about this card, or why they cannot be used.
fn examine(account: &Account) -> Result<(Settings, ConnectionStatus), ConnectionStatus> {
    let status = |state, detail: &str| ConnectionStatus {
        state,
        detail: detail.into(),
    };
    if account.platform != "windows" {
        return Err(status(
            "unsupported",
            "Connecting Claude Code works on Windows only for now. Hide this card in Settings if you do not need it.",
        ));
    }
    let Ok(settings) = Settings::load(&claude_home(account.options)) else {
        return Err(status("error", UNREADABLE));
    };
    let Some(line) = settings.status_line().filter(|line| js::truthy(line)) else {
        return Ok((settings, status("disconnected", "")));
    };
    let command = line["command"].as_str().unwrap_or_default();
    let output = output_path(account.data_dir, account.key);
    let status = match classify(command) {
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
    };
    Ok((settings, status))
}

fn status_line(account: &Account) -> StatusLine {
    StatusLine {
        r#type: "command",
        command: bridge_command(account.data_dir, account.key),
    }
}

fn write_script(data_dir: &Path) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    fs::write(data_dir.join(SCRIPT_NAME), SCRIPT)
}

impl Connection for Claude {
    fn status(&self, account: &Account) -> ConnectionStatus {
        match examine(account) {
            Ok((_, status)) | Err(status) => status,
        }
    }

    fn plan(&self, account: &Account) -> Plan {
        let home = claude_home(account.options);
        let adds = Additions {
            status_line: status_line(account),
        };
        Plan {
            file: claude_settings::path(&home).display().to_string(),
            adds: serde_json::to_string_pretty(&adds).expect("plain text fields"),
            backup: claude_settings::backup_path(&home).display().to_string(),
        }
    }

    fn connect(&self, account: &Account) -> Result<(), String> {
        let (settings, status) = examine(account).map_err(|status| status.detail)?;
        match status.state {
            "linked" => {
                return Err(
                    "Claude Code already reaches this card through your own status line.".into(),
                );
            }
            "conflict" => return Err(status.detail),
            _ => {}
        }
        write_script(account.data_dir)
            .and_then(|()| settings.back_up())
            .and_then(|()| settings.save(Some(&status_line(account))))
            .map_err(|error| error.to_string())
    }

    fn disconnect(&self, account: &Account) -> Result<(), String> {
        let settings = Settings::load(&claude_home(account.options)).map_err(|_| UNREADABLE)?;
        let line = settings.status_line().unwrap_or(&Value::Null);
        if classify(line["command"].as_str().unwrap_or_default()) == Owner::Ours {
            settings.save(None).map_err(|error| error.to_string())?;
        }
        match fs::remove_file(output_path(account.data_dir, account.key)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        }
    }

    /// Changes nothing of Claude Code's.
    fn link(&self, account: &Account) -> Result<Link, String> {
        if account.platform != "windows" {
            return Err("Linking Claude Code works on Windows only for now.".into());
        }
        write_script(account.data_dir).map_err(|error| error.to_string())?;
        let command = bridge_command(account.data_dir, account.key);
        Ok(Link {
            prefix: format!("{command} {PASS_THROUGH} | "),
            file: self.plan(account).file,
        })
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

/// One text from the messages that are not empty. Some of them already end with a full stop.
fn join([first, second]: [&str; 2]) -> String {
    if first.is_empty() || second.is_empty() {
        return format!("{first}{second}");
    }
    format!("{}. {second}", first.strip_suffix('.').unwrap_or(first))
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
