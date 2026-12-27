//! The refresh loop: find the tools, read every card, tell the widget. The
//! logic is in `huddle_core::instances`; this wires it to the app's state.
//! Ported from `refresh` in src/main/main.js.
//!
//! Reading can take seconds, so it runs off the main thread and without the
//! `Shared` lock, which is held only to copy values in and out.

use std::{
    sync::{Mutex, TryLockError},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use huddle_core::{
    alerts, demo,
    instances::{self, Caches, Pass},
    providers::{PROVIDERS, Provider},
};
use tauri::{AppHandle, Manager, Runtime};

use crate::{
    Shared, lock, push, settings_window,
    toasts::{self, Toaster},
};

pub const EVERY: Duration = Duration::from_secs(60);

/// The tools to read, and what they keep between reads.
pub struct Refresher {
    pub(crate) providers: Vec<&'static dyn Provider>,
    /// Locked for the whole of a refresh, so two never overlap.
    caches: Mutex<Caches>,
}

impl Refresher {
    pub fn new(providers: Vec<&'static dyn Provider>) -> Self {
        Self {
            providers,
            caches: Mutex::default(),
        }
    }
}

impl Default for Refresher {
    fn default() -> Self {
        Self::new(PROVIDERS.to_vec())
    }
}

/// Refreshes now, then once every `every`, on a thread of its own. On a first
/// run, the settings window opens with the welcome once the tools are detected.
pub fn start<R: Runtime>(app: &AppHandle<R>, every: Duration) {
    let app = app.clone();
    thread::spawn(move || {
        let mut next = Instant::now();
        refresh(&app, false);
        settings_window::open_on_first_run(&app);
        loop {
            // Like `setInterval`: a fixed beat. Beats missed during a refresh are dropped.
            while next <= Instant::now() {
                next += every;
            }
            thread::sleep(next.saturating_duration_since(Instant::now()));
            refresh(&app, false);
        }
    });
}

/// [`refresh`] on a thread of its own, for callers on the main thread.
pub fn spawn<R: Runtime>(app: &AppHandle<R>, force: bool) {
    let app = app.clone();
    thread::spawn(move || refresh(&app, force));
}

/// Reads every card and pushes the result. Does nothing while another refresh
/// runs. `force`: the user asked for it. Blocks until the cards are read, so
/// never call it on the main thread; use [`spawn`] there.
pub fn refresh<R: Runtime>(app: &AppHandle<R>, force: bool) {
    let refresher = app.state::<Refresher>();
    let mut caches = match refresher.caches.try_lock() {
        Ok(caches) => caches,
        Err(TryLockError::Poisoned(caches)) => caches.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    let providers = &refresher.providers;
    let state = app.state::<Shared>();

    let (launch, data_dir, saved) = {
        let huddle = lock(&state);
        (
            huddle.launch,
            huddle.data_dir(),
            huddle.settings.instances(),
        )
    };
    // Probing on every pass lets a newly installed tool show up without a restart.
    let found = instances::discover(&saved, providers);
    let cards = instances::to_saved(&saved, &found.instances, providers);
    let local_only = {
        let mut huddle = lock(&state);
        huddle.detected = found.detected;
        // A list that the user changed meanwhile wins; the next refresh looks again.
        if cards != saved && huddle.settings.instances() == saved {
            huddle.settings.set_instances(cards);
            huddle.save();
        }
        huddle.settings.local_only || launch.force_local
    };

    let now = now_ms();
    let readings = if launch.demo {
        demo::read(now)
    } else {
        let pass = Pass {
            data_dir: &data_dir,
            local_only,
            force,
            now,
        };
        instances::collect(&found.instances, providers, &mut caches, &pass)
    };
    let can_alert = !launch.demo && app.try_state::<Toaster>().is_some();
    let mut due = Vec::new();
    {
        let mut huddle = lock(&state);
        if can_alert {
            // Recorded before `caches` is free, so the next refresh never sends it again.
            let (alerts, changed) = alerts::update(&mut huddle.settings, providers, &readings, now);
            if changed {
                huddle.save();
            }
            due = alerts;
        }
        huddle.providers = readings;
        huddle.ready = true;
    }
    drop(caches);
    // Pushed from the main thread, as the commands do, so an older snapshot
    // never reaches the widget after a newer one.
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || push(&handle));
    toasts::show(app, due);
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[tauri::command]
pub(crate) async fn huddle_refresh<R: Runtime>(app: AppHandle<R>) {
    let _ = tauri::async_runtime::spawn_blocking(move || refresh(&app, true)).await;
}
