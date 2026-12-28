//! The settings window: what it shows, and what each of its controls changes
//! in the settings. Ported from the `settings:*` handlers in src/main/main.js.
//!
//! The arguments come from the page as they are, so they can have any type;
//! a wrong one has the same effect or error as in Electron.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    alerts,
    instances::{self, Description, Instance, Welcome},
    js,
    providers::{Account, Connection, Link, Provider},
    settings::Settings,
    updates,
};

type Providers<'a> = &'a [&'a dyn Provider];

// -------------------------------------------------------------------- size

/// The window's width and height in DIPs. As in Electron they include the
/// frame, whose size in DIPs is another one at each scaling.
pub const SIZE: (i32, i32) = (480, 700);
/// The smallest size that the user can give it.
pub const MIN_SIZE: (i32, i32) = (400, 420);

/// A size in the pixels of a screen with `dpi`; 96 is 100 %.
pub fn pixels((width, height): (i32, i32), dpi: u32) -> (i32, i32) {
    let scaled = |dips: i32| (f64::from(dips) * f64::from(dpi) / 96.0).round() as i32;
    (scaled(width), scaled(height))
}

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

/// The Updates section.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Updates {
    pub version: String,
    pub enabled: bool,
    pub checking: bool,
    pub can_check: bool,
    #[serde(flatten)]
    pub view: updates::View,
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
    pub update: &'a updates::State,
    pub options: updates::Options,
}

/// Everything the settings window draws. Reads files, so call it without a lock.
pub fn state(view: &View) -> State {
    let View {
        settings,
        providers,
        update,
        options,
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
            enabled: options.enabled,
            checking: update.is_checking(),
            can_check: updates::should_check(options, true)
                && !update.is_checking()
                && !update.is_busy(),
            view: updates::present(update, options),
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

// -------------------------------------------------------------- connection

/// A card of a tool that the user can connect. What it does reads and writes
/// files, so call it without a lock.
pub struct Bridge<'a> {
    card: Instance,
    provider: &'a dyn Provider,
    connection: &'a dyn Connection,
    data_dir: PathBuf,
}

/// What the user agrees to before Connect changes another tool's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Consent {
    pub title: &'static str,
    pub message: String,
    pub detail: String,
}

/// The longest word that stays on one line of the consent dialog. It fits there
/// in capitals too (app/src/consent.rs sets the width), and it is enough for
/// the backup in a user's default folder.
const LONGEST_WORD: usize = 72;

/// Windows' dialog shortens a word that is longer than its line, so a long path
/// gets line breaks: after a folder, or inside a name that is too long itself.
fn break_long_word(word: &str) -> String {
    let mut lines = String::new();
    let mut rest = word;
    while let Some((end, _)) = rest.trim_end().char_indices().nth(LONGEST_WORD) {
        let folder = rest[..end].rfind(['\\', '/']).map(|at| at + 1);
        let (line, after) = rest.split_at(folder.unwrap_or(end));
        lines.push_str(line);
        lines.push('\n');
        rest = after;
    }
    lines + rest
}

/// The card with this key; see `bridgeContext` in main.js.
pub fn bridge<'a>(
    settings: &Settings,
    providers: &[&'a dyn Provider],
    data_dir: &Path,
    key: &Value,
) -> Result<Bridge<'a>, &'static str> {
    let mut cards = instances::sanitize(&settings.instances(), providers);
    let card = find(&mut cards, key).cloned();
    let found = card.and_then(|card| {
        let provider = providers
            .iter()
            .copied()
            .find(|p| p.id() == card.provider)?;
        Some(Bridge {
            card,
            provider,
            connection: provider.connection()?,
            data_dir: data_dir.into(),
        })
    });
    found.ok_or("This card has nothing to connect")
}

impl Bridge<'_> {
    fn account(&self) -> Account<'_> {
        instances::account(&self.card, &self.data_dir)
    }

    /// For an account that the user added, not the tool's own card.
    pub fn is_added_account(&self) -> bool {
        self.card.key != self.card.provider
    }

    /// Whether both change the same files in the same way.
    pub fn same_account(&self, other: &Bridge) -> bool {
        self.card.key == other.card.key
            && self.card.provider == other.card.provider
            && self.card.options == other.card.options
    }

    /// The change in full, because it is made in another program's settings.
    pub fn consent(&self) -> Consent {
        let name = self.provider.name();
        let plan = self.connection.plan(&self.account());
        Consent {
            title: "Token Huddle",
            message: format!("Connect {name}?"),
            detail: [
                &format!("Token Huddle will add a status line to {name}'s own settings file:"),
                &plan.file,
                "",
                &plan.adds,
                "",
                &format!("After each response, {name} runs that script. It saves your session and weekly usage percentages to a file for the widget. It reads nothing else and sends nothing anywhere."),
                "",
                "A copy of your current settings is kept at:",
                &plan.backup,
                "",
                "Disconnect undoes this.",
            ]
            .join("\n")
            .split_inclusive([' ', '\n'])
            .map(break_long_word)
            .collect(),
        }
    }

    pub fn connect(&self) -> Result<(), String> {
        self.connection.connect(&self.account())
    }

    pub fn disconnect(&self) -> Result<(), String> {
        self.connection.disconnect(&self.account())
    }

    /// The prefix is escaped, because the user pastes it inside a JSON string.
    pub fn link(&self) -> Result<Link, String> {
        let link = self.connection.link(&self.account())?;
        let quoted = Value::from(link.prefix).to_string();
        Ok(Link {
            prefix: quoted[1..quoted.len() - 1].into(),
            ..link
        })
    }
}
