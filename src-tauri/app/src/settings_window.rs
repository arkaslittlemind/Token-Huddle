//! The settings window: opening it, the commands its page calls, and the state
//! that is pushed to it. What it shows and changes is in
//! `huddle_core::settings_window`.

use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
};

use huddle_core::{
    providers::Provider,
    settings::Settings,
    settings_window::{self as core, Bridge, Changed, State, View},
};
use serde::Serialize;
use serde_json::Value;
use tauri::{
    AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent, async_runtime::spawn_blocking, webview::PageLoadEvent, window::Color,
};

use crate::{
    Shared,
    clipboard::{self, Clipboard},
    consent::{self, ConsentDialog},
    folder_picker::{self, FolderPicker},
    lock, refresh, settings_frame, system_dark,
    updates::{self, Package},
    webview,
};

const SETTINGS: &str = "settings";

/// Makes the threads that open the window, those that push to it, and those
/// that change another tool's settings take turns.
#[derive(Default)]
pub(crate) struct Turns {
    opening: Mutex<()>,
    pushing: Mutex<()>,
    /// Taken before `Shared`, never while holding it.
    connecting: Mutex<()>,
}

fn window<R: Runtime>(app: &AppHandle<R>) -> Option<WebviewWindow<R>> {
    app.get_webview_window(SETTINGS)
}

// ------------------------------------------------------------------ window

/// Opens the window, or brings the open one to the front. On a thread of its
/// own: on Windows, building a window inside a synchronous command or an event
/// handler deadlocks (see `WebviewWindowBuilder::new`).
pub(crate) fn open<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    thread::spawn(move || {
        let turns = app.state::<Turns>();
        let _turn = turns.opening.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(window) = window(&app) {
            if window.is_minimized().unwrap_or(false) {
                let _ = window.unminimize();
            }
            let _ = window.set_focus();
        } else {
            let _ = create(&app);
        }
    });
}

/// After the first refresh: a first run starts with the welcome.
pub(crate) fn open_on_first_run<R: Runtime>(app: &AppHandle<R>) {
    let onboarded = lock(&app.state::<Shared>()).settings.onboarded;
    if !onboarded {
        open(app);
    }
}

fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let (width, height) = core::SIZE;
    let window = WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App("settings.html".into()))
        .title("Token Huddle settings")
        // About right; `settings_frame` then sets the size with the frame.
        .inner_size(f64::from(width), f64::from(height))
        .center()
        .background_color(background(theme(app)))
        .visible(false)
        .additional_browser_args(webview::BROWSER_ARGS)
        // The page's title says which of its two views it shows.
        .on_document_title_changed(|window, title| {
            let _ = window.set_title(&title);
        })
        .on_page_load(|window, payload| {
            if payload.event() == PageLoadEvent::Finished {
                let _ = window.show();
                let _ = window.set_focus();
            }
        })
        .build()?;
    settings_frame::fit(&window);
    let _ = window.center();
    let app = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event {
            closed(&app);
        }
    });
    Ok(())
}

/// Closing the window during the first-run welcome counts as finishing it.
pub fn closed<R: Runtime>(app: &AppHandle<R>) {
    finish_onboarding(app);
}

/// Ends the first-run welcome for good. Safe to call more than once.
fn finish_onboarding<R: Runtime>(app: &AppHandle<R>) {
    {
        let state = app.state::<Shared>();
        let mut huddle = lock(&state);
        if huddle.settings.onboarded {
            return;
        }
        huddle.settings.onboarded = true;
        huddle.save();
    }
    push(app);
}

/// Shows while the page loads and at its edges during a resize.
fn background(theme: &str) -> Color {
    match theme {
        "dark" => Color(0x13, 0x14, 0x1a, 0xff),
        _ => Color(0xf6, 0xfc, 0xfe, 0xff),
    }
}

// ------------------------------------------------------------------- state

/// Can wait for the main thread, as [`system_dark`] does.
fn theme<R: Runtime>(app: &AppHandle<R>) -> &'static str {
    let system_dark = system_dark(app);
    let state = app.state::<Shared>();
    let appearance = lock(&state).settings.appearance;
    appearance.resolved_theme(system_dark)
}

/// Reads files, so never call it on the main thread.
fn state<R: Runtime>(app: &AppHandle<R>) -> State {
    let theme = theme(app);
    let package = app.try_state::<Package>();
    let (settings, detected, data_dir, update, options) = {
        let state = app.state::<Shared>();
        let huddle = lock(&state);
        (
            huddle.settings.clone(),
            huddle.detected.clone(),
            huddle.data_dir(),
            huddle.update.clone(),
            updates::options(package.as_deref(), &huddle),
        )
    };
    core::state(&View {
        settings: &settings,
        detected: &detected,
        data_dir: &data_dir,
        providers: &app.state::<refresh::Refresher>().providers,
        theme,
        version: &app.package_info().version.to_string(),
        update: &update,
        options,
    })
}

/// Sends the state to the window if it is open. Returns at once: the state is
/// read on another thread. Each push reads it and sends it in one turn, so an
/// older state never follows a newer one.
pub(crate) fn push<R: Runtime>(app: &AppHandle<R>) {
    if window(app).is_none() {
        return;
    }
    let app = app.clone();
    thread::spawn(move || {
        let turns = app.state::<Turns>();
        let _turn = turns.pushing.lock().unwrap_or_else(PoisonError::into_inner);
        let state = state(&app);
        // The window may have closed by now; then neither call does anything.
        if let Some(window) = window(&app) {
            let _ = window.set_background_color(Some(background(state.theme)));
        }
        let _ = app.emit_to(SETTINGS, "settings:update", state);
    });
}

// ---------------------------------------------------------------- commands
// Each is an Electron IPC channel with `:` and `-` as `_`; see
// src/renderer/bridge.js. An argument can be missing or have any type, and a
// command answers `{ ok, error }` to that and is never rejected.

type Arg = Option<Value>;

#[derive(Debug, Default, Serialize)]
pub(crate) struct Outcome {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(flatten)]
    extra: Extra,
}

/// What a command answers besides `ok`.
#[derive(Debug, Default, Serialize)]
struct Extra {
    /// Connect: the user did not agree.
    #[serde(skip_serializing_if = "Option::is_none")]
    cancelled: Option<bool>,
    /// Link: what is on the clipboard, and the file it belongs in.
    #[serde(skip_serializing_if = "Option::is_none")]
    prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
}

impl<E: Into<String>> From<Result<(), E>> for Outcome {
    fn from(result: Result<(), E>) -> Self {
        Self {
            ok: result.is_ok(),
            error: result.err().map(Into::into),
            ..Self::default()
        }
    }
}

fn failed(error: &str) -> Outcome {
    Err(error).into()
}

/// Makes a change, saves it, refreshes the widget and reports the result.
/// During another refresh the change is still saved, and that refresh shows it
/// to this window when it ends.
async fn change<R: Runtime>(
    app: AppHandle<R>,
    change: impl FnOnce(&mut Settings, &[&dyn Provider]) -> Changed,
) -> Outcome {
    let result = {
        let refresher = app.state::<refresh::Refresher>();
        let state = app.state::<Shared>();
        let mut huddle = lock(&state);
        let result = change(&mut huddle.settings, &refresher.providers);
        if result.is_ok() {
            huddle.save();
        }
        result
    };
    if result.is_ok() {
        let _ = spawn_blocking(move || refresh::refresh(&app, true)).await;
    }
    result.into()
}

/// Runs a change that reads or writes files, on a thread of its own and
/// without a lock. Then it refreshes the widget and reports the result.
async fn work<R: Runtime>(
    app: &AppHandle<R>,
    change: impl FnOnce(&AppHandle<R>) -> Result<Extra, String> + Send + 'static,
) -> Outcome {
    let app = app.clone();
    let done = spawn_blocking(move || {
        let extra = change(&app)?;
        refresh::refresh(&app, true);
        Ok(extra)
    });
    match done.await.unwrap_or_else(|error| Err(error.to_string())) {
        Ok(extra) => Outcome {
            ok: true,
            extra,
            ..Outcome::default()
        },
        Err(error) => failed(&error),
    }
}

#[tauri::command]
pub(crate) async fn settings_get<R: Runtime>(app: AppHandle<R>) -> Result<State, String> {
    let state = spawn_blocking(move || state(&app)).await;
    state.map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn settings_finish_onboarding<R: Runtime>(app: AppHandle<R>) -> Outcome {
    finish_onboarding(&app);
    Ok::<_, String>(()).into()
}

#[tauri::command]
pub(crate) async fn settings_set_enabled<R: Runtime>(
    app: AppHandle<R>,
    key: Arg,
    enabled: Arg,
) -> Outcome {
    let (key, enabled) = (key.unwrap_or_default(), enabled.unwrap_or_default());
    change(app, move |settings, providers| {
        core::set_enabled(settings, providers, &key, &enabled)
    })
    .await
}

#[tauri::command]
pub(crate) async fn settings_set_alerts<R: Runtime>(
    app: AppHandle<R>,
    key: Arg,
    on: Arg,
) -> Outcome {
    let (key, on) = (key.unwrap_or_default(), on.unwrap_or_default());
    change(app, move |settings, providers| {
        core::set_alerts(settings, providers, &key, &on)
    })
    .await
}

#[tauri::command]
pub(crate) async fn settings_set_thresholds<R: Runtime>(app: AppHandle<R>, values: Arg) -> Outcome {
    let values = values.unwrap_or_default();
    change(app, move |settings, _| {
        core::set_thresholds(settings, &values)
    })
    .await
}

#[tauri::command]
pub(crate) async fn settings_move<R: Runtime>(
    app: AppHandle<R>,
    key: Arg,
    direction: Arg,
) -> Outcome {
    let (key, direction) = (key.unwrap_or_default(), direction.unwrap_or_default());
    change(app, move |settings, providers| {
        core::move_card(settings, providers, &key, &direction)
    })
    .await
}

#[tauri::command]
pub(crate) async fn settings_remove<R: Runtime>(app: AppHandle<R>, key: Arg) -> Outcome {
    let key = key.unwrap_or_default();
    work(&app, move |app| {
        let _turn = connecting(app);
        // Leave the tool's own settings clean before forgetting the account.
        if let Ok(bridge) = bridge(app, &key)
            && bridge.is_added_account()
        {
            let _ = bridge.disconnect();
        }
        let state = app.state::<Shared>();
        let mut huddle = lock(&state);
        let providers = &app.state::<refresh::Refresher>().providers;
        core::remove(&mut huddle.settings, providers, &key)?;
        huddle.save();
        Ok(Extra::default())
    })
    .await
}

#[tauri::command]
pub(crate) async fn settings_add<R: Runtime>(app: AppHandle<R>, account: Arg) -> Outcome {
    let account = account.unwrap_or_default();
    work(&app, move |app| {
        add(app, &account).map(|()| Extra::default())
    })
    .await
}

/// Looks into the account's folder without the lock. When the list has changed
/// meanwhile it looks again, so neither change is lost and no folder is added twice.
fn add<R: Runtime>(app: &AppHandle<R>, account: &Value) -> Result<(), String> {
    let providers = &app.state::<refresh::Refresher>().providers;
    let state = app.state::<Shared>();
    loop {
        let before = lock(&state).settings.clone();
        let list = core::add(&before, providers, account)?;
        let mut huddle = lock(&state);
        if huddle.settings.instances() == before.instances() {
            huddle.settings.set_instances(list);
            huddle.save();
            return Ok(());
        }
    }
}

/// The folder that the user picks, or null. Called from here, so the page
/// needs no permission for dialogs.
#[tauri::command]
pub(crate) async fn settings_pick_folder<R: Runtime>(window: WebviewWindow<R>) -> Option<String> {
    let pick = move || match window.try_state::<FolderPicker>() {
        Some(picker) => (picker.0)(),
        None => folder_picker::pick(&window),
    };
    spawn_blocking(pick).await.ok().flatten()
}

/// The card with this key, as the settings are now.
fn bridge<R: Runtime>(app: &AppHandle<R>, key: &Value) -> Result<Bridge<'static>, String> {
    let (settings, data_dir) = {
        let state = app.state::<Shared>();
        let huddle = lock(&state);
        (huddle.settings.clone(), huddle.data_dir())
    };
    let providers = &app.state::<refresh::Refresher>().providers;
    Ok(core::bridge(&settings, providers, &data_dir, key)?)
}

/// Held for each change to another tool's settings.
fn connecting<R: Runtime>(app: &AppHandle<R>) -> MutexGuard<'_, ()> {
    let turns = app.state::<Turns>().inner();
    turns
        .connecting
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

#[tauri::command]
pub(crate) async fn settings_connect<R: Runtime>(window: WebviewWindow<R>, key: Arg) -> Outcome {
    let key = key.unwrap_or_default();
    work(&window.app_handle().clone(), move |app| {
        let shown = bridge(app, &key)?;
        let consent = shown.consent();
        let agreed = match app.try_state::<ConsentDialog>() {
            Some(dialog) => (dialog.0)(&consent),
            None => consent::ask(&window, &consent),
        }?;
        if !agreed {
            return Ok(Extra {
                cancelled: Some(true),
                ..Extra::default()
            });
        }
        let _turn = connecting(app);
        // The card may have changed while the dialog was open.
        let current = bridge(app, &key)?;
        if !current.same_account(&shown) {
            return Err("This card has changed. Try again.".into());
        }
        current.connect().map(|()| Extra::default())
    })
    .await
}

#[tauri::command]
pub(crate) async fn settings_disconnect<R: Runtime>(app: AppHandle<R>, key: Arg) -> Outcome {
    let key = key.unwrap_or_default();
    work(&app, move |app| {
        let _turn = connecting(app);
        bridge(app, &key)?.disconnect().map(|()| Extra::default())
    })
    .await
}

/// "Copy prefix", for a user with a status line of their own.
#[tauri::command]
pub(crate) async fn settings_link<R: Runtime>(window: WebviewWindow<R>, key: Arg) -> Outcome {
    let Some(key @ Value::String(_)) = key else {
        return failed("Unknown card");
    };
    work(&window.app_handle().clone(), move |app| {
        let link = {
            let _turn = connecting(app);
            bridge(app, &key)?.link()?
        };
        match app.try_state::<Clipboard>() {
            Some(clipboard) => (clipboard.0)(&link.prefix),
            None => clipboard::write(&window, &link.prefix),
        }?;
        Ok(Extra {
            prefix: Some(link.prefix),
            file: Some(link.file),
            ..Extra::default()
        })
    })
    .await
}

/// The switch that the tray menu has too.
#[tauri::command]
pub(crate) fn settings_set_check_updates<R: Runtime>(app: AppHandle<R>, on: Arg) -> Outcome {
    let Some(Value::Bool(on)) = on else {
        return failed("Expected on or off");
    };
    {
        let state = app.state::<Shared>();
        let mut huddle = lock(&state);
        huddle.settings.check_updates = on;
        huddle.save();
    }
    updates::switched(&app);
    Ok::<_, String>(()).into()
}

#[tauri::command]
pub(crate) fn settings_check_updates<R: Runtime>(app: AppHandle<R>) -> Outcome {
    if updates::check(&app, true) {
        Ok::<_, String>(()).into()
    } else {
        failed("Update checks require the installed or portable app.")
    }
}

#[tauri::command]
pub(crate) fn settings_update_action<R: Runtime>(app: AppHandle<R>) -> Outcome {
    if updates::act(&app) {
        Ok::<_, String>(()).into()
    } else {
        failed("There is no update to install right now.")
    }
}
