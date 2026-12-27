// Ported from test/appearance.test.js.
use huddle_core::appearance::{self, Appearance};
use serde_json::json;

const DEFAULTS: Appearance = Appearance {
    theme: "dark",
    style: "solid",
    size: 100,
};

#[test]
fn defaults_are_dark_solid_and_100_percent() {
    assert_eq!(Appearance::default(), DEFAULTS);
}

#[test]
fn sanitize_fills_defaults_for_missing_input() {
    assert_eq!(appearance::sanitize(&json!({})), DEFAULTS);
    assert_eq!(appearance::sanitize(&json!(null)), DEFAULTS);
    assert_eq!(appearance::sanitize(&json!("dark")), DEFAULTS);
}

#[test]
fn sanitize_keeps_every_allowed_value() {
    for theme in ["dark", "light", "system"] {
        assert_eq!(
            appearance::sanitize(&json!({ "theme": theme })).theme,
            theme
        );
    }
    for style in ["solid", "translucent"] {
        assert_eq!(
            appearance::sanitize(&json!({ "style": style })).style,
            style
        );
    }
    for size in [100, 115, 130] {
        assert_eq!(appearance::sanitize(&json!({ "size": size })).size, size);
    }
}

#[test]
fn sanitize_replaces_unknown_values_and_wrong_types_with_defaults() {
    for raw in [
        json!({ "theme": "blue", "style": "glass", "size": 120 }),
        json!({ "theme": "Dark", "style": "SOLID", "size": "115" }),
        json!({ "theme": 1, "style": true, "size": null }),
        json!({ "theme": ["light"], "style": {}, "size": 115.5 }),
    ] {
        assert_eq!(appearance::sanitize(&raw), DEFAULTS, "{raw}");
    }
}

#[test]
fn system_theme_follows_the_windows_app_mode() {
    let system = Appearance {
        theme: "system",
        ..DEFAULTS
    };
    assert_eq!(system.resolved_theme(true), "dark");
    assert_eq!(system.resolved_theme(false), "light");
    let light = Appearance {
        theme: "light",
        ..DEFAULTS
    };
    assert_eq!(light.resolved_theme(true), "light");
}
