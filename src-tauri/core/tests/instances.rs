//! Ported from test/instances.test.js.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Mutex, mpsc},
    time::Duration,
};

use huddle_core::{
    instances::{
        self, Caches, Card, Instance, Pass, add_account, collect, describe, discover, normalize,
        remove_account, sanitize, welcome,
    },
    providers::{
        Account, Cache, Connection, ConnectionStatus, Context, Options, PROVIDERS, Plan, Provider,
    },
};
use serde_json::{Value, json};

type Detect = Box<dyn Fn(&Options) -> bool + Send + Sync>;
type Read = Box<dyn Fn(&Context, &mut Cache) -> Result<Value, String> + Send + Sync>;
type Status = Box<dyn Fn(&Account) -> ConnectionStatus + Send + Sync>;

struct Fake {
    id: &'static str,
    name: String,
    about: &'static str,
    detect: Detect,
    read: Read,
    status: Option<Status>,
}

fn fake(id: &'static str) -> Fake {
    Fake {
        id,
        name: id.to_uppercase(),
        about: "",
        detect: Box::new(|_| true),
        read: Box::new(|_, _| Ok(json!({ "state": "ok", "source": "local", "windows": [] }))),
        status: None,
    }
}

fn reading(
    id: &'static str,
    read: impl Fn(&Context, &mut Cache) -> Result<Value, String> + Send + Sync + 'static,
) -> Fake {
    Fake {
        read: Box::new(read),
        ..fake(id)
    }
}

impl Provider for Fake {
    fn id(&self) -> &str {
        self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn accent(&self) -> &str {
        "#123456"
    }
    fn about(&self) -> &str {
        self.about
    }
    fn detect(&self, options: &Options) -> bool {
        (self.detect)(options)
    }
    fn read(&self, context: &Context, cache: &mut Cache) -> Result<Value, String> {
        (self.read)(context, cache)
    }
    fn connection(&self) -> Option<&dyn Connection> {
        self.status.as_ref().map(|_| self as &dyn Connection)
    }
}

impl Connection for Fake {
    fn status(&self, account: &Account) -> ConnectionStatus {
        self.status.as_ref().unwrap()(account)
    }
    fn plan(&self, _account: &Account) -> Plan {
        unimplemented!()
    }
    fn connect(&self, _account: &Account) -> Result<(), String> {
        unimplemented!()
    }
    fn disconnect(&self, _account: &Account) -> Result<(), String> {
        unimplemented!()
    }
}

fn card(key: &str, provider: &str) -> Instance {
    Instance {
        key: key.into(),
        provider: provider.into(),
        label: None,
        enabled: true,
        alerts: true,
        options: Options::new(),
    }
}

fn account(key: &str, provider: &str, label: &str, home: &str) -> Instance {
    let mut options = Options::new();
    options.insert("home".into(), json!(home));
    Instance {
        label: Some(label.into()),
        options,
        ..card(key, provider)
    }
}

fn pass() -> Pass<'static> {
    Pass {
        data_dir: Path::new("/data"),
        local_only: false,
        force: false,
        now: 0,
    }
}

fn collect_now(instances: &[Instance], providers: &[&dyn Provider]) -> Vec<Value> {
    collect(instances, providers, &mut Caches::default(), &pass())
}

/// These fields of each card, as one JSON list per card.
fn fields(cards: &[Value], names: &[&str]) -> Value {
    let row = |card: &Value| names.iter().map(|name| card[*name].clone()).collect();
    Value::Array(cards.iter().map(row).collect())
}

#[test]
fn every_registered_provider_meets_the_contract() {
    let mut ids = Vec::new();
    for provider in PROVIDERS {
        let id = provider.id();
        assert!(id.starts_with(|c: char| c.is_ascii_lowercase()), "{id}");
        assert!(
            id.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "{id}"
        );
        assert!(!ids.contains(&id), "duplicate id {id}");
        ids.push(id);
        assert!(!provider.name().is_empty());
        let hex = provider.accent().strip_prefix('#').unwrap_or_default();
        assert!(hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!provider.about().trim().is_empty(), "{id} has no about");
    }
}

#[test]
fn sanitize_drops_unknown_providers_and_duplicate_keys_and_fills_defaults() {
    let (a, b) = (fake("a"), fake("b"));
    let saved = json!([
        { "provider": "b", "enabled": false, "alerts": false },
        { "provider": "gone" },
        { "key": "a-work", "provider": "a", "label": "Work", "options": { "home": "/work" } },
        { "key": "a-work", "provider": "a" },
        null,
    ]);

    let result = sanitize(&saved, &[&a, &b]);

    assert_eq!(
        json!(result),
        json!([
            { "key": "b", "provider": "b", "label": null, "enabled": false, "alerts": false, "options": {} },
            { "key": "a-work", "provider": "a", "label": "Work", "enabled": true, "alerts": true, "options": { "home": "/work" } },
        ])
    );
    assert_eq!(sanitize(&Value::Null, &[&a, &b]), []);
}

#[test]
fn a_key_that_is_unsafe_for_a_file_name_is_replaced() {
    let long = "a".repeat(42);
    for key in ["../../evil", "", "-a", "A", long.as_str()] {
        let result = sanitize(&json!([{ "key": key, "provider": "a" }]), &[&fake("a")]);
        assert_eq!(result[0].key, "a", "{key}");
    }
}

#[test]
fn discover_adds_a_card_for_each_tool_found_once() {
    let (a, d) = (fake("a"), fake("d"));
    let b = Fake {
        detect: Box::new(|_| false),
        ..fake("b")
    };
    let c = Fake {
        detect: Box::new(|_| panic!("probe failed")),
        ..fake("c")
    };
    let providers: [&dyn Provider; 4] = [&a, &b, &c, &d];

    let first = discover(&json!([{ "provider": "d", "enabled": false }]), &providers);

    let rows: Vec<_> = first
        .instances
        .iter()
        .map(|i| (i.key.as_str(), i.enabled, i.alerts))
        .collect();
    assert_eq!(rows, [("d", false, true), ("a", true, true)]);
    let found =
        [("a", true), ("b", false), ("c", false), ("d", true)].map(|(id, on)| (id.to_owned(), on));
    assert_eq!(first.detected, BTreeMap::from(found));

    let second = discover(&json!(first.instances), &providers);
    assert_eq!(second.instances, first.instances);
}

/// This build knows fewer providers than 0.1.4 until they are all ported, and
/// a later version may add some.
#[test]
fn cards_of_providers_this_build_does_not_know_stay_in_the_saved_list() {
    let (a, b) = (fake("a"), fake("b"));
    let providers: [&dyn Provider; 2] = [&a, &b];
    let codex = json!({ "key": "codex-1", "provider": "codex", "options": { "home": "D:\\x" } });
    let other = json!({ "key": "new", "provider": "new", "more": 1 });
    let (kept_a, kept_b) = (json!(card("a", "a")), json!(card("b", "b")));

    let saved = json!([codex, kept_a, other]);
    let found = discover(&saved, &providers);
    assert_eq!(
        instances::to_saved(&saved, &found.instances, &providers),
        json!([codex, kept_a, other, kept_b])
    );

    let moved = [card("b", "b"), card("a", "a")];
    assert_eq!(
        instances::to_saved(&json!([kept_a, codex, kept_b]), &moved, &providers),
        json!([kept_b, codex, kept_a])
    );
    assert_eq!(
        instances::to_saved(&json!([kept_a, codex, kept_b]), &moved[..1], &providers),
        json!([kept_b, codex])
    );
    assert_eq!(
        instances::to_saved(&Value::Null, &[], &providers),
        json!([])
    );
}

#[test]
fn a_second_account_of_a_provider_keeps_its_own_card_and_state() {
    let a = reading("a", |context, cache| {
        let reads: &mut u32 = cache.state();
        *reads += 1;
        let home = context.account.options["home"].as_str().unwrap();
        Ok(json!({ "state": "ok", "plan": format!("{home}#{reads}") }))
    });
    let one = Instance {
        label: None,
        ..account("multi-1", "a", "", "one")
    };
    let two = account("multi-2", "a", "Work", "two");
    let both = [one, two.clone()];
    let mut caches = Caches::default();

    collect(&both, &[&a], &mut caches, &pass());
    collect(&[two], &[&a], &mut caches, &pass());
    let cards = collect(&both, &[&a], &mut caches, &pass());

    assert_eq!(
        fields(&cards, &["key", "name", "plan"]),
        json!([["multi-1", "A", "one#2"], ["multi-2", "A · Work", "two#3"]])
    );
}

#[test]
fn collect_skips_disabled_cards_and_isolates_a_failing_provider() {
    let good = fake("good");
    let bad = reading("bad", |_, _| Err("boom".into()));
    let off = fake("off");
    let cards = collect_now(
        &[
            card("bad", "bad"),
            Instance {
                enabled: false,
                ..card("off", "off")
            },
            card("good", "good"),
            card("removed", "removed"),
        ],
        &[&good, &bad, &off],
    );
    assert_eq!(
        fields(&cards, &["key", "state", "message"]),
        json!([["bad", "error", "boom"], ["good", "ok", ""]])
    );
}

#[test]
fn a_provider_that_panics_takes_down_only_its_own_card() {
    let broken = reading("broken", |_, _| panic!("a bug"));
    let cards = collect_now(
        &[card("broken", "broken"), card("good", "good")],
        &[&broken, &fake("good")],
    );
    assert_eq!(fields(&cards, &["state"]), json!([["error"], ["ok"]]));
    assert_ne!(cards[0]["message"], "");
}

#[test]
fn a_slow_card_does_not_hold_up_the_others() {
    let (done, wait) = mpsc::channel();
    let (done, wait) = (Mutex::new(done), Mutex::new(wait));
    let slow = reading("slow", move |_, _| {
        let other = wait.lock().unwrap().recv_timeout(Duration::from_secs(10));
        other.map_err(|_| "the other card was not read meanwhile".to_owned())
    });
    let quick = reading("quick", move |_, _| {
        done.lock().unwrap().send(json!({ "state": "ok" })).unwrap();
        Ok(json!({ "state": "ok" }))
    });
    let cards = collect_now(
        &[card("slow", "slow"), card("quick", "quick")],
        &[&slow, &quick],
    );
    assert_eq!(
        fields(&cards, &["key", "state"]),
        json!([["slow", "ok"], ["quick", "ok"]])
    );
}

#[test]
fn normalize_repairs_whatever_a_provider_returns() {
    let (provider, instance) = (fake("a"), card("a", "a"));

    let messy = normalize(
        &json!({
            "state": "fine",
            "source": "guess",
            "updatedAt": "yesterday",
            "windows": [
                { "usedPercent": 250, "resetsAt": "soon" },
                { "usedPercent": "lots" },
                null,
                { "id": "w", "label": "Weekly", "short": "7d", "usedPercent": 40, "resetsAt": 5, "windowMs": 10 },
            ],
            "stats": [{ "label": "Today", "value": 12 }, { "label": "x" }, 7],
            "spark": [1, -2, "a"],
        }),
        &provider,
        &instance,
    );
    assert_eq!(messy["state"], "error");
    assert_eq!(messy["source"], Value::Null);
    assert_eq!(messy["updatedAt"], Value::Null);
    assert_eq!(
        messy["windows"],
        json!([
            { "id": "0", "label": "Usage", "short": "", "windowMs": null, "usedPercent": 100, "resetsAt": null, "rolledOver": false },
            { "id": "w", "label": "Weekly", "short": "7d", "windowMs": 10, "usedPercent": 40, "resetsAt": 5, "rolledOver": false },
        ])
    );
    assert_eq!(messy["stats"], json!([{ "label": "Today", "value": "12" }]));
    assert_eq!(messy["spark"], json!([1, 0, 0]));

    let nothing = normalize(&Value::Null, &provider, &instance);
    assert_eq!(nothing["state"], "error");
    assert_ne!(nothing["message"], "");
    assert_eq!(nothing["windows"], json!([]));
    assert_eq!(nothing["name"], "A");
    assert_eq!(nothing["accent"], "#123456");
}

#[test]
fn the_card_key_and_data_folder_reach_the_provider() {
    let a = reading("a", |context, _| {
        assert_eq!(context.account.key, "a-1f2e3d");
        assert_eq!(context.account.data_dir, Path::new("/data"));
        assert_eq!(context.account.options["home"], "/work");
        Ok(json!({ "state": "ok", "source": "local", "via": "A files" }))
    });
    let cards = collect_now(&[account("a-1f2e3d", "a", "Work", "/work")], &[&a]);
    assert_eq!(
        fields(&cards, &["state", "via"]),
        json!([["ok", "A files"]])
    );
}

#[test]
fn add_account_checks_the_folder_before_saving_anything() {
    let a = Fake {
        detect: Box::new(|options| options.get("home") == Some(&json!("/good"))),
        ..fake("a")
    };
    let start = [card("a", "a")];
    let add = |list: &[Instance], provider: &str, label: &str, home: &str| {
        add_account(list, provider, label, home, &[&a])
    };
    let error = |provider, label, home| add(&start, provider, label, home).unwrap_err();

    assert_eq!(error("nope", "x", "/good"), "Unknown provider");
    assert_eq!(error("a", " ", "/good"), "Give this account a name");
    assert_eq!(
        error("a", "Work", ""),
        "Choose the folder this account keeps its data in"
    );
    assert_eq!(error("a", "Work", "/bad"), "No A data found in that folder");

    let added = add(&start, "a", "  Work  ", "/good").unwrap();
    assert_eq!(added.len(), 2);
    let key = &added[1].key;
    let hex = key.strip_prefix("a-").unwrap();
    assert!(
        hex.len() == 6 && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')),
        "{key}"
    );
    assert_eq!(added[1], account(key, "a", "Work", "/good"));

    assert_eq!(
        add(&added, "a", "Again", "/good").unwrap_err(),
        "That folder is already on the list"
    );
    let long = add(&start, "a", &"x".repeat(40), "/good").unwrap();
    assert_eq!(long[1].label, Some("x".repeat(30)));
}

fn keys(instances: &[Instance]) -> Vec<&str> {
    instances.iter().map(|i| i.key.as_str()).collect()
}

#[test]
fn only_added_accounts_can_be_removed() {
    let list = [card("a", "a"), card("a-123abc", "a")];
    assert_eq!(keys(&remove_account(&list, "a-123abc")), ["a"]);
    assert_eq!(remove_account(&list, "a"), list);
}

#[test]
fn move_reorders_within_the_list_and_ignores_impossible_moves() {
    let list = [card("a", "a"), card("b", "b"), card("c", "c")];
    let moved = |key, direction| keys(&instances::move_card(&list, key, direction)).concat();
    assert_eq!(moved("c", -1), "acb");
    assert_eq!(moved("a", 1), "bac");
    assert_eq!(moved("a", -1), "abc");
    assert_eq!(moved("c", 1), "abc");
    assert_eq!(moved("zzz", 1), "abc");
}

#[test]
fn describe_lists_every_card_with_its_connection_state() {
    let status =
        |status: fn(&Account) -> ConnectionStatus| -> Option<Status> { Some(Box::new(status)) };
    let plain = fake("plain");
    let bridged = Fake {
        status: status(|account| ConnectionStatus {
            state: if account.key == "bridged" {
                "connected"
            } else {
                "disconnected"
            },
            detail: account.data_dir.to_string_lossy().into(),
        }),
        ..fake("bridged")
    };

    let state = describe(
        &[
            card("bridged", "bridged"),
            Instance {
                enabled: false,
                alerts: false,
                ..account("bridged-0a0a0a", "bridged", "Work", "/work")
            },
            card("plain", "plain"),
            card("gone", "gone"),
        ],
        Path::new("/data"),
        &[&plain, &bridged],
    );

    let connected = json!({ "state": "connected", "detail": "/data" });
    let disconnected = json!({ "state": "disconnected", "detail": "/data" });
    assert_eq!(
        json!(state),
        json!({
            "cards": [
                { "key": "bridged", "provider": "bridged", "name": "BRIDGED", "accent": "#123456", "enabled": true, "alerts": true, "removable": false, "home": "", "connection": connected },
                { "key": "bridged-0a0a0a", "provider": "bridged", "name": "BRIDGED · Work", "accent": "#123456", "enabled": false, "alerts": false, "removable": true, "home": "/work", "connection": disconnected },
                { "key": "plain", "provider": "plain", "name": "PLAIN", "accent": "#123456", "enabled": true, "alerts": true, "removable": false, "home": "", "connection": null },
            ],
            "providers": [{ "id": "plain", "name": "PLAIN" }, { "id": "bridged", "name": "BRIDGED" }],
        })
    );
}

fn described(key: &str) -> Card {
    let a = fake("a");
    let state = describe(&[card(key, "a")], Path::new("/data"), &[&a]);
    state.cards.into_iter().next().unwrap()
}

#[test]
fn welcome_lists_every_provider_in_registry_order_found_or_not() {
    let a = Fake {
        about: "From A.",
        ..fake("a")
    };
    let detected = BTreeMap::from([("a".to_owned(), true)]);
    assert_eq!(
        json!(welcome(&[&a, &fake("b")], &detected, &[])),
        json!({ "tools": [
            { "id": "a", "name": "A", "accent": "#123456", "found": true, "about": "From A.", "card": null },
            { "id": "b", "name": "B", "accent": "#123456", "found": false, "about": "", "card": null },
        ] })
    );
}

#[test]
fn welcome_passes_only_the_default_card_through() {
    let detected = BTreeMap::from([("a".to_owned(), true)]);
    let (added, default) = (described("a-1f2e3d"), described("a"));
    let tools = |cards: &[Card]| welcome(&[&fake("a")], &detected, cards).tools;

    let both = tools(&[added.clone(), default.clone()]);
    assert_eq!(both[0].card, Some(default));

    let only_added = tools(&[added]);
    assert!(only_added[0].found, "found through an added account");
    assert_eq!(only_added[0].card, None);
}
