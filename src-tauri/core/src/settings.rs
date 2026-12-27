//! The settings file, `%APPDATA%\Token Huddle\settings.json`, in the format
//! that Electron 0.1.x writes. The fields that this build uses are read here;
//! every other field (including ones from a newer version) is kept as it was
//! and written back, so 0.1.x still reads the file after a downgrade.

use std::{fs, io, path::Path};

use serde_json::{Map, Value, json};

use crate::appearance::{self, Appearance};

/// The fields this build reads, read leniently: a wrong type gives the default.
const KNOWN: [&str; 9] = [
    "x",
    "y",
    "compact",
    "localOnly",
    "checkUpdates",
    "theme",
    "style",
    "size",
    "onboarded",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Where the user put the widget; `None` keeps it pinned to the corner.
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub compact: bool,
    pub local_only: bool,
    pub check_updates: bool,
    pub appearance: Appearance,
    /// False until the first-run welcome has been seen.
    pub onboarded: bool,
    /// Every other field of the file, unchanged.
    pub other: Map<String, Value>,
}

impl Default for Settings {
    /// A first run: no file yet.
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            compact: false,
            local_only: false,
            check_updates: true,
            appearance: Appearance::default(),
            onboarded: false,
            other: Map::new(),
        }
    }
}

impl Settings {
    /// The saved list of cards, as it is in the file; see `instances::sanitize`.
    pub fn instances(&self) -> Value {
        let list = self.other.get("instances");
        list.cloned().unwrap_or_else(|| json!([]))
    }

    pub fn set_instances(&mut self, list: Value) {
        self.other.insert("instances".to_owned(), list);
    }
}

/// Reads the file. Only a missing file is a first run; an unreadable one
/// belongs to an existing user, so its welcome is not shown again.
pub fn load(path: &Path) -> Settings {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Settings::default(),
        Err(_) => return existing_user(Map::new()),
    };
    match serde_json::from_str(&text) {
        Ok(Value::Object(saved)) => existing_user(saved),
        _ => existing_user(Map::new()),
    }
}

fn existing_user(mut saved: Map<String, Value>) -> Settings {
    let defaults = Settings::default();
    let flag = |saved: &Map<String, Value>, key: &str, fallback: bool| {
        saved.get(key).and_then(Value::as_bool).unwrap_or(fallback)
    };
    let position = |saved: &Map<String, Value>, key: &str| {
        saved
            .get(key)
            .and_then(Value::as_f64)
            .map(|n| n.round() as i32)
    };
    let settings = Settings {
        x: position(&saved, "x"),
        y: position(&saved, "y"),
        compact: flag(&saved, "compact", defaults.compact),
        local_only: flag(&saved, "localOnly", defaults.local_only),
        check_updates: flag(&saved, "checkUpdates", defaults.check_updates),
        appearance: appearance::sanitize(&Value::Object(saved.clone())),
        // A file without the field is a user from before the welcome existed.
        onboarded: flag(&saved, "onboarded", true),
        other: Map::new(),
    };
    for key in KNOWN {
        saved.remove(key);
    }
    Settings {
        other: saved,
        ..settings
    }
}

/// Writes the whole file, with 2-space indents as 0.1.x does.
pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    let mut out = settings.other.clone();
    let Appearance { theme, style, size } = &settings.appearance;
    for (key, value) in [
        ("x", json!(settings.x)),
        ("y", json!(settings.y)),
        ("compact", json!(settings.compact)),
        ("localOnly", json!(settings.local_only)),
        ("checkUpdates", json!(settings.check_updates)),
        ("theme", json!(theme)),
        ("style", json!(style)),
        ("size", json!(size)),
        ("onboarded", json!(settings.onboarded)),
    ] {
        out.insert(key.to_owned(), value);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, serde_json::to_string_pretty(&Value::Object(out))?)
}
