//! The update states are the ones of src/main/updates.js: scripts/updates-parity.js
//! wrote down every state it can reach, where each event leads and what each
//! state shows, and this takes the same walk.

use std::{fs, path::Path};

use huddle_core::updates::{Event, Options, State, present};
use serde_json::{Value, json};

fn event(event: &Value) -> Event {
    match event["type"].as_str().unwrap() {
        "checking" => Event::Checking {
            manual: event["manual"] == true,
        },
        "not-available" => Event::NotAvailable,
        "available" => Event::Available {
            version: event["version"].as_str().unwrap().into(),
        },
        "install-clicked" => Event::InstallClicked,
        "progress" => Event::Progress {
            percent: event["percent"].as_f64().unwrap_or(f64::NAN),
        },
        "downloaded" => Event::Downloaded,
        "error" => Event::Error,
        "disabled" => Event::Disabled,
        other => panic!("unknown event {other}"),
    }
}

fn options(options: &Value) -> Options {
    let flag = |name: &str| options[name].as_bool().unwrap();
    Options {
        packaged: flag("packaged"),
        portable: flag("portable"),
        enabled: flag("enabled"),
        demo: false,
    }
}

#[test]
fn every_state_and_text_is_the_one_of_electron() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/updates-parity/expected.json");
    let expected: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    let list = |value: &Value| value.as_array().unwrap().clone();
    let events: Vec<Event> = list(&expected["events"]).iter().map(event).collect();
    let options: Vec<Options> = list(&expected["options"]).iter().map(options).collect();

    // Numbered in the order the walk first reaches them, as the script does.
    let mut states = vec![State::default()];
    let expected = list(&expected["states"]);
    for (index, expected) in expected.iter().enumerate() {
        let state = states[index].clone();
        assert_eq!(json!(state.is_busy()), expected["busy"], "{state:?}");
        assert_eq!(
            json!(state.is_checking()),
            expected["checking"],
            "{state:?}"
        );
        for (options, view) in options.iter().zip(list(&expected["views"])) {
            let shown = json!(present(&state, *options));
            assert_eq!(shown, view, "{state:?} {options:?}");
        }
        for (event, next) in events.iter().zip(list(&expected["next"])) {
            let reached = state.reduce(event);
            let number = states.iter().position(|state| *state == reached);
            let number = number.unwrap_or_else(|| {
                states.push(reached);
                states.len() - 1
            });
            assert_eq!(json!(number), next, "{state:?} {event:?}");
        }
    }
    assert_eq!(states.len(), expected.len());
}
