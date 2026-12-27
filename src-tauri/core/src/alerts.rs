//! Threshold alerts: which usage windows just crossed a level that the user
//! set. Ported from src/main/alerts.js.

use std::collections::BTreeMap;

use serde::{Serialize, Serializer};
use serde_json::{Value, json};

use crate::{
    instances::{self, Instance},
    js,
    providers::{
        Provider,
        util::{DAY, number, round},
    },
    settings::Settings,
};

pub const DEFAULT_THRESHOLDS: [u8; 2] = [80, 95];
/// Providers report a slightly different reset time between readings; a bigger change is a new period.
const RESET_TOLERANCE_MS: f64 = 60.0 * 1000.0;
const THRESHOLD_ERROR: &str = "Enter a whole number from 1 to 100";

fn level(n: f64) -> Option<u8> {
    (n.fract() == 0.0 && (1.0..=100.0).contains(&n)).then_some(n as u8)
}

/// One or two levels, ascending; `None` when the list or a level is not valid.
fn levels(raw: &Value, read: impl Fn(&Value) -> Option<u8>) -> Option<Vec<u8>> {
    let raw = raw.as_array().filter(|raw| matches!(raw.len(), 1 | 2))?;
    let mut levels = raw.iter().map(read).collect::<Option<Vec<u8>>>()?;
    levels.sort_unstable();
    levels.dedup();
    Some(levels)
}

/// The saved levels; anything but one or two whole numbers from 1 to 100 becomes the default.
pub fn sanitize_thresholds(raw: &Value) -> Vec<u8> {
    levels(raw, |value| level(value.as_f64()?)).unwrap_or(DEFAULT_THRESHOLDS.into())
}

/// Validates the settings form's values (text or numbers).
pub fn parse_thresholds(values: &Value) -> Result<Vec<u8>, &'static str> {
    let read = |value: &Value| {
        let text = js::text(value);
        let digits = js::trim(&text);
        let is_number = digits.len() <= 3 && digits.bytes().all(|b| b.is_ascii_digit());
        level(digits.parse().ok().filter(|_| is_number)?)
    };
    levels(values, read).ok_or(THRESHOLD_ERROR)
}

/// The alert that was sent last for one window.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    level: u8,
    #[serde(serialize_with = "time")]
    resets_at: Option<f64>,
}

fn time<S: Serializer>(at: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    at.map(number).serialize(serializer)
}

/// The record of sent alerts, by `<card key>/<window id>`, as it is saved.
pub type SentAlerts = BTreeMap<String, Sent>;

/// The saved record of sent alerts, minus anything malformed.
pub fn sanitize_sent(raw: &Value) -> SentAlerts {
    let entry = |(id, entry): (&String, &Value)| {
        let level = level(entry["level"].as_f64()?)?;
        let resets_at = match entry.get("resetsAt")? {
            Value::Null => None,
            at => Some(at.as_f64()?),
        };
        id.contains('/')
            .then(|| (id.clone(), Sent { level, resets_at }))
    };
    raw.as_object()
        .into_iter()
        .flatten()
        .filter_map(entry)
        .collect()
}

/// One notification to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Copy)]
pub struct Check<'a> {
    /// The readings of a snapshot; see `instances::normalize`.
    pub readings: &'a [Value],
    pub instances: &'a [Instance],
    /// Ascending.
    pub thresholds: &'a [u8],
    pub sent: &'a SentAlerts,
    pub now: i64,
}

/// Compares the latest readings with what was already sent. Returns the
/// notifications to show and the new record.
pub fn check(check: &Check) -> (Vec<Alert>, SentAlerts) {
    let now = check.now as f64;
    let alerts_on = |key: &str| {
        let mut cards = check.instances.iter();
        cards.find(|card| card.key == key).map(|card| card.alerts)
    };
    let mut sent = check.sent.clone();
    sent.retain(|id, entry| {
        let key = id.split('/').next().unwrap_or_default();
        alerts_on(key).is_some() && entry.resets_at.is_none_or(|at| at >= now - DAY as f64)
    });

    let mut alerts = Vec::new();
    for reading in check.readings {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let key = text(&reading["key"]);
        if alerts_on(&key) != Some(true) {
            continue;
        }
        for window in reading["windows"].as_array().into_iter().flatten() {
            let id = format!("{key}/{}", text(&window["id"]));
            let used = window["usedPercent"].as_f64().unwrap_or_default();
            let resets_at = window["resetsAt"].as_f64();
            if window["rolledOver"] == true {
                sent.remove(&id);
                continue;
            }
            if sent
                .get(&id)
                .is_some_and(|entry| new_period(entry, used, resets_at))
            {
                sent.remove(&id);
            }
            let Some(&level) = check
                .thresholds
                .iter()
                .rfind(|level| f64::from(**level) <= used)
            else {
                continue;
            };
            if sent.get(&id).is_some_and(|entry| entry.level >= level) {
                continue;
            }
            sent.insert(id, Sent { level, resets_at });
            alerts.push(Alert {
                title: format!(
                    "{} · {} at {}%",
                    text(&reading["name"]),
                    text(&window["label"]),
                    round(used)
                ),
                body: match resets_at {
                    None => format!("Over {level}% of this limit"),
                    Some(at) => format!("Resets in {}", duration(at - now)),
                },
            });
        }
    }
    (alerts, sent)
}

fn new_period(entry: &Sent, used: f64, resets_at: Option<f64>) -> bool {
    match (resets_at, entry.resets_at) {
        (None, _) => used < f64::from(entry.level),
        (Some(_), None) => true,
        (Some(now), Some(then)) => (now - then).abs() > RESET_TOLERANCE_MS,
    }
}

/// A time span as the widget shows it (45m, 2h 5m, 3d 4h); the same as
/// src/renderer/duration.js.
fn duration(ms: f64) -> String {
    let minutes = round(ms / 60_000.0).max(1);
    let hours = minutes / 60;
    if minutes < 60 {
        format!("{minutes}m")
    } else if hours < 24 {
        format!("{hours}h {}m", minutes % 60)
    } else {
        format!("{}d {}h", hours / 24, hours % 24)
    }
}

/// [`check`] with the user's settings, which get the new record. Returns the
/// notifications to show and whether the settings changed.
pub fn update(
    settings: &mut Settings,
    providers: &[&dyn Provider],
    readings: &[Value],
    now: i64,
) -> (Vec<Alert>, bool) {
    let saved = |key: &str| settings.other.get(key).unwrap_or(&Value::Null);
    let before = sanitize_sent(saved("alertsSent"));
    let (alerts, sent) = check(&Check {
        readings,
        instances: &instances::sanitize(&settings.instances(), providers),
        thresholds: &sanitize_thresholds(saved("thresholds")),
        sent: &before,
        now,
    });
    let changed = sent != before;
    if changed {
        settings.other.insert("alertsSent".into(), json!(sent));
    }
    (alerts, changed)
}
