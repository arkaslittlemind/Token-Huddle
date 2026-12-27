//! Instances: the user's own list of cards. Ported from src/main/instances.js.
//!
//! An instance is one account of one provider. The list is saved in settings
//! and its order is the order of the cards. The first card of a provider has
//! `key` equal to the provider id and uses the tool's default folder; further
//! accounts get their own key and an `options.home`.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    hash::{BuildHasher, RandomState},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    thread,
};

use serde::Serialize;
use serde_json::{Value, json};

use crate::providers::{
    Account, Cache, ConnectionStatus, Context, Options, Provider,
    util::{clamp_percent, number},
};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Instance {
    pub key: String,
    /// The provider's id.
    pub provider: String,
    pub label: Option<String>,
    pub enabled: bool,
    pub alerts: bool,
    pub options: Options,
}

impl Instance {
    fn default_card(provider: &dyn Provider) -> Self {
        Self {
            key: provider.id().into(),
            provider: provider.id().into(),
            label: None,
            enabled: true,
            alerts: true,
            options: Options::new(),
        }
    }

    fn home(&self) -> &str {
        self.options
            .get("home")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

fn lookup<'a>(providers: &[&'a dyn Provider], id: &str) -> Option<&'a dyn Provider> {
    providers.iter().copied().find(|p| p.id() == id)
}

fn display_name(provider: &dyn Provider, instance: &Instance) -> String {
    match &instance.label {
        Some(label) if !label.is_empty() => format!("{} · {label}", provider.name()),
        _ => provider.name().into(),
    }
}

/// Card keys become file names.
fn is_safe_key(key: &str) -> bool {
    key.len() <= 41
        && key.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

// ---------------------------------------------------------------- the list

/// The saved cards this build can show, in the user's order. Entries that no
/// longer make sense are left out.
pub fn sanitize(saved: &Value, providers: &[&dyn Provider]) -> Vec<Instance> {
    let mut keys = HashSet::new();
    let mut instances = Vec::new();
    for item in saved.as_array().into_iter().flatten() {
        let Some(provider) = item["provider"]
            .as_str()
            .and_then(|id| lookup(providers, id))
        else {
            continue;
        };
        let key = item["key"].as_str().filter(|key| is_safe_key(key));
        let key = key.unwrap_or(provider.id()).to_owned();
        if !keys.insert(key.clone()) {
            continue;
        }
        let label = item["label"].as_str().filter(|label| !label.is_empty());
        instances.push(Instance {
            key,
            provider: provider.id().into(),
            label: label.map(Into::into),
            enabled: item["enabled"] != false,
            alerts: item["alerts"] != false,
            options: item["options"].as_object().cloned().unwrap_or_default(),
        });
    }
    instances
}

/// The list as it goes back into the settings file. Entries of providers that
/// this build does not know stay where they were, so neither a provider that
/// is not ported yet nor one from a newer version loses its card.
pub fn to_saved(saved: &Value, instances: &[Instance], providers: &[&dyn Provider]) -> Value {
    let mut cards = instances.iter().map(|instance| json!(instance));
    let mut list = Vec::new();
    for item in saved.as_array().into_iter().flatten() {
        match item["provider"].as_str() {
            Some(id) if lookup(providers, id).is_none() => list.push(item.clone()),
            _ => list.extend(cards.next()),
        }
    }
    list.extend(cards);
    Value::Array(list)
}

pub struct Found {
    pub instances: Vec<Instance>,
    /// Which tools are on this machine, by provider id (for the first-run welcome).
    pub detected: BTreeMap<String, bool>,
}

/// Brings the saved list up to date with this machine: every provider that has
/// no card yet is probed, and gets a default card if its tool is found.
pub fn discover(saved: &Value, providers: &[&dyn Provider]) -> Found {
    let mut instances = sanitize(saved, providers);
    let mut detected = BTreeMap::new();
    for provider in providers {
        let has_card = instances.iter().any(|i| i.provider == provider.id());
        // A probe that panics must not stop the refresh.
        let probe = || catch_unwind(AssertUnwindSafe(|| provider.detect(&Options::new())));
        let found = has_card || probe().unwrap_or(false);
        if found && !has_card {
            instances.push(Instance::default_card(*provider));
        }
        detected.insert(provider.id().to_owned(), found);
    }
    Found {
        instances,
        detected,
    }
}

/// Adds another account of a provider, kept in its own folder. The folder is
/// checked first: nothing changes unless the provider finds its data there.
pub fn add_account(
    instances: &[Instance],
    provider: &str,
    label: &str,
    home: &str,
    providers: &[&dyn Provider],
) -> Result<Vec<Instance>, String> {
    let provider = lookup(providers, provider).ok_or("Unknown provider")?;
    let label: String = label.trim().chars().take(30).collect();
    if label.is_empty() {
        return Err("Give this account a name".into());
    }
    if home.is_empty() {
        return Err("Choose the folder this account keeps its data in".into());
    }
    if instances
        .iter()
        .any(|i| i.provider == provider.id() && i.home() == home)
    {
        return Err("That folder is already on the list".into());
    }
    let options = Options::from_iter([("home".to_owned(), json!(home))]);
    if !provider.detect(&options) {
        return Err(format!("No {} data found in that folder", provider.name()));
    }
    // Each RandomState has new random keys, which is random enough for a card key.
    let random = RandomState::new().hash_one(home) & 0xff_ffff;
    let mut instances = instances.to_vec();
    instances.push(Instance {
        key: format!("{}-{random:06x}", provider.id()),
        label: Some(label),
        options,
        ..Instance::default_card(provider)
    });
    Ok(instances)
}

/// Only added accounts can be removed; a default card would just be found again.
pub fn remove_account(instances: &[Instance], key: &str) -> Vec<Instance> {
    let stays = |i: &&Instance| i.key != key || i.key == i.provider;
    instances.iter().filter(stays).cloned().collect()
}

/// Moves a card one place up (a negative direction) or down.
pub fn move_card(instances: &[Instance], key: &str, direction: i32) -> Vec<Instance> {
    let mut instances = instances.to_vec();
    if let Some(from) = instances.iter().position(|i| i.key == key) {
        let to = if direction < 0 {
            from.checked_sub(1)
        } else {
            Some(from + 1).filter(|to| *to < instances.len())
        };
        if let Some(to) = to {
            instances.swap(from, to);
        }
    }
    instances
}

// ---------------------------------------------------------------- readings

/// The text of a field; empty when it is unset, as JavaScript's `||` sees it.
fn text(value: &Value) -> String {
    match value {
        Value::Null | Value::Bool(false) => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(n) if n.as_f64() == Some(0.0) => String::new(),
        value => text_of_any(value).unwrap_or_default(),
    }
}

/// The same for a field in which 0 and false are values too.
fn text_of_any(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Number(_) => Some(number_or_null(value).to_string()),
        value => Some(value.to_string()),
    }
}

fn number_or_null(value: &Value) -> Value {
    value.as_f64().map_or(Value::Null, number)
}

fn one_of(value: &Value, allowed: &[&str]) -> Value {
    if value.as_str().is_some_and(|text| allowed.contains(&text)) {
        value.clone()
    } else {
        Value::Null
    }
}

const STATES: [&str; 4] = ["ok", "stale", "error", "missing"];
const SOURCES: [&str; 3] = ["live", "local", "estimated"];

/// Makes any provider output safe for the widget to draw.
pub fn normalize(reading: &Value, provider: &dyn Provider, instance: &Instance) -> Value {
    let nothing = json!({ "state": "error", "message": "Provider returned nothing" });
    let r = if reading.is_object() {
        reading
    } else {
        &nothing
    };
    let list = |name: &str| r[name].as_array().into_iter().flatten();

    let windows: Vec<Value> = list("windows")
        .filter_map(|w| Some((w, w["usedPercent"].as_f64()?)))
        .enumerate()
        .map(|(index, (w, used))| {
            let label = Some(text(&w["label"])).filter(|label| !label.is_empty());
            json!({
                "id": text_of_any(&w["id"]).unwrap_or_else(|| index.to_string()),
                "label": label.as_deref().unwrap_or("Usage"),
                "short": text(&w["short"]),
                "windowMs": number_or_null(&w["windowMs"]),
                "usedPercent": number(clamp_percent(used)),
                "resetsAt": number_or_null(&w["resetsAt"]),
                "rolledOver": !text(&w["rolledOver"]).is_empty(),
            })
        })
        .collect();
    let stats: Vec<Value> = list("stats")
        .filter_map(|s| {
            let (label, value) = (text_of_any(&s["label"])?, text_of_any(&s["value"])?);
            Some(json!({ "label": label, "value": value }))
        })
        .collect();
    let spark: Vec<Value> = list("spark")
        .map(|n| number(n.as_f64().unwrap_or(0.0).max(0.0)))
        .collect();
    let state = Some(one_of(&r["state"], &STATES)).filter(|state| !state.is_null());

    json!({
        "key": instance.key,
        "id": provider.id(),
        "name": display_name(provider, instance),
        "accent": provider.accent(),
        "state": state.unwrap_or_else(|| json!("error")),
        "source": one_of(&r["source"], &SOURCES),
        "via": text(&r["via"]),
        "plan": text(&r["plan"]),
        "updatedAt": number_or_null(&r["updatedAt"]),
        "quotaUpdatedAt": number_or_null(&r["quotaUpdatedAt"]),
        "quotaState": one_of(&r["quotaState"], &STATES),
        "message": text(&r["message"]),
        "windows": windows,
        "stats": stats,
        "spark": spark,
    })
}

/// One [`Cache`] per card key, kept for the life of the process.
#[derive(Default)]
pub struct Caches(HashMap<String, Cache>);

/// What is the same for every card in one refresh.
#[derive(Debug, Clone, Copy)]
pub struct Pass<'a> {
    pub data_dir: &'a Path,
    pub local_only: bool,
    /// The user pressed refresh.
    pub force: bool,
    pub now: i64,
}

/// Reads every enabled card, side by side. One failing never takes the others down.
pub fn collect(
    instances: &[Instance],
    providers: &[&dyn Provider],
    caches: &mut Caches,
    pass: &Pass,
) -> Vec<Value> {
    let mut cards: Vec<(&Instance, &dyn Provider, Cache)> = instances
        .iter()
        .filter(|instance| instance.enabled)
        .filter_map(|instance| {
            let provider = lookup(providers, &instance.provider)?;
            let cache = caches.0.remove(&instance.key).unwrap_or_default();
            Some((instance, provider, cache))
        })
        .collect();

    let readings: Vec<Value> = thread::scope(|scope| {
        let reads: Vec<_> = cards
            .iter_mut()
            .map(|(instance, provider, cache)| {
                let context = Context {
                    account: account(instance, pass.data_dir),
                    local_only: pass.local_only,
                    force: pass.force,
                    now: pass.now,
                };
                scope.spawn(move || provider.read(&context, cache))
            })
            .collect();
        reads
            .into_iter()
            .map(|read| match read.join() {
                Ok(Ok(reading)) => reading,
                Ok(Err(message)) => json!({ "state": "error", "message": message }),
                // The provider panicked; `normalize` says so.
                Err(_) => Value::Null,
            })
            .collect()
    });

    cards
        .into_iter()
        .zip(readings)
        .map(|((instance, provider, cache), reading)| {
            caches.0.insert(instance.key.clone(), cache);
            normalize(&reading, provider, instance)
        })
        .collect()
}

pub(crate) fn account<'a>(instance: &'a Instance, data_dir: &'a Path) -> Account<'a> {
    Account {
        options: &instance.options,
        key: &instance.key,
        data_dir,
        platform: std::env::consts::OS,
    }
}

// ---------------------------------------------------- for the settings window

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub key: String,
    pub provider: String,
    pub name: String,
    pub accent: String,
    pub enabled: bool,
    pub alerts: bool,
    pub removable: bool,
    pub home: String,
    pub connection: Option<ConnectionStatus>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProviderName {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Description {
    pub cards: Vec<Card>,
    pub providers: Vec<ProviderName>,
}

/// Everything the settings window needs to draw the list. Reads files.
pub fn describe(
    instances: &[Instance],
    data_dir: &Path,
    providers: &[&dyn Provider],
) -> Description {
    let card = |instance: &Instance| {
        let provider = lookup(providers, &instance.provider)?;
        Some(Card {
            key: instance.key.clone(),
            provider: provider.id().into(),
            name: display_name(provider, instance),
            accent: provider.accent().into(),
            enabled: instance.enabled,
            alerts: instance.alerts,
            removable: instance.key != instance.provider,
            home: instance.home().into(),
            connection: provider
                .connection()
                .map(|connection| connection.status(&account(instance, data_dir))),
        })
    };
    let name = |provider: &&dyn Provider| ProviderName {
        id: provider.id().into(),
        name: provider.name().into(),
    };
    Description {
        cards: instances.iter().filter_map(card).collect(),
        providers: providers.iter().map(name).collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub accent: String,
    pub found: bool,
    pub about: String,
    /// The tool's default card, for its connection.
    pub card: Option<Card>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Welcome {
    pub tools: Vec<Tool>,
}

/// The first-run summary: every supported tool, found or not, with where its
/// numbers come from. `detected` comes from [`discover`], `cards` from [`describe`].
pub fn welcome(
    providers: &[&dyn Provider],
    detected: &BTreeMap<String, bool>,
    cards: &[Card],
) -> Welcome {
    let tool = |provider: &&dyn Provider| Tool {
        id: provider.id().into(),
        name: provider.name().into(),
        accent: provider.accent().into(),
        found: detected.get(provider.id()) == Some(&true),
        about: provider.about().into(),
        card: cards.iter().find(|card| card.key == provider.id()).cloned(),
    };
    Welcome {
        tools: providers.iter().map(tool).collect(),
    }
}
