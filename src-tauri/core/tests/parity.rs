//! The core crate and the Electron app read the same folders and must show the
//! same cards. The expected cards are printed by the JS providers; see
//! test/fixtures/README.md.

use std::{fs, path::PathBuf};

use huddle_core::{
    instances::{Caches, Pass, collect, sanitize},
    providers::PROVIDERS,
};
use serde_json::{Value, json};

/// 2026-11-17T12:00:00Z
const NOW: i64 = 1_794_916_800_000;

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/claude-parity")
        .join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(lines) => lines.iter().map(text).collect::<Vec<_>>().join("\n"),
        value => value.to_string(),
    }
}

/// The same steps as `run` in scripts/claude-parity.js.
fn run(case: &Value) -> Value {
    let root = tempfile::tempdir().unwrap();
    let data_dir = root.path().join("data");
    fs::create_dir(&data_dir).unwrap();
    let data = data_dir.to_str().unwrap().replace('\\', "/");
    for (name, content) in case["files"].as_object().unwrap() {
        let file: PathBuf = root.path().join(name).components().collect();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text(content).replace("{data}", &data)).unwrap();
    }
    let list = case["instances"].as_array().unwrap().iter().map(|card| {
        let mut card = card.clone();
        let home = root.path().join(card["home"].as_str().unwrap());
        card["options"] = json!({ "home": home });
        if card["provider"].is_null() {
            card["provider"] = json!("claude");
        }
        card
    });
    let pass = Pass {
        data_dir: &data_dir,
        local_only: false,
        force: false,
        now: NOW,
    };
    let instances = sanitize(&list.collect(), PROVIDERS);
    json!(collect(
        &instances,
        PROVIDERS,
        &mut Caches::default(),
        &pass
    ))
}

#[cfg(windows)]
#[test]
fn claude_cards_match_the_electron_app_on_the_same_folders() {
    let expected = fixture("expected.json");
    let cases = fixture("cases.json");
    let cases = cases.as_array().unwrap();
    assert_eq!(cases.len(), expected.as_object().unwrap().len());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let (ours, electron) = (run(case), &expected[name]);
        assert_eq!(&ours, electron, "{name}\nours: {ours:#}");
    }
}
