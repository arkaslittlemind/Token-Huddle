//! Fixed sample data for demo mode and screenshots. Touches nothing on disk.
//! Ported from src/main/providers/demo.js; the readings are in the same raw
//! shape, not normalized, as Electron sends them.

use serde_json::{Value, json};

const MINUTE: f64 = 60.0 * 1000.0;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;

/// The sample readings at `now`, a time in ms since the Unix epoch.
pub fn read(now: i64) -> Vec<Value> {
    // JS adds in floating point; rounding gives the same whole milliseconds.
    let at = |offset: f64| (now as f64 + offset).round() as i64;
    let window = |id: &str, label: &str, short: &str, window_ms: f64, used: u32, resets: f64| {
        json!({
            "id": id,
            "label": label,
            "short": short,
            "windowMs": window_ms as i64,
            "usedPercent": used,
            "resetsAt": at(resets),
        })
    };
    let stats = |today: &str, week: &str, month: &str| {
        json!([
            { "label": "Today", "value": today },
            { "label": "7 days", "value": week },
            { "label": "30 days", "value": month },
        ])
    };
    vec![
        json!({
            "id": "claude",
            "name": "Claude Code",
            "accent": "#caf0f8",
            "state": "ok",
            "source": "local",
            "via": "Claude Code session files",
            "quotaState": "ok",
            "quotaUpdatedAt": at(-4.0 * MINUTE),
            "stats": stats("412k", "2.1M", "8.4M"),
            "message": "Recorded tokens, including cache reads and writes",
            "updatedAt": at(-2.0 * MINUTE),
            "windows": [
                window("five_hour", "Session", "5h", 5.0 * HOUR, 74, 2.2 * HOUR),
                window("seven_day", "Weekly", "7d", 7.0 * DAY, 38, 3.4 * DAY),
            ],
        }),
        json!({
            "id": "codex",
            "name": "Codex",
            "accent": "#00b4d8",
            "plan": "Plus",
            "state": "ok",
            "source": "live",
            "via": "Codex",
            "updatedAt": now,
            "windows": [
                window("primary", "Session", "5h", 5.0 * HOUR, 12, 4.1 * HOUR),
                window("secondary", "Weekly", "7d", 7.0 * DAY, 93, 1.2 * DAY),
            ],
        }),
        json!({
            "id": "opencode",
            "name": "OpenCode",
            "accent": "#3d9bd1",
            "state": "ok",
            "source": "local",
            "via": "OpenCode database",
            "updatedAt": at(-3.0 * HOUR),
            "windows": [],
            "stats": stats("41.2k", "1.3M", "4.8M"),
            "spark": [120, 340, 80, 0, 510, 260, 41],
            "message": "deepseek-flash-free · tokens used, no quota to read",
        }),
    ]
}
