//! The widget's look: theme, card style and size, as saved in settings.json.

use serde_json::Value;

const THEMES: [&str; 3] = ["dark", "light", "system"];
const STYLES: [&str; 2] = ["solid", "translucent"];
const SIZES: [u32; 3] = [100, 115, 130];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    /// `dark`, `light` or `system` (follows the Windows app mode).
    pub theme: &'static str,
    /// `solid` or `translucent`.
    pub style: &'static str,
    /// The widget's scale in percent: 100, 115 or 130.
    pub size: u32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: THEMES[0],
            style: STYLES[0],
            size: SIZES[0],
        }
    }
}

impl Appearance {
    /// The theme the windows draw. `system_dark` is the Windows app mode.
    pub fn resolved_theme(&self, system_dark: bool) -> &'static str {
        match self.theme {
            "system" if system_dark => "dark",
            "system" => "light",
            theme => theme,
        }
    }
}

/// Anything that is not exactly an allowed value becomes the default.
pub fn sanitize(raw: &Value) -> Appearance {
    let defaults = Appearance::default();
    let text = |key: &str, allowed: &[&'static str], fallback| {
        raw.get(key)
            .and_then(Value::as_str)
            .and_then(|value| allowed.iter().copied().find(|a| *a == value))
            .unwrap_or(fallback)
    };
    let size = raw
        .get("size")
        .and_then(Value::as_f64)
        .and_then(|value| SIZES.iter().copied().find(|s| f64::from(*s) == value))
        .unwrap_or(defaults.size);
    Appearance {
        theme: text("theme", &THEMES, defaults.theme),
        style: text("style", &STYLES, defaults.style),
        size,
    }
}
