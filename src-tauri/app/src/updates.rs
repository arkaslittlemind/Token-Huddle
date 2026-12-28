//! In-app updates: when to look for a new version, and what a click on the
//! offer does. The states and their texts are in `huddle_core::updates`.
//! Ported from the updates section of src/main/main.js.

use std::{
    sync::{
        Mutex, PoisonError,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use huddle_core::updates::{
    Action, CHECK_INTERVAL, Event, Options, View, present, release_url, should_check,
};
use tauri::{AppHandle, Manager, Runtime};

use crate::{Huddle, Shared, lock, push, settings_window};

/// Where the updates come from. Each call blocks, so never make one on the
/// main thread. The errors are not shown: the user sees only that it failed.
pub trait Updater: Send + Sync {
    /// The version of a newer release. Downloads nothing.
    fn check(&self) -> Result<Option<String>, String>;
    /// Downloads the installer of the `version` that the last check found and
    /// checks its signature. `progress` gets the percentage.
    fn download(&self, version: &str, progress: &dyn Fn(f64)) -> Result<Install, String>;
    /// Opens a page in the browser.
    fn open(&self, url: &str);
}

/// Starts the installer and ends this app, so it returns only when that fails.
pub type Install = Box<dyn FnOnce() -> Result<(), String>>;

/// Managed only by a packaged app: without it nothing is checked.
pub struct Package {
    /// The portable build cannot replace itself, so it links to the download.
    pub portable: bool,
    pub updater: Box<dyn Updater>,
}

/// The caller has locked `huddle` and can change it under the same lock.
pub(crate) fn options(package: Option<&Package>, huddle: &Huddle) -> Options {
    Options {
        packaged: package.is_some(),
        portable: package.is_some_and(|package| package.portable),
        demo: huddle.launch.demo,
        enabled: huddle.settings.check_updates,
    }
}

pub(crate) fn view<R: Runtime>(app: &AppHandle<R>) -> View {
    let package = app.try_state::<Package>();
    let state = app.state::<Shared>();
    let huddle = lock(&state);
    present(&huddle.update, options(package.as_deref(), &huddle))
}

fn set<R: Runtime>(app: &AppHandle<R>, event: &Event) {
    {
        let state = app.state::<Shared>();
        let mut huddle = lock(&state);
        let next = huddle.update.reduce(event);
        if next == huddle.update {
            return;
        }
        huddle.update = next;
    }
    // The menu is built when it opens, and the widget shows no updates.
    settings_window::push(app);
}

// ------------------------------------------------------------------ checks

/// The next checks. Dropping `running` ends the thread that waits for them.
pub(crate) struct Timer {
    every: Duration,
    running: Option<Sender<()>>,
}

impl Default for Timer {
    fn default() -> Self {
        Self {
            every: CHECK_INTERVAL,
            running: None,
        }
    }
}

/// Checks after `first`, then once every `every`, while the checks are on.
pub fn start<R: Runtime>(app: &AppHandle<R>, first: Duration, every: Duration) {
    let timer = app.state::<Mutex<Timer>>();
    timer.lock().unwrap_or_else(PoisonError::into_inner).every = every;
    schedule(app, first);
}

fn schedule<R: Runtime>(app: &AppHandle<R>, first: Duration) {
    let package = app.try_state::<Package>();
    let timer = app.state::<Mutex<Timer>>();
    let mut timer = timer.lock().unwrap_or_else(PoisonError::into_inner);
    timer.running = None;
    if !should_check(
        options(package.as_deref(), &lock(&app.state::<Shared>())),
        false,
    ) {
        return;
    }
    let (running, stopped) = mpsc::channel();
    timer.running = Some(running);
    let every = timer.every;
    let app = app.clone();
    thread::spawn(move || {
        // Both count from now, as with Electron's `setTimeout` and `setInterval`.
        let mut beat = Instant::now() + every;
        let mut wait = first;
        while stopped.recv_timeout(wait) == Err(RecvTimeoutError::Timeout) {
            check(&app, false);
            while beat <= Instant::now() {
                beat += every;
            }
            wait = beat.saturating_duration_since(Instant::now());
        }
    });
}

/// "Automatically check for updates" has changed and is saved. Turning it on
/// checks at once.
pub(crate) fn switched<R: Runtime>(app: &AppHandle<R>) {
    {
        let state = app.state::<Shared>();
        let mut huddle = lock(&state);
        if !huddle.settings.check_updates {
            huddle.update = huddle.update.reduce(&Event::Disabled);
        }
    }
    schedule(app, Duration::ZERO);
    push(app);
}

/// Looks for a new version, unless a check or an install is already running.
/// `manual`: the user asked for it. False when this app does not check at all.
pub(crate) fn check<R: Runtime>(app: &AppHandle<R>, manual: bool) -> bool {
    let package = app.try_state::<Package>();
    {
        let state = app.state::<Shared>();
        let mut huddle = lock(&state);
        if !should_check(options(package.as_deref(), &huddle), manual) {
            return false;
        }
        if huddle.update.is_checking() || huddle.update.is_busy() {
            return true;
        }
        huddle.update = huddle.update.reduce(&Event::Checking { manual });
    }
    settings_window::push(app);
    let app = app.clone();
    thread::spawn(move || {
        let event = match app.state::<Package>().updater.check() {
            Ok(Some(version)) => Event::Available { version },
            Ok(None) => Event::NotAvailable,
            Err(_) => Event::Error,
        };
        set(&app, &event);
    });
    true
}

// ------------------------------------------------------------------- offer

/// What the tray item and the button in Settings do: install, or open the
/// release page. False when there is nothing to do.
pub(crate) fn act<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(package) = app.try_state::<Package>() else {
        return false;
    };
    let (action, version) = {
        let state = app.state::<Shared>();
        let mut huddle = lock(&state);
        let action = present(&huddle.update, options(Some(&package), &huddle)).action;
        if action == Some(Action::Install) {
            // Under the same lock, so a second click finds the download running.
            huddle.update = huddle.update.reduce(&Event::InstallClicked);
        }
        (action, huddle.update.version().map(str::to_owned))
    };
    let app = app.clone();
    match (action, version) {
        (Some(Action::Install), Some(version)) => {
            settings_window::push(&app);
            thread::spawn(move || install(&app, &version));
            true
        }
        (Some(Action::OpenRelease), Some(version)) => {
            let Some(url) = release_url(&version) else {
                return false;
            };
            thread::spawn(move || app.state::<Package>().updater.open(&url));
            true
        }
        _ => false,
    }
}

fn install<R: Runtime>(app: &AppHandle<R>, version: &str) {
    let progress = |percent| set(app, &Event::Progress { percent });
    let package = app.state::<Package>();
    let installed = package
        .updater
        .download(version, &progress)
        .and_then(|install| {
            set(app, &Event::Downloaded);
            install()
        });
    if installed.is_err() {
        set(app, &Event::Error);
    }
}
