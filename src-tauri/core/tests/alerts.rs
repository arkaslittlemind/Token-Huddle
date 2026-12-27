//! Ported from test/alerts.test.js.

use huddle_core::{
    alerts::{
        Alert, Check, DEFAULT_THRESHOLDS, SentAlerts, check, parse_thresholds, sanitize_sent,
        sanitize_thresholds,
    },
    instances::{Instance, sanitize},
    providers::PROVIDERS,
};
use serde_json::{Value, json};

/// 2026-11-15T12:00:00Z
const NOW: i64 = 1_794_744_000_000;
const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

fn cards(list: Value) -> Vec<Instance> {
    sanitize(&list, PROVIDERS)
}

/// One card with one window, as the widget gets it; `extra` replaces its fields.
fn reading(used: f64, extra: Value) -> Value {
    let mut window = json!({
        "id": "five_hour",
        "label": "Session",
        "usedPercent": used,
        "resetsAt": NOW + 2 * HOUR,
        "rolledOver": false,
    });
    for (key, value) in extra.as_object().into_iter().flatten() {
        window[key] = value.clone();
    }
    json!({ "key": "claude", "name": "Claude Code", "windows": [window] })
}

fn at(used: f64) -> Value {
    reading(used, json!({}))
}

fn run_at(now: i64, reading: Value, sent: &SentAlerts) -> (Vec<Alert>, SentAlerts) {
    check(&Check {
        readings: &[reading],
        instances: &cards(json!([{ "provider": "claude" }])),
        thresholds: &[80, 95],
        sent,
        now,
    })
}

fn run(reading: Value, sent: &SentAlerts) -> (Vec<Alert>, SentAlerts) {
    run_at(NOW, reading, sent)
}

fn first(reading: Value) -> (Vec<Alert>, SentAlerts) {
    run(reading, &SentAlerts::new())
}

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

#[test]
fn sanitize_sent_drops_malformed_entries() {
    let clean = sanitize_sent(&json!({
        "claude/five_hour": { "level": 80, "resetsAt": NOW },
        "codex/primary": { "level": 95, "resetsAt": null },
        "no-slash": { "level": 80, "resetsAt": NOW },
        "claude/bad-level": { "level": "high", "resetsAt": NOW },
        "claude/bad-reset": { "level": 80, "resetsAt": "soon" },
        "claude/no-reset": { "level": 80 },
        "claude/null": null,
    }));
    assert_eq!(
        json!(clean),
        json!({
            "claude/five_hour": { "level": 80, "resetsAt": NOW },
            "codex/primary": { "level": 95, "resetsAt": null },
        })
    );
    for bad in [Value::Null, json!([1, 2]), json!("x")] {
        assert_eq!(json!(sanitize_sent(&bad)), json!({}), "{bad}");
    }
}

#[test]
fn a_first_crossing_notifies_once_and_the_next_reading_does_not_repeat_it() {
    let (alerts, sent) = first(at(79.9));
    assert_eq!(alerts, []);
    assert_eq!(json!(sent), json!({}));

    let (alerts, sent) = first(at(81.4));
    assert_eq!(
        alerts,
        [Alert {
            title: "Claude Code · Session at 81%".into(),
            body: "Resets in 2h 0m".into(),
        }]
    );
    assert_eq!(
        json!(sent),
        json!({ "claude/five_hour": { "level": 80, "resetsAt": NOW + 2 * HOUR } })
    );

    let (alerts, again) = run_at(NOW + MINUTE, at(84.0), &sent);
    assert_eq!(alerts, []);
    assert_eq!(again, sent);
}

#[test]
fn the_second_threshold_notifies_after_the_first_and_a_jump_past_both_sends_one() {
    let (_, sent) = first(at(82.0));
    let (alerts, sent) = run(at(96.0), &sent);
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].title, "Claude Code · Session at 96%");
    assert_eq!(json!(sent)["claude/five_hour"]["level"], 95);

    let (alerts, sent) = first(at(97.0));
    assert_eq!(alerts.len(), 1);
    assert_eq!(json!(sent)["claude/five_hour"]["level"], 95);
}

#[test]
fn a_small_change_in_the_reset_time_keeps_the_period_and_a_later_reset_re_arms() {
    let (_, sent) = first(at(85.0));
    let moved = json!({ "resetsAt": NOW + 2 * HOUR + 40 * 1000 });
    let (alerts, jitter) = run(reading(86.0, moved), &sent);
    assert_eq!(alerts, []);
    assert_eq!(
        jitter, sent,
        "keeps the time first recorded, so nothing is saved"
    );

    let later = json!({ "resetsAt": NOW + 7 * HOUR });
    let (alerts, next) = run_at(NOW + 3 * HOUR, reading(81.0, later), &sent);
    assert_eq!(alerts.len(), 1);
    assert_eq!(
        json!(next)["claude/five_hour"],
        json!({ "level": 80, "resetsAt": NOW + 7 * HOUR })
    );
}

#[test]
fn a_rolled_over_window_never_notifies_and_clears_its_record() {
    let rolled = json!({ "resetsAt": null, "rolledOver": true });
    let (_, sent) = first(at(90.0));
    let (alerts, sent) = run_at(NOW + 3 * HOUR, reading(0.0, rolled.clone()), &sent);
    assert_eq!(alerts, []);
    assert_eq!(json!(sent), json!({}));
    assert_eq!(first(reading(99.0, rolled)).0, []);
}

#[test]
fn a_window_without_a_reset_time_re_arms_when_usage_falls_below_the_sent_level() {
    let open = |used| reading(used, json!({ "resetsAt": null }));
    let (alerts, sent) = first(open(82.0));
    assert_eq!(alerts[0].body, "Over 80% of this limit");
    assert_eq!(run(open(83.0), &sent).0, []);
    let (_, dropped) = run(open(10.0), &sent);
    assert_eq!(json!(dropped), json!({}));
    assert_eq!(run(open(81.0), &dropped).0.len(), 1);
}

#[test]
fn a_reset_time_appearing_for_a_window_recorded_without_one_starts_a_new_period() {
    let (_, sent) = first(reading(85.0, json!({ "resetsAt": null })));
    let (alerts, timed) = run(at(86.0), &sent);
    assert_eq!(alerts.len(), 1);
    assert_eq!(
        json!(timed)["claude/five_hour"],
        json!({ "level": 80, "resetsAt": NOW + 2 * HOUR })
    );
    assert_eq!(run(at(87.0), &timed).0, []);
}

#[test]
fn a_card_with_alerts_off_sends_nothing_and_one_without_the_field_is_on() {
    let alerts = |card: Value| {
        let (alerts, _) = check(&Check {
            readings: &[at(99.0)],
            instances: &cards(json!([card])),
            thresholds: &[80, 95],
            sent: &SentAlerts::new(),
            now: NOW,
        });
        alerts.len()
    };
    assert_eq!(alerts(json!({ "provider": "claude", "alerts": false })), 0);
    assert_eq!(alerts(json!({ "provider": "claude" })), 1);
}

#[test]
fn raising_a_threshold_above_the_sent_level_can_notify_again_in_the_same_period() {
    let (_, sent) = first(at(91.0));
    let (alerts, raised) = check(&Check {
        readings: &[at(91.0)],
        instances: &cards(json!([{ "provider": "claude" }])),
        thresholds: &[90],
        sent: &sent,
        now: NOW,
    });
    assert_eq!(alerts.len(), 1);
    assert_eq!(json!(raised)["claude/five_hour"]["level"], 90);
}

#[test]
fn records_for_removed_cards_and_long_past_resets_are_pruned() {
    let sent = sanitize_sent(&json!({
        "claude/five_hour": { "level": 80, "resetsAt": NOW + HOUR },
        "gone/five_hour": { "level": 80, "resetsAt": NOW + HOUR },
        "claude/seven_day": { "level": 95, "resetsAt": NOW - 2 * DAY },
        "claude/open": { "level": 80, "resetsAt": null },
    }));
    let (_, sent) = check(&Check {
        readings: &[],
        instances: &cards(json!([{ "provider": "claude" }])),
        thresholds: &[80, 95],
        sent: &sent,
        now: NOW,
    });
    assert_eq!(
        json!(sent),
        json!({
            "claude/five_hour": { "level": 80, "resetsAt": NOW + HOUR },
            "claude/open": { "level": 80, "resetsAt": null },
        })
    );
}

#[test]
fn the_reset_text_uses_minutes_hours_and_days() {
    let body = |resets_at: i64| {
        let (alerts, _) = first(reading(85.0, json!({ "resetsAt": resets_at })));
        alerts[0].body.clone()
    };
    assert_eq!(body(NOW + 30 * 1000), "Resets in 1m");
    assert_eq!(body(NOW + 45 * MINUTE), "Resets in 45m");
    assert_eq!(body(NOW + 3 * DAY + 5 * HOUR), "Resets in 3d 5h");
}
