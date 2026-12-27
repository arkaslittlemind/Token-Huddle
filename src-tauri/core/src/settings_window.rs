//! The settings window: what it shows, and what each of its controls changes
//! in the settings. Ported from the `settings:*` handlers in src/main/main.js.
//!
//! The arguments come from the page as they are, so they can have any type;
//! a wrong one has the same effect or error as in Electron.

use std::{collections::BTreeMap, path::Path};

use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    alerts,
    instances::{self, Description, Instance, Welcome},
    js,
    providers::Provider,
    settings::Settings,
};

type Providers<'a> = &'a [&'a dyn Provider];

// ------------------------------------------------------------------- state

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct State {
    #[serde(flatten)]
    pub description: Description,
    pub theme: &'static str,
    pub thresholds: Vec<u8>,
    pub updates: Updates,
    /// Only during the first run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub welcome: Option<Welcome>,
}

/// The Updates section. Update checks come with #28; until then this is what
/// Electron shows when it runs from the source, where it does not check either.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Updates {
    pub version: String,
    pub enabled: bool,
    pub checking: bool,
    pub can_check: bool,
    pub label: Option<String>,
    pub clickable: bool,
    pub status: String,
    pub action: Option<String>,
}

/// What the state is made of.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub settings: &'a Settings,
    /// From the last `instances::discover`.
    pub detected: &'a BTreeMap<String, bool>,
    pub data_dir: &'a Path,
    pub providers: Providers<'a>,
    /// `dark` or `light`.
    pub theme: &'static str,
    /// The version of the app.
    pub version: &'a str,
}

/// Everything the settings window draws. Reads files, so call it without a lock.
pub fn state(view: &View) -> State {
    let View {
        settings,
        providers,
        ..
    } = *view;
    let cards = instances::sanitize(&settings.instances(), providers);
    let description = instances::describe(&cards, view.data_dir, providers);
    let welcome = (!settings.onboarded)
        .then(|| instances::welcome(providers, view.detected, &description.cards));
    State {
        description,
        theme: view.theme,
        thresholds: alerts::sanitize_thresholds(
            settings.other.get("thresholds").unwrap_or(&Value::Null),
        ),
        updates: Updates {
            version: view.version.into(),
            enabled: settings.check_updates,
            checking: false,
            can_check: false,
            label: None,
            clickable: false,
            status: "Updates are checked only in the installed and portable app.".into(),
            action: None,
        },
        welcome,
    }
}

// ----------------------------------------------------------------- changes

/// The error to show; then nothing has changed.
pub type Changed = Result<(), &'static str>;

fn edit(
    settings: &mut Settings,
    providers: Providers,
    change: impl FnOnce(&mut Vec<Instance>) -> Changed,
) -> Changed {
    let saved = settings.instances();
    let mut cards = instances::sanitize(&saved, providers);
    change(&mut cards)?;
    settings.set_instances(instances::to_saved(&saved, &cards, providers));
    Ok(())
}

fn find<'a>(cards: &'a mut [Instance], key: &Value) -> Option<&'a mut Instance> {
    cards.iter_mut().find(|card| *key == card.key)
}

pub fn set_enabled(
    settings: &mut Settings,
    providers: Providers,
    key: &Value,
    on: &Value,
) -> Changed {
    edit(settings, providers, |cards| {
        if let Some(card) = find(cards, key) {
            card.enabled = js::truthy(on);
        }
        Ok(())
    })
}

pub fn set_alerts(
    settings: &mut Settings,
    providers: Providers,
    key: &Value,
    on: &Value,
) -> Changed {
    edit(settings, providers, |cards| {
        find(cards, key).ok_or("Unknown card")?.alerts = js::truthy(on);
        Ok(())
    })
}

pub fn set_thresholds(settings: &mut Settings, values: &Value) -> Changed {
    let levels = alerts::parse_thresholds(values)?;
    settings.other.insert("thresholds".into(), json!(levels));
    Ok(())
}

/// One place up when `direction` is below zero, otherwise one place down.
pub fn move_card(
    settings: &mut Settings,
    providers: Providers,
    key: &Value,
    direction: &Value,
) -> Changed {
    let number = js::trim(&js::text(direction)).parse::<f64>();
    let step = if number.is_ok_and(|n| n < 0.0) { -1 } else { 1 };
    edit(settings, providers, |cards| {
        *cards = instances::move_card(cards, key.as_str().unwrap_or_default(), step);
        Ok(())
    })
}

/// Only an added account goes; see `instances::remove_account`.
pub fn remove(settings: &mut Settings, providers: Providers, key: &Value) -> Changed {
    edit(settings, providers, |cards| {
        *cards = instances::remove_account(cards, key.as_str().unwrap_or_default());
        Ok(())
    })
}

/// The saved list with another account, `{ provider, label, home }`, for
/// [`Settings::set_instances`]. Looks into the folder, so call it without a lock.
pub fn add(settings: &Settings, providers: Providers, account: &Value) -> Result<Value, String> {
    let field = |name: &str| Some(&account[name]).filter(|value| js::truthy(value));
    let label = field("label").map(js::text).unwrap_or_default();
    let home = match field("home") {
        None => "",
        Some(Value::String(home)) => home,
        // Not a path at all: no tool finds its data there.
        Some(_) => "\0",
    };
    let saved = settings.instances();
    let cards = instances::add_account(
        &instances::sanitize(&saved, providers),
        account["provider"].as_str().unwrap_or_default(),
        js::trim(&label),
        home,
        providers,
    )?;
    Ok(instances::to_saved(&saved, &cards, providers))
}
