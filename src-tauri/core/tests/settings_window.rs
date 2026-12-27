//! What the settings window shows and changes. The commands and the coercion
//! of odd values are compared with Electron in app/tests/settings_window.rs.

use std::{collections::BTreeMap, path::Path};

use huddle_core::{
    providers::{Account, Cache, Connection, ConnectionStatus, Context, Options, Plan, Provider},
    settings::Settings,
    settings_window::{self as window, View},
};
use serde_json::{Value, json};

/// Found, also in the folder `/work`. Only `a` can be connected.
struct Fake(&'static str);

impl Provider for Fake {
    fn id(&self) -> &str {
        self.0
    }
    fn name(&self) -> &str {
        self.0
    }
    fn accent(&self) -> &str {
        "#123456"
    }
    fn about(&self) -> &str {
        "For the tests."
    }
    fn detect(&self, options: &Options) -> bool {
        options.get("home").is_none_or(|home| home == "/work")
    }
    fn read(&self, _context: &Context, _cache: &mut Cache) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn connection(&self) -> Option<&dyn Connection> {
        (self.0 == "a").then_some(self)
    }
}

impl Connection for Fake {
    fn status(&self, _account: &Account) -> ConnectionStatus {
        ConnectionStatus {
            state: "disconnected",
            detail: String::new(),
        }
    }
    fn plan(&self, account: &Account) -> Plan {
        Plan {
            file: format!("{}/{}", account.data_dir.display(), account.key),
            adds: "{}".into(),
            backup: "backup".into(),
        }
    }
    fn connect(&self, _account: &Account) -> Result<(), String> {
        Ok(())
    }
    fn disconnect(&self, _account: &Account) -> Result<(), String> {
        Ok(())
    }
}

const PROVIDERS: [&dyn Provider; 2] = [&Fake("a"), &Fake("b")];

fn card(key: &str, provider: &str) -> Value {
    json!({ "key": key, "provider": provider, "label": null, "enabled": true, "alerts": true, "options": {} })
}

fn settings(instances: Value) -> Settings {
    let mut settings = Settings::default();
    settings.set_instances(instances);
    settings
}

/// A later version, or a provider that is not ported yet.
#[test]
fn every_change_keeps_the_cards_of_providers_this_build_does_not_know() {
    let other = json!({ "key": "new", "provider": "new", "more": 1 });
    let mut settings = settings(json!([card("a", "a"), other, card("b", "b")]));

    window::set_enabled(&mut settings, &PROVIDERS, &json!("a"), &json!(false)).unwrap();
    window::set_alerts(&mut settings, &PROVIDERS, &json!("b"), &json!(false)).unwrap();
    window::move_card(&mut settings, &PROVIDERS, &json!("b"), &json!(-1)).unwrap();
    let account = json!({ "provider": "a", "label": "Work", "home": "/work" });
    let list = window::add(&settings, &PROVIDERS, &account).unwrap();
    settings.set_instances(list);

    let mut a = card("a", "a");
    a["enabled"] = json!(false);
    let mut b = card("b", "b");
    b["alerts"] = json!(false);
    let list = settings.instances();
    let added = list[3].clone();
    assert_eq!(list, json!([b, other, a, added]));
    assert_eq!(added["label"], "Work");

    window::remove(&mut settings, &PROVIDERS, &added["key"]).unwrap();
    assert_eq!(settings.instances(), json!([b, other, a]));
    assert_eq!(
        window::set_alerts(&mut settings, &PROVIDERS, &json!("new"), &json!(false)),
        Err("Unknown card"),
        "it is not on the list the window shows"
    );
}

#[test]
fn a_refused_threshold_changes_nothing() {
    let mut settings = Settings::default();
    window::set_thresholds(&mut settings, &json!(["90", "60"])).unwrap();
    assert_eq!(settings.other["thresholds"], json!([60, 90]));

    assert_eq!(
        window::set_thresholds(&mut settings, &json!(["90", "0"])),
        Err("Enter a whole number from 1 to 100")
    );
    assert_eq!(settings.other["thresholds"], json!([60, 90]));
}

#[test]
fn the_state_has_a_welcome_only_until_the_onboarding_is_finished() {
    let mut settings = settings(json!([card("a", "a")]));
    let detected = BTreeMap::from([("a".to_owned(), true)]);
    let state = |settings: &Settings| {
        json!(window::state(&View {
            settings,
            detected: &detected,
            data_dir: Path::new("/data"),
            providers: &PROVIDERS,
            theme: "dark",
            version: "1.2.3",
        }))
    };

    let first = state(&settings);
    assert_eq!(first["welcome"]["tools"][0]["found"], true);
    assert_eq!(first["welcome"]["tools"][0]["card"], first["cards"][0]);
    assert_eq!(first["welcome"]["tools"][1]["found"], false);

    settings.onboarded = true;
    settings.check_updates = false;
    let later = state(&settings);
    assert_eq!(later.get("welcome"), None);
    assert_eq!(later["thresholds"], json!([80, 95]));
    assert_eq!(later["updates"]["version"], "1.2.3");
    assert_eq!(later["updates"]["enabled"], false);
}

#[test]
fn only_a_card_on_the_list_whose_tool_has_a_connection_can_be_connected() {
    let settings = settings(json!([card("a", "a"), card("b", "b"), card("new", "new")]));
    let bridge = |key: Value| window::bridge(&settings, &PROVIDERS, Path::new("/data"), &key);

    let consent = bridge(json!("a")).ok().unwrap().consent();
    assert_eq!(consent.message, "Connect a?");
    assert!(consent.detail.contains("\n/data/a\n"));
    for key in [
        json!("b"),
        json!("new"),
        json!("nope"),
        json!(["a"]),
        json!(5),
        Value::Null,
    ] {
        let error = bridge(key.clone()).err();
        assert_eq!(error, Some("This card has nothing to connect"), "{key}");
    }
}

#[test]
fn a_tool_without_a_link_says_so() {
    let settings = settings(json!([card("a", "a")]));
    let bridge = window::bridge(&settings, &PROVIDERS, Path::new("/data"), &json!("a"));
    assert_eq!(
        bridge.ok().unwrap().link(),
        Err("This card has nothing to link".into())
    );
}

/// The user agrees to one change; another folder is another change.
#[test]
fn a_card_with_another_folder_is_not_the_same_account() {
    let bridge = |card: Value| {
        let settings = settings(json!([card]));
        window::bridge(&settings, &PROVIDERS, Path::new("/data"), &json!("a-1"))
            .ok()
            .unwrap()
    };
    let mut work = card("a-1", "a");
    work["options"] = json!({ "home": "/work" });
    let mut renamed = work.clone();
    renamed["label"] = json!("Office");
    renamed["enabled"] = json!(false);
    let mut moved = work.clone();
    moved["options"] = json!({ "home": "/other" });

    let before = bridge(work);
    assert!(before.is_added_account());
    assert!(before.same_account(&bridge(renamed)));
    assert!(!before.same_account(&bridge(moved)));
}
