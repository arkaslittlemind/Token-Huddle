//! Ported from test/util.test.js.

use huddle_core::providers::util::{
    DAY, HOUR, Window, clamp_percent, compact_number, describe_window, roll_over,
};

fn window(used_percent: f64, resets_at: Option<f64>) -> Window {
    Window {
        used_percent,
        resets_at,
        ..Window::default()
    }
}

#[test]
fn describe_window_names_windows_by_their_length() {
    let name = |ms: Option<i64>| {
        let (label, short) = describe_window(ms.map(|ms| ms as f64));
        format!("{label}|{short}")
    };
    assert_eq!(name(Some(5 * HOUR)), "Session|5h");
    assert_eq!(name(Some(7 * DAY)), "Weekly|7d");
    assert_eq!(name(Some(DAY)), "Daily|24h");
    assert_eq!(name(Some(30 * DAY)), "30-day|30d");
    assert_eq!(name(None), "Usage|");
}

#[test]
fn roll_over_zeroes_a_window_whose_reset_time_has_passed() {
    let now = 1_000_000;
    let windows = vec![
        window(80.0, Some(999_999.0)),
        window(80.0, Some(1_000_001.0)),
        window(80.0, None),
    ];

    let rolled = roll_over(windows.clone(), now);

    assert_eq!(
        rolled[0],
        Window {
            rolled_over: true,
            ..window(0.0, None)
        }
    );
    assert_eq!(rolled[1..], windows[1..]);
}

#[test]
fn clamp_percent_keeps_values_between_0_and_100() {
    assert_eq!(clamp_percent(-5.0), 0.0);
    assert_eq!(clamp_percent(140.0), 100.0);
    assert_eq!(clamp_percent(42.0), 42.0);
    assert_eq!(clamp_percent(f64::NAN), 0.0);
}

#[test]
fn compact_number_shortens_large_counts() {
    assert_eq!(compact_number(0.0), "0");
    assert_eq!(compact_number(1500.0), "1.5k");
    assert_eq!(compact_number(409_000.0), "409k");
    assert_eq!(compact_number(4_800_000.0), "4.8M");
}

/// Expected values printed by `compactNumber` in src/main/providers/util.js.
/// JavaScript rounds an exact half up; Rust's formatter rounds it to even.
#[test]
fn compact_number_rounds_halves_as_javascript_does() {
    for (count, expected) in [
        (1_050.0, "1.1k"),
        (1_150.0, "1.1k"),
        (1_250.0, "1.3k"),
        (2_250.0, "2.3k"),
        (100_500.0, "101k"),
        (102_500.0, "103k"),
        (999_950.0, "1000k"),
        (2_250_000.0, "2.3M"),
        (1_250_000_000.0, "1.3B"),
        (0.5, "1"),
        (2.5, "3"),
        (999.5, "1000"),
    ] {
        assert_eq!(compact_number(count), expected, "{count}");
    }
}
