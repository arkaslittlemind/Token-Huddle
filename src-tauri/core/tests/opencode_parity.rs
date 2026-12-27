//! The core crate and the Electron app read the same OpenCode databases and
//! must show the same cards. The expected cards are printed by the JS provider;
//! see test/fixtures/README.md.

use std::{fs, path::PathBuf};

use huddle_core::{
    instances::{Caches, Pass, collect, sanitize},
    providers::PROVIDERS,
};
use rusqlite::Connection;
use serde_json::{Value, json};

/// 2026-11-17T12:00:00Z
const NOW: i64 = 1_794_916_800_000;

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/opencode-parity")
        .join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// The same steps as `run` in scripts/opencode-parity.js.
fn run<'a>(statements: impl Iterator<Item = &'a Value>) -> Value {
    let home = tempfile::tempdir().unwrap();
    let db = Connection::open(home.path().join("opencode.db")).unwrap();
    for sql in statements {
        let sql = sql.as_str().unwrap().replace("{now}", &NOW.to_string());
        db.execute_batch(&sql).unwrap();
    }
    db.close().unwrap();
    let saved = json!([{ "provider": "opencode", "options": { "home": home.path() } }]);
    let pass = Pass {
        data_dir: home.path(),
        local_only: false,
        force: false,
        now: NOW,
    };
    let instances = sanitize(&saved, PROVIDERS);
    let cards = collect(&instances, PROVIDERS, &mut Caches::default(), &pass);
    cards.into_iter().next().unwrap_or_default()
}

#[test]
fn opencode_cards_match_the_electron_app_on_the_same_databases() {
    let expected = fixture("expected.json");
    let cases = fixture("cases.json");
    let schema = cases["schema"].as_array().unwrap();
    let cases = cases["cases"].as_array().unwrap();
    assert_eq!(cases.len(), expected.as_object().unwrap().len());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let ours = run(schema.iter().chain(case["sql"].as_array().unwrap()));
        assert_eq!(ours, expected[name], "{name}\nours: {ours:#}");
    }
}
