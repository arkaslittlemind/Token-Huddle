//! What the settings window shows and changes. The commands and the coercion
//! of odd values are compared with Electron in app/tests/settings_window.rs.

use std::{collections::BTreeMap, path::Path};

use huddle_core::{
    providers::{Account, Cache, Connection, ConnectionStatus, Context, Options, Plan, Provider},
    settings::Settings,
    settings_window::{self as window, View},
    updates::{self, Event},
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
            update: &updates::State::default(),
            options: updates::Options {
                packaged: true,
                portable: false,
                demo: false,
                enabled: settings.check_updates,
            },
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

/// The page turns the button off without `canCheck`.
#[test]
fn a_check_can_be_started_when_none_runs_and_nothing_is_being_installed() {
    let installed = updates::Options {
        packaged: true,
        portable: false,
        demo: false,
        enabled: false,
    };
    let shown = |update: &updates::State, options: updates::Options| {
        let state = json!(window::state(&View {
            settings: &Settings::default(),
            detected: &BTreeMap::new(),
            data_dir: Path::new("/data"),
            providers: &[],
            theme: "dark",
            version: "1.2.3",
            update,
            options,
        }));
        state["updates"].clone()
    };

    let mut state = updates::State::default();
    for (event, checking, can_check) in [
        (Event::Disabled, false, true),
        (Event::Checking { manual: true }, true, false),
        (
            Event::Available {
                version: "2.0.0".into(),
            },
            false,
            true,
        ),
        (Event::InstallClicked, false, false),
        (Event::Downloaded, false, false),
        (Event::Error, false, true),
    ] {
        state = state.reduce(&event);
        let updates = shown(&state, installed);
        assert_eq!(updates["checking"], checking, "{event:?}");
        assert_eq!(updates["canCheck"], can_check, "{event:?}");
    }
    assert_eq!(
        shown(&state, installed),
        json!({
            "version": "1.2.3",
            "enabled": false,
            "checking": false,
            "canCheck": true,
            "label": "Install update 2.0.0",
            "clickable": true,
            "status": "Update failed. Try again from the tray or Settings.",
            "action": "install",
        })
    );
    for options in [
        updates::Options {
            demo: true,
            ..installed
        },
        updates::Options {
            packaged: false,
            ..installed
        },
    ] {
        assert_eq!(
            shown(&updates::State::default(), options)["canCheck"],
            false
        );
    }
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
fn the_consent_breaks_a_long_path_after_a_folder_because_windows_would_shorten_it() {
    let settings = settings(json!([card("a", "a")]));
    let detail = |data_dir: &str| {
        let bridge = window::bridge(&settings, &PROVIDERS, Path::new(data_dir), &json!("a"));
        bridge.ok().unwrap().consent().detail
    };

    // 72 characters with the "/a" that the tool adds: the longest path on one line.
    let fits = format!("/work/{}", "x".repeat(64));
    assert!(detail(&fits).contains(&format!("\n{fits}/a\n")));

    let deep = "/home/someone/customer-accounts/claude-code-profiles/production-environment/team-workspace/account-two";
    assert!(detail(deep).contains(
        "\n/home/someone/customer-accounts/claude-code-profiles/\nproduction-environment/team-workspace/account-two/a\n"
    ));

    // One name that is longer than a line.
    let name = format!("/work/{}", "x".repeat(100));
    assert!(detail(&name).contains(&format!(
        "\n/work/\n{}\n{}/a\n",
        "x".repeat(72),
        "x".repeat(28)
    )));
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

/// Electron's 480 x 700 and 400 x 420 include the frame, at every scaling.
#[test]
fn the_window_with_its_frame_has_the_size_of_electrons() {
    for (dpi, size, smallest) in [
        (96, (480, 700), (400, 420)),
        (120, (600, 875), (500, 525)),
        (144, (720, 1050), (600, 630)),
        (168, (840, 1225), (700, 735)),
        (192, (960, 1400), (800, 840)),
        (288, (1440, 2100), (1200, 1260)),
        // 104 %, a custom scaling.
        (100, (500, 729), (417, 438)),
    ] {
        assert_eq!(window::pixels(window::SIZE, dpi), size, "{dpi} dpi");
        assert_eq!(window::pixels(window::MIN_SIZE, dpi), smallest, "{dpi} dpi");
    }
}
