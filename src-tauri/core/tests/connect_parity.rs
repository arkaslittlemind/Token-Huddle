//! Connect, Disconnect and link must leave the same files as the Electron app
//! does. The expected ones are written by the JS provider; see
//! test/fixtures/README.md.
#![cfg(windows)]

use std::{fs, path::PathBuf};

use huddle_core::providers::{Account, Options, Provider, claude::Claude};
use serde_json::{Value, json};

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/connect-parity")
        .join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// The same steps as `run` in scripts/connect-parity.js.
fn run(case: &Value, script: &Value) -> Value {
    let root = tempfile::tempdir().unwrap();
    let (home, data_dir) = (root.path().join("home"), root.path().join("bridge"));
    fs::create_dir(&home).unwrap();
    let data = data_dir.to_str().unwrap().replace('\\', "/");
    let mask = |text: &str| {
        text.replace(&data, "{data}")
            .replace(root.path().to_str().unwrap(), "{root}")
            .replace('\\', "/")
    };
    let read = |name: &str| {
        let text = fs::read_to_string(home.join(name)).ok();
        text.map(|text| text.replace(&data, "{data}"))
    };
    if let Some(settings) = case["settings"].as_str() {
        fs::write(
            home.join("settings.json"),
            settings.replace("{data}", &data),
        )
        .unwrap();
    }

    let options = Options::from_iter([("home".to_owned(), json!(home))]);
    let account = Account {
        options: &options,
        key: case["key"].as_str().unwrap_or("claude"),
        data_dir: &data_dir,
        platform: "windows",
    };
    let connection = Claude.connection().unwrap();
    let state = || connection.status(&account).state;
    let answer = |result: Result<(), String>| result.err().map(|error| mask(&error));
    let read_script = || fs::read_to_string(data_dir.join("token-huddle-statusline.ps1")).ok();

    let plan = connection.plan(&account);
    let mut result = json!({
        "plan": { "file": mask(&plan.file), "adds": mask(&plan.adds), "backup": mask(&plan.backup) },
        "before": state(),
    });
    result["connect"] = json!(answer(connection.connect(&account)));
    if result["connect"].is_null() {
        assert_eq!(json!(read_script()), *script);
    } else {
        assert_eq!(read_script(), None, "nothing is written when it is refused");
    }
    result["connected"] = json!([
        state(),
        read("settings.json"),
        read("settings.json.token-huddle-backup")
    ]);
    if result["before"] != "error" {
        result["disconnect"] = json!(answer(connection.disconnect(&account)));
    }
    result["disconnected"] = json!([state(), read("settings.json")]);
    let link = connection.link(&account).unwrap();
    assert_eq!(json!(read_script()), *script);
    result["link"] = json!({ "prefix": mask(&link.prefix), "file": mask(&link.file) });
    result
}

#[test]
fn every_file_ends_up_as_the_electron_app_leaves_it() {
    let expected = fixture("expected.json");
    let cases = fixture("cases.json");
    let cases = cases.as_array().unwrap();
    assert_eq!(cases.len(), expected["results"].as_object().unwrap().len());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let (ours, electron) = (run(case, &expected["script"]), &expected["results"][name]);
        for (step, electron) in electron.as_object().unwrap() {
            assert_eq!(&ours[step], electron, "{name}: {step}");
        }
    }
}
