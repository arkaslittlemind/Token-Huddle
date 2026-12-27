//! What the widget draws, sent on `huddle:get` and every `huddle:update`.
//! Same fields as Electron's `snapshot()` in src/main/main.js.

use serde::Serialize;
use serde_json::Value;

use crate::settings::Settings;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// False until the first refresh has finished, so "loading" and "no cards shown" differ.
    pub ready: bool,
    pub providers: Vec<Value>,
    pub compact: bool,
    /// `dark` or `light`: `system` is already resolved.
    pub theme: &'static str,
    pub style: &'static str,
    pub size: u32,
    pub demo: bool,
    pub local_only: bool,
}

/// How this run was started: `--demo`, `TOKEN_HUDDLE_DEMO=1`, `TOKEN_HUDDLE_LOCAL_ONLY=1`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Launch {
    pub demo: bool,
    /// Local-only for this run, without changing the saved setting.
    pub force_local: bool,
}

impl Launch {
    pub fn from_env(args: &[String], var: impl Fn(&str) -> Option<String>) -> Self {
        let on = |name: &str| var(name).as_deref() == Some("1");
        Self {
            demo: args.iter().any(|a| a == "--demo") || on("TOKEN_HUDDLE_DEMO"),
            force_local: on("TOKEN_HUDDLE_LOCAL_ONLY"),
        }
    }
}

pub fn snapshot(
    settings: &Settings,
    providers: &[Value],
    ready: bool,
    launch: Launch,
    system_dark: bool,
) -> Snapshot {
    Snapshot {
        ready,
        providers: providers.to_vec(),
        compact: settings.compact,
        theme: settings.appearance.resolved_theme(system_dark),
        style: settings.appearance.style,
        size: settings.appearance.size,
        demo: launch.demo,
        local_only: settings.local_only || launch.force_local,
    }
}
