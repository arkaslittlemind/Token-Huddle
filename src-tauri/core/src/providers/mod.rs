//! The provider registry. **Adding an agent means one new module here and one
//! line in [`PROVIDERS`].** Nothing else in the core crate or the shell names a
//! provider. Ported from src/main/providers/index.js.
//!
//! To add one (`claude.rs` is the full example):
//!
//! 1. Create `providers/<id>.rs` with a unit struct and implement [`Provider`]
//!    for it. Implement [`Provider::connection`] only for a tool that hands its
//!    data over after the user connects it.
//! 2. Declare the module below and add the struct to [`PROVIDERS`]. The order
//!    of the list is the order in which new cards appear.
//! 3. Add the tool's mark to `src/renderer/agent-marks.js`; `npm test` checks
//!    that every provider has one.
//! 4. Add tests in `core/tests/<id>.rs`. `core/tests/instances.rs` checks
//!    every registered provider against the contract.
//!
//! [`Provider::read`] returns a Reading as JSON, with the fields the widget
//! draws:
//!
//! | Field | Meaning |
//! | --- | --- |
//! | `state` | see [`State`] |
//! | `source` | `live` (from the vendor just now), `local` (from the tool's own files) or `estimated` (computed here) |
//! | `via` | where the numbers come from, in words |
//! | `plan` | optional plan name, e.g. `Pro` |
//! | `updatedAt` | time of the data |
//! | `windows` | list of [`util::Window`] |
//! | `quotaUpdatedAt`, `quotaState` | optional separate age and state of `windows`, for mixed Claude readings |
//! | `stats` | optional list of [`Stat`] |
//! | `spark` | optional list of numbers for a small bar chart |
//! | `message` | optional one-line note or error |
//!
//! Times are ms since the Unix epoch. Providers do not need to be careful about
//! the shape: `instances::normalize` repairs every reading before it reaches
//! the widget.

use std::{any::Any, path::Path};

use serde::Serialize;
use serde_json::{Map, Value};

pub mod claude;
mod claude_sessions;
mod claude_settings;
pub mod codex;
pub mod opencode;
pub mod util;

pub static PROVIDERS: &[&dyn Provider] =
    &[&claude::Claude, &codex::Codex, &opencode::OpenCode::LOCAL];

/// What belongs to one account of a provider (for example `home`, a config
/// folder that is not the default), so one provider can back several cards.
pub type Options = Map<String, Value>;

/// One supported tool.
pub trait Provider: Send + Sync {
    /// Unique, lowercase `[a-z0-9-]`; saved in the user's settings.
    fn id(&self) -> &str;
    /// Shown on the card.
    fn name(&self) -> &str;
    /// Colour of the card, `#rrggbb`.
    fn accent(&self) -> &str;
    /// One sentence on where the numbers come from; shown in the first-run welcome.
    fn about(&self) -> &str;
    /// Is this tool on the machine? Runs on every refresh, so keep it cheap.
    fn detect(&self, options: &Options) -> bool;
    /// The current usage. An expected failure (missing tool or file) is a
    /// Reading with `state` `missing` or `error` and a message with the next
    /// step. An `Err` becomes an error card with that text.
    ///
    /// This runs on its own thread and may block, without any app lock held.
    fn read(&self, context: &Context, cache: &mut Cache) -> Result<Value, String>;
    /// Only for a tool that hands data over once the user connects it.
    fn connection(&self) -> Option<&dyn Connection> {
        None
    }
}

/// The link to a tool's own settings. An error is the text to show to the user.
pub trait Connection {
    fn status(&self, account: &Account) -> ConnectionStatus;
    /// What `connect` will do, to show to the user before they agree.
    fn plan(&self, account: &Account) -> Plan;
    fn connect(&self, account: &Account) -> Result<(), String>;
    /// Removes only what `connect` added, and what the tool has handed over.
    fn disconnect(&self, account: &Account) -> Result<(), String>;
    /// For a user whose own settings are in the way: changes nothing of the
    /// tool's, and returns what the user can add to them.
    fn link(&self, _account: &Account) -> Result<Link, String> {
        Err("This card has nothing to link".into())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The settings file of the tool.
    pub file: String,
    /// The settings that are added to it, as JSON with an indent of 2.
    pub adds: String,
    /// Where a copy of the current file is kept.
    pub backup: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// Goes in front of the user's own command.
    pub prefix: String,
    /// The settings file with that command.
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConnectionStatus {
    /// `connected`, `linked`, `disconnected`, `conflict`, `unsupported` or `error`.
    pub state: &'static str,
    /// What to tell the user about it; may be empty.
    pub detail: String,
}

/// One card's account of a provider.
#[derive(Debug, Clone, Copy)]
pub struct Account<'a> {
    pub options: &'a Options,
    /// The card's key; safe in a file name.
    pub key: &'a str,
    /// Where Token Huddle keeps what the tools hand it.
    pub data_dir: &'a Path,
    /// As in `std::env::consts::OS`.
    pub platform: &'a str,
}

/// What one read gets.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub account: Account<'a>,
    /// Make no network calls, and start no program that does.
    pub local_only: bool,
    /// The user pressed refresh: shorten any cache.
    pub force: bool,
    pub now: i64,
}

/// What a provider keeps for one account between reads, such as its last good
/// reading and fetch times. State goes here and never in a `static`, so
/// accounts do not share it. Each provider defines one type of its own for it.
#[derive(Default)]
pub struct Cache(Option<Box<dyn Any + Send>>);

impl Cache {
    /// This account's state; the default value on the first read.
    pub fn state<T: Any + Send + Default>(&mut self) -> &mut T {
        if !self.0.as_ref().is_some_and(|state| state.is::<T>()) {
            self.0 = Some(Box::new(T::default()));
        }
        self.0
            .as_mut()
            .and_then(|state| state.downcast_mut())
            .expect("the cache holds a T")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Ok,
    /// Numbers that may be out of date.
    Stale,
    Error,
    /// No data yet; the message says what to do.
    Missing,
}

/// A labelled total on the card.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stat {
    pub label: &'static str,
    pub value: String,
}
