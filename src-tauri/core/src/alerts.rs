//! Threshold alerts. Ported from src/main/alerts.js: for now only the levels
//! themselves; the alerts come with #25.

use serde_json::Value;

use crate::js;

pub const DEFAULT_THRESHOLDS: [u8; 2] = [80, 95];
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
