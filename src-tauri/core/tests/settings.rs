use std::path::PathBuf;

use huddle_core::settings;
use serde_json::Value;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures")
        .join(name)
}

fn read_json(path: &std::path::Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn a_file_written_by_0_1_4_is_saved_back_without_loss() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("settings.json");

    let loaded = settings::load(&fixture("settings-0.1.4.json"));
    settings::save(&out, &loaded).unwrap();

    assert_eq!(read_json(&out), read_json(&fixture("settings-0.1.4.json")));
}

#[test]
fn a_missing_file_is_a_first_run_with_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let loaded = settings::load(&dir.path().join("settings.json"));

    assert!(!loaded.onboarded, "the first-run welcome has not been seen");
    assert_eq!(loaded, settings::Settings::default());
    assert_eq!((loaded.x, loaded.y), (None, None));
    assert!(loaded.check_updates);
}

#[test]
fn an_unreadable_file_belongs_to_an_existing_user() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    for damage in ["{ not json", "[]", ""] {
        std::fs::write(&path, damage).unwrap();

        let loaded = settings::load(&path);

        assert!(loaded.onboarded, "the welcome is not shown again: {damage}");
        assert_eq!(loaded.appearance.theme, "dark");
    }
}

#[test]
fn a_file_from_before_the_welcome_counts_as_onboarded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{ "compact": true }"#).unwrap();

    let loaded = settings::load(&path);

    assert!(loaded.onboarded);
    assert!(loaded.compact);
}

#[test]
fn wrong_types_fall_back_to_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(
        &path,
        r#"{ "x": "left", "checkUpdates": "yes", "theme": "blue", "size": 120 }"#,
    )
    .unwrap();

    let loaded = settings::load(&path);

    assert_eq!(loaded.x, None);
    assert!(
        loaded.check_updates,
        "update checks stay on unless turned off"
    );
    assert_eq!(loaded.appearance.theme, "dark");
    assert_eq!(loaded.appearance.size, 100);
}

#[test]
fn a_change_is_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Token Huddle").join("settings.json");
    let mut changed = settings::load(&fixture("settings-0.1.4.json"));
    changed.compact = false;
    changed.x = None;

    settings::save(&path, &changed).unwrap();

    assert_eq!(settings::load(&path), changed);
    assert_eq!(read_json(&path)["x"], Value::Null);
}
