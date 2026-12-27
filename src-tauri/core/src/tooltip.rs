//! The tray icon's tooltip: the usage of every tool that has a quota.

use serde_json::Value;

/// Windows shows at most this many UTF-16 units in a tray tooltip.
const MAX_UNITS: usize = 127;

/// `providers` are the readings of a snapshot.
pub fn tooltip(providers: &[Value]) -> String {
    let mut text = "Token Huddle".to_owned();
    for provider in providers {
        let Some(windows) = provider["windows"].as_array().filter(|w| !w.is_empty()) else {
            continue;
        };
        let used: Vec<String> = windows
            .iter()
            .map(|w| format!("{}%", w["usedPercent"].as_f64().unwrap_or_default().round()))
            .collect();
        let name = provider["name"].as_str().unwrap_or_default();
        text.push_str(&format!("\n{name} {}", used.join(" / ")));
    }
    let mut units = 0;
    text.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_UNITS
        })
        .collect()
}
