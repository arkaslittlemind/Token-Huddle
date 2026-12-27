//! The core crate and the Electron app read the same Codex session logs, get
//! the same answers from the same stand-in for `codex app-server`, and must
//! show the same cards. The expected cards are printed by the JS provider; see
//! test/fixtures/README.md.

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use huddle_core::{
    instances::{Caches, Pass, collect, sanitize},
    providers::PROVIDERS,
};
use serde_json::{Value, json};

/// 2026-11-17T12:00:00Z
const NOW: i64 = 1_794_916_800_000;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures")
        .join(name)
}

fn json_fixture(name: &str) -> Value {
    let path = fixture("codex-parity").join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn text(line: &Value) -> String {
    match (line.as_str(), line["pad"].as_u64()) {
        (Some(text), _) => text.into(),
        (_, Some(pad)) => "x".repeat(pad as usize),
        _ => line.to_string(),
    }
}

/// The same steps as `run` in scripts/codex-parity.js.
fn run(case: &Value) -> Value {
    let root = tempfile::tempdir().unwrap();
    let path = |name: &str| root.path().join(name);
    fs::create_dir(path("home")).unwrap();
    for file in case["files"].as_array().unwrap() {
        let target = path("home/sessions").join(file["path"].as_str().unwrap());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        let lines: Vec<String> = file["lines"].as_array().unwrap().iter().map(text).collect();
        fs::write(&target, lines.join("\n")).unwrap();
        let time = NOW - file["age"].as_i64().unwrap() * 1000;
        let time = SystemTime::UNIX_EPOCH + Duration::from_millis(time as u64);
        let target = File::options().write(true).open(target).unwrap();
        target.set_modified(time).unwrap();
    }
    fs::write(path("answer.json"), case["answer"].to_string()).unwrap();

    let mut caches = Caches::default();
    let mut cards = Vec::new();
    for step in case["steps"].as_array().unwrap() {
        let mode = match step["codex"].as_str().unwrap_or("fail") {
            "answer" => path("answer.json").display().to_string(),
            mode => mode.into(),
        };
        let command = format!(r#"node "{}" "{mode}""#, fixture("fake-codex.js").display());
        let home = path(step["home"].as_str().unwrap_or("home"));
        let saved = json!([{
            "key": case["key"],
            "provider": "codex",
            "options": { "home": home, "command": command },
        }]);
        let pass = Pass {
            data_dir: root.path(),
            local_only: step["localOnly"] == true,
            force: step["force"] == true,
            now: NOW + step["after"].as_i64().unwrap() * 1000,
        };
        let instances = sanitize(&saved, PROVIDERS);
        cards.extend(collect(&instances, PROVIDERS, &mut caches, &pass));
    }
    Value::Array(cards)
}

#[test]
fn codex_cards_match_the_electron_app_on_the_same_logs_and_answers() {
    let expected = json_fixture("expected.json");
    let cases = json_fixture("cases.json");
    let cases = cases.as_array().unwrap();
    assert_eq!(cases.len(), expected.as_object().unwrap().len());
    for (index, case) in cases.iter().enumerate() {
        let name = case["name"].as_str().unwrap();
        let mut case = case.clone();
        case["key"] = json!(format!("codex-{index}"));
        let ours = run(&case);
        assert_eq!(ours, expected[name], "{name}\nours: {ours:#}");
    }
}
