//! In-app updates: the state of an update and what the tray and Settings say
//! about it. Ported from src/main/updates.js; the shell feeds it what the
//! updater reports.
//!
//! A version comes from the network (latest.json), so it is checked before it
//! is kept, shown or put in a link.

use std::time::Duration;

use serde::Serialize;

const RELEASES: &str = "https://github.com/arkaslittlemind/token-huddle/releases/tag/v";

/// The first check waits until start-up is over; then one every 6 hours.
pub const CHECK_DELAY: Duration = Duration::from_secs(30);
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// `1.2.3` or `1.2.3-rc.1`, at most 64 characters.
pub fn is_valid_version(text: &str) -> bool {
    let (numbers, suffix) = match text.split_once('-') {
        Some((numbers, suffix)) => (numbers, Some(suffix)),
        None => (text, None),
    };
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    text.len() <= 64
        && numbers.split('.').count() == 3
        && numbers.split('.').all(is_number)
        && suffix.is_none_or(|suffix| {
            suffix.starts_with(|c: char| c.is_ascii_alphanumeric())
                && (suffix.bytes()).all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        })
}

/// The release page of a version, when the version is valid.
pub fn release_url(version: &str) -> Option<String> {
    is_valid_version(version).then(|| format!("{RELEASES}{version}"))
}

/// How this copy of the app runs, and the user's switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// The installed or the portable app, not one that runs from the source.
    pub packaged: bool,
    pub portable: bool,
    pub demo: bool,
    /// "Automatically check for updates".
    pub enabled: bool,
}

/// `manual`: the user asked for this check.
pub fn should_check(options: Options, manual: bool) -> bool {
    options.packaged && (options.enabled || manual) && !options.demo
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Checking { manual: bool },
    NotAvailable,
    Available { version: String },
    InstallClicked,
    Progress { percent: f64 },
    Downloaded,
    Error,
    Disabled,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Status {
    #[default]
    Idle,
    Checking,
    None,
    Available(String),
    Downloading(String, u8),
    Ready(String),
    CheckFailed,
    /// The user started this install, so its failure is told, with a retry.
    InstallFailed(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    status: Status,
    /// The last check was one the user asked for.
    manual: bool,
}

impl State {
    /// An install the user started is under way; checks and the switch leave it alone.
    pub fn is_busy(&self) -> bool {
        matches!(self.status, Status::Downloading(..) | Status::Ready(_))
    }

    pub fn is_checking(&self) -> bool {
        self.status == Status::Checking
    }

    /// The version that is offered or being installed.
    pub fn version(&self) -> Option<&str> {
        match &self.status {
            Status::Available(version)
            | Status::Downloading(version, _)
            | Status::Ready(version)
            | Status::InstallFailed(version) => Some(version),
            _ => None,
        }
    }

    /// The next state. Events that do not fit the current state leave it
    /// unchanged, and a background check never interrupts an install the user
    /// started.
    #[must_use]
    pub fn reduce(&self, event: &Event) -> Self {
        let status = match (event, &self.status) {
            (Event::Checking { manual }, _) if !self.is_busy() => {
                return Self {
                    status: Status::Checking,
                    manual: *manual,
                };
            }
            (Event::Disabled, _) if !self.is_busy() => return Self::default(),
            (Event::NotAvailable, _) if !self.is_busy() => Status::None,
            (Event::Available { version }, _) if !self.is_busy() => {
                if is_valid_version(version) {
                    Status::Available(version.clone())
                } else {
                    Status::CheckFailed
                }
            }
            (
                Event::InstallClicked,
                Status::Available(version) | Status::InstallFailed(version),
            ) => Status::Downloading(version.clone(), 0),
            (Event::Progress { percent }, Status::Downloading(version, _)) => {
                let percent = if percent.is_finite() { *percent } else { 0.0 };
                Status::Downloading(version.clone(), percent.clamp(0.0, 100.0).round() as u8)
            }
            (Event::Downloaded, Status::Downloading(version, _)) => Status::Ready(version.clone()),
            (Event::Error, Status::Downloading(version, _) | Status::Ready(version)) => {
                Status::InstallFailed(version.clone())
            }
            // A second report of the same failure keeps the retry offer.
            (Event::Error, status) if !matches!(status, Status::InstallFailed(_)) => {
                Status::CheckFailed
            }
            _ => return self.clone(),
        };
        Self {
            status,
            manual: self.manual,
        }
    }
}

/// What a click on the offer does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Install,
    OpenRelease,
}

/// What to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    /// The tray item, if there is one.
    pub label: Option<String>,
    pub clickable: bool,
    /// The line in Settings.
    pub status: String,
    pub action: Option<Action>,
}

pub fn present(state: &State, options: Options) -> View {
    let quiet = |status: &str| View {
        label: None,
        clickable: false,
        status: status.into(),
        action: None,
    };
    let busy = |label: String, status: String| View {
        label: Some(label),
        ..quiet(&status)
    };
    let offer = |version: &str, status: &str| {
        let (label, action) = if options.portable {
            ("Download", Action::OpenRelease)
        } else {
            ("Install update", Action::Install)
        };
        View {
            label: Some(format!("{label} {version}")),
            clickable: true,
            status: status.into(),
            action: Some(action),
        }
    };
    if !options.packaged {
        return quiet("Updates are checked only in the installed and portable app.");
    }
    if !options.enabled && !state.manual && !state.is_busy() {
        return quiet("Update checks are off.");
    }
    match &state.status {
        Status::Idle => quiet(""),
        Status::Checking => quiet("Checking for updates."),
        Status::None => quiet("Token Huddle is up to date."),
        Status::Available(version) => {
            let how = if options.portable {
                " The portable app cannot update itself: download the new version."
            } else {
                ""
            };
            offer(version, &format!("Version {version} is available.{how}"))
        }
        // The tray shows the percentage; the announced Settings line changes once.
        Status::Downloading(version, percent) => busy(
            format!("Downloading update {version} ({percent}%)"),
            format!("Downloading version {version}."),
        ),
        Status::Ready(version) => busy(
            format!("Restarting to install {version}"),
            format!("Restarting to install version {version}."),
        ),
        Status::InstallFailed(version) => offer(
            version,
            "Update failed. Try again from the tray or Settings.",
        ),
        // A failed background check stays quiet: until the first release every check fails.
        Status::CheckFailed if state.manual => quiet("Could not check for updates. Try again."),
        Status::CheckFailed => quiet(""),
    }
}
