// The tray tooltip of src/main/main.js `tooltip()`, which has no JS test of its own.
use huddle_core::{demo, tooltip::tooltip};
use serde_json::json;

#[test]
fn without_readings_it_is_the_name_of_the_app() {
    assert_eq!(tooltip(&[]), "Token Huddle");
}

#[test]
fn each_tool_with_a_quota_has_a_line_with_its_percentages() {
    // OpenCode has no quota windows in the sample data, so it has no line.
    assert_eq!(
        tooltip(&demo::read(0)),
        "Token Huddle\nClaude Code 74% / 38%\nCodex 12% / 93%"
    );
}

#[test]
fn percentages_are_rounded_as_javascript_does() {
    let reading = |used: f64| json!({ "name": "A", "windows": [{ "usedPercent": used }] });
    assert_eq!(tooltip(&[reading(12.5)]), "Token Huddle\nA 13%");
    assert_eq!(tooltip(&[reading(12.49)]), "Token Huddle\nA 12%");
}

#[test]
fn a_tool_without_windows_has_no_line() {
    assert_eq!(
        tooltip(&[
            json!({ "name": "A", "state": "missing" }),
            json!({ "name": "B", "windows": [] }),
        ]),
        "Token Huddle"
    );
}

#[test]
fn it_is_cut_to_the_127_characters_that_windows_shows() {
    let long = |name: String| [json!({ "name": name, "windows": [{ "usedPercent": 1 }] })];

    assert_eq!(
        tooltip(&long("a".repeat(200))),
        format!("Token Huddle\n{}", "a".repeat(114))
    );
    // Windows counts UTF-16 units: an emoji is two, and half of one is never shown.
    assert_eq!(
        tooltip(&long("😀".repeat(80))),
        format!("Token Huddle\n{}", "😀".repeat(57))
    );
    assert_eq!(
        tooltip(&long(format!("a{}", "😀".repeat(80)))),
        format!("Token Huddle\na{}", "😀".repeat(56))
    );
}
