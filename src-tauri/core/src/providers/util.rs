//! Helpers the providers share. Ported from src/main/providers/util.js.

use std::hash::{DefaultHasher, Hash, Hasher};

use serde::Serialize;
use serde_json::Value;
use time::{OffsetDateTime, UtcOffset};

pub const HOUR: i64 = 60 * 60 * 1000;
pub const DAY: i64 = 24 * HOUR;

/// The largest whole number JavaScript keeps exact.
pub const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// One usage window of a Reading. Times are ms since the Unix epoch.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub id: String,
    pub label: String,
    pub short: String,
    pub window_ms: Option<f64>,
    pub used_percent: f64,
    pub resets_at: Option<f64>,
    pub rolled_over: bool,
}

/// `Math.round`: halves go up, also below zero.
pub(crate) fn round(n: f64) -> i64 {
    (n + 0.5).floor() as i64
}

/// Names a usage window from its length, as (label, short): 5h -> Session, 7d -> Weekly.
pub fn describe_window(window_ms: Option<f64>) -> (String, String) {
    let (hour, day) = (HOUR as f64, DAY as f64);
    let Some(ms) = window_ms.filter(|ms| *ms != 0.0 && !ms.is_nan()) else {
        return ("Usage".into(), String::new());
    };
    let hours = || format!("{}h", round(ms / hour));
    if ms <= 6.0 * hour {
        ("Session".into(), hours())
    } else if (ms - 7.0 * day).abs() < day {
        ("Weekly".into(), "7d".into())
    } else if ms < 2.0 * day {
        ("Daily".into(), hours())
    } else {
        let days = round(ms / day);
        (format!("{days}-day"), format!("{days}d"))
    }
}

/// A snapshot taken before a window's reset time says nothing about the new
/// window. Once the reset has passed, the usage in that window is zero.
pub fn roll_over(mut windows: Vec<Window>, now: i64) -> Vec<Window> {
    for window in &mut windows {
        if window
            .resets_at
            .is_some_and(|at| at != 0.0 && at <= now as f64)
        {
            window.used_percent = 0.0;
            window.resets_at = None;
            window.rolled_over = true;
        }
    }
    windows
}

pub fn clamp_percent(n: f64) -> f64 {
    if n.is_nan() { 0.0 } else { n.clamp(0.0, 100.0) }
}

pub fn compact_number(n: f64) -> String {
    if n >= 1e9 {
        format!("{}B", to_fixed(n / 1e9, 1))
    } else if n >= 1e6 {
        format!("{}M", to_fixed(n / 1e6, 1))
    } else if n >= 1e3 {
        format!("{}k", to_fixed(n / 1e3, if n >= 1e5 { 0 } else { 1 }))
    } else {
        round(n).to_string()
    }
}

/// `Number.toFixed` for up to 2 digits. It rounds an exact half up, where Rust
/// rounds to even. Such a half is always a multiple of 1/2, 1/4 or 1/8 (for 0,
/// 1 or 2 digits), and the next float above it rounds up in both.
pub fn to_fixed(n: f64, digits: usize) -> String {
    let n = if (n * f64::from(2 << digits)).fract() == 0.0 {
        n.next_up()
    } else {
        n
    };
    format!("{n:.digits$}")
}

/// A JSON number as JavaScript writes it: whole numbers have no `.0`.
pub fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() <= MAX_SAFE_INTEGER {
        Value::from(n as i64)
    } else {
        Value::from(n)
    }
}

/// The local time zone's distance from UTC at this moment, both in ms.
pub fn utc_offset(at: i64) -> i64 {
    OffsetDateTime::from_unix_timestamp(at.div_euclid(1000))
        .ok()
        .and_then(|time| UtcOffset::local_offset_at(time).ok())
        .map_or(0, |offset| i64::from(offset.whole_seconds()) * 1000)
}

/// The start of the local day that `at` is in, for a time zone given as in
/// [`utc_offset`]. When the clocks change at midnight, this picks the same
/// moment as JavaScript's `setHours(0, 0, 0, 0)`.
pub fn start_of_day(at: i64, utc_offset: impl Fn(i64) -> i64) -> i64 {
    // The day's midnight if local time were UTC.
    let day = (at + utc_offset(at)).div_euclid(DAY) * DAY;
    let (before, after) = (utc_offset(day - DAY), utc_offset(day + DAY));
    if utc_offset(day - before) != before && utc_offset(day - after) == after {
        day - after
    } else {
        day - before
    }
}

/// A number in the place of an id, so that a large history fits in little
/// memory. Among 100,000 ids, the chance that two share one is below one in a billion.
pub(crate) fn fingerprint(id: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}
