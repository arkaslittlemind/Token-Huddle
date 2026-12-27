//! How JavaScript reads a value of the wrong type. What the settings page
//! sends is checked with these, so it means the same as in Electron.

use serde_json::Value;

use crate::providers::util::number;

/// `Boolean(value)`.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `String(value)`.
pub fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(n) => n.as_f64().map_or(Value::Null, number).to_string(),
        Value::Array(items) => {
            let text_of = |item: &Value| match item {
                Value::Null => String::new(),
                item => text(item),
            };
            items.iter().map(text_of).collect::<Vec<_>>().join(",")
        }
        Value::Object(_) => "[object Object]".into(),
        value => value.to_string(),
    }
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}
