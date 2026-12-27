//! The threshold parts of test/alerts.test.js. The alerts themselves come with #25.

use huddle_core::alerts::{DEFAULT_THRESHOLDS, parse_thresholds, sanitize_thresholds};
use serde_json::{Value, json};

#[test]
fn sanitize_thresholds_keeps_one_or_two_whole_numbers_from_1_to_100_sorted() {
    assert_eq!(DEFAULT_THRESHOLDS, [80, 95]);
    assert_eq!(sanitize_thresholds(&json!([95, 80])), [80, 95]);
    assert_eq!(sanitize_thresholds(&json!([90, 90])), [90]);
    assert_eq!(sanitize_thresholds(&json!([100])), [100]);
    // JavaScript has one number type.
    assert_eq!(sanitize_thresholds(&json!([70.0])), [70]);
    for bad in [
        Value::Null,
        json!("x"),
        json!([]),
        json!([0, 50]),
        json!([50, 101]),
        json!([50.5]),
        json!(["80"]),
        json!([10, 20, 30]),
        json!({}),
    ] {
        assert_eq!(sanitize_thresholds(&bad), [80, 95], "{bad}");
    }
}

#[test]
fn parse_thresholds_accepts_form_text_and_explains_a_bad_value() {
    assert_eq!(parse_thresholds(&json!(["85", " 70 "])), Ok(vec![70, 85]));
    assert_eq!(parse_thresholds(&json!([60, 60])), Ok(vec![60]));
    for bad in [
        json!(["", "90"]),
        json!(["80", "101"]),
        json!(["0", "90"]),
        json!(["8.5", "90"]),
        json!(["abc", "90"]),
        json!([]),
        json!(["1", "2", "3"]),
        json!("nope"),
    ] {
        assert_eq!(
            parse_thresholds(&bad),
            Err("Enter a whole number from 1 to 100"),
            "{bad}"
        );
    }
}
