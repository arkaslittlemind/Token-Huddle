//! The options menu, shared by the tray and the widget's menu button: which
//! items it has for the current state, and what a click changes in the
//! settings. Same items and labels as `buildMenu()` in src/main/main.js.

use crate::{settings::Settings, updates};

const HOTKEY_LABEL: &str = "Ctrl+Alt+H";

// The clicks that are not a change of a setting; the shell carries them out.
pub const TOGGLE_WIDGET: &str = "toggle-widget";
pub const REFRESH: &str = "refresh";
pub const UPDATE: &str = "update";
pub const OPEN_SETTINGS: &str = "settings";
pub const START_WITH_WINDOWS: &str = "start-with-windows";
pub const QUIT: &str = "quit";

const THEMES: [(&str, &str); 3] = [("system", "System"), ("light", "Light"), ("dark", "Dark")];
const STYLES: [(&str, &str); 2] = [("solid", "Solid"), ("translucent", "Translucent")];
const SIZES: [(u32, &str); 3] = [(100, "100%"), (115, "115%"), (130, "130%")];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Action {
        id: String,
        label: String,
        enabled: bool,
    },
    Check {
        id: String,
        label: String,
        enabled: bool,
        checked: bool,
    },
    Submenu {
        label: &'static str,
        items: Vec<Item>,
    },
    Separator,
}

#[derive(Debug, Clone, Copy)]
pub struct State<'a> {
    pub settings: &'a Settings,
    pub widget_visible: bool,
    /// False when another app already holds the hotkey; the menu says so.
    pub hotkey_ready: bool,
    /// Whether the login item is on; `None` when this build has none.
    pub open_at_login: Option<bool>,
    pub update: &'a updates::View,
}

/// What must follow a change of the settings, after they are saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Push,
    Refresh,
    /// Update checks were turned on or off.
    UpdateChecks,
}

fn action(id: &str, label: impl Into<String>, enabled: bool) -> Item {
    Item::Action {
        id: id.to_owned(),
        label: label.into(),
        enabled,
    }
}

fn check(id: impl Into<String>, label: &str, checked: bool) -> Item {
    Item::Check {
        id: id.into(),
        label: label.to_owned(),
        enabled: true,
        checked,
    }
}

/// A submenu for one appearance setting. Tauri has no radio items, so these
/// are check items, and building them from the one saved value keeps exactly
/// one of them checked.
fn choices<T: PartialEq + ToString>(
    label: &'static str,
    key: &str,
    current: &T,
    choices: &[(T, &str)],
) -> Item {
    Item::Submenu {
        label,
        items: choices
            .iter()
            .map(|(value, text)| {
                check(
                    format!("{key}:{}", value.to_string()),
                    text,
                    value == current,
                )
            })
            .collect(),
    }
}

pub fn build(state: State<'_>) -> Vec<Item> {
    let settings = state.settings;
    let appearance = &settings.appearance;
    let hotkey = if state.hotkey_ready {
        format!("Show or hide: {HOTKEY_LABEL}")
    } else {
        format!("Hotkey {HOTKEY_LABEL} is in use by another app")
    };
    let toggle = if state.widget_visible {
        "Hide widget"
    } else {
        "Show widget"
    };
    let mut items = vec![
        action("hotkey", hotkey, false),
        action(TOGGLE_WIDGET, toggle, true),
        action(REFRESH, "Refresh now", true),
    ];
    if let Some(label) = &state.update.label {
        items.push(action(UPDATE, label, state.update.clickable));
    }
    items.extend([
        action(OPEN_SETTINGS, "Settings…", true),
        Item::Separator,
        check("compact", "Compact view", settings.compact),
        choices("Theme", "theme", &appearance.theme, &THEMES),
        choices("Style", "style", &appearance.style, &STYLES),
        choices("Size", "size", &appearance.size, &SIZES),
        check(
            "local-only",
            "Local files only (do not ask Codex for live limits)",
            settings.local_only,
        ),
        Item::Check {
            id: START_WITH_WINDOWS.to_owned(),
            label: "Start with Windows".to_owned(),
            enabled: state.open_at_login.is_some(),
            checked: state.open_at_login == Some(true),
        },
        check(
            "check-updates",
            "Automatically check for updates",
            settings.check_updates,
        ),
        Item::Separator,
        action(QUIT, "Quit Token Huddle", true),
    ]);
    items
}

/// Applies a click on the item `id` to the settings. `None` when the item is
/// not a setting, and then nothing has changed.
pub fn change(settings: &mut Settings, id: &str) -> Option<Effect> {
    let appearance = &mut settings.appearance;
    match id.split_once(':') {
        Some(("theme", value)) => appearance.theme = chosen(&THEMES, value)?,
        Some(("style", value)) => appearance.style = chosen(&STYLES, value)?,
        Some(("size", value)) => appearance.size = chosen(&SIZES, value)?,
        _ => match id {
            "compact" => settings.compact = !settings.compact,
            "check-updates" => {
                settings.check_updates = !settings.check_updates;
                return Some(Effect::UpdateChecks);
            }
            "local-only" => {
                settings.local_only = !settings.local_only;
                return Some(Effect::Refresh);
            }
            _ => return None,
        },
    }
    Some(Effect::Push)
}

fn chosen<T: Copy + ToString>(choices: &[(T, &str)], wanted: &str) -> Option<T> {
    choices
        .iter()
        .map(|(value, _)| *value)
        .find(|value| value.to_string() == wanted)
}
