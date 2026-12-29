//! The Tauri shell: windows, commands and events around `huddle-core`. It
//! holds almost no logic. src/main/main.js is the Electron original.

#[cfg(windows)]
mod apartment;
pub mod cleanup;
pub mod clipboard;
pub mod consent;
pub mod folder_picker;
pub mod login_item;
pub mod missing_webview;
mod placement;
pub mod refresh;
pub mod releases;
#[cfg(all(debug_assertions, windows))]
mod screenshot;
mod settings_frame;
pub mod settings_window;
mod taskbar_theme;
pub mod toasts;
pub mod tray;
pub mod updater_cache;
pub mod updates;
mod webview;
mod widget;
mod window_events;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use huddle_core::{
    desktop::widget_width,
    settings::{self, Settings},
    snapshot::{self, Launch, Snapshot},
    updates::{CHECK_DELAY, CHECK_INTERVAL, State as Update},
};
use serde_json::Value;
use tauri::{
    AppHandle, Builder, Emitter, Manager, RunEvent, Runtime, State, Theme, WebviewWindow,
    WindowEvent,
};

use login_item::LoginItem;
use refresh::Refresher;

const WIDGET: &str = "widget";
const START_HEIGHT: i32 = 320;

struct Huddle {
    file: PathBuf,
    settings: Settings,
    launch: Launch,
    providers: Vec<Value>,
    /// Which tools the last refresh found, by provider id (for the first-run welcome).
    detected: BTreeMap<String, bool>,
    ready: bool,
    /// The widget's height in DIPs, as the page last reported it.
    height: i32,
    update: Update,
}

impl Huddle {
    fn save(&self) {
        // Settings are a convenience; never crash over them.
        let _ = settings::save(&self.file, &self.settings);
    }

    fn data_dir(&self) -> PathBuf {
        data_dir(&self.file)
    }

    fn widget_width(&self) -> i32 {
        widget_width(self.settings.appearance.size)
    }
}

type Shared = Mutex<Huddle>;

fn lock(state: &Shared) -> MutexGuard<'_, Huddle> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The Windows app mode, which the `system` theme follows. While the widget is
/// hidden there may be no window to ask. Off the main thread
/// `theme()` waits for the main thread, which may be waiting for the `Shared`
/// lock. Never hold `Shared` across a call to a window or the app.
fn system_dark<R: Runtime>(app: &AppHandle<R>) -> bool {
    match widget::window(app).and_then(|window| window.theme().ok()) {
        Some(theme) => theme == Theme::Dark,
        None => !taskbar_theme::apps_are_light(),
    }
}

/// Takes the `Shared` lock itself, and only after the window call.
fn snapshot_of<R: Runtime>(app: &AppHandle<R>) -> Snapshot {
    let system_dark = system_dark(app);
    let state = app.state::<Shared>();
    let huddle = lock(&state);
    snapshot::snapshot(
        &huddle.settings,
        &huddle.providers,
        huddle.ready,
        huddle.launch,
        system_dark,
    )
}

fn push<R: Runtime>(app: &AppHandle<R>) {
    let snapshot = snapshot_of(app);
    tray::set_tooltip(app, &snapshot.providers);
    let _ = app.emit_to(WIDGET, "huddle:update", snapshot);
    settings_window::push(app);
}

// ---------------------------------------------------------------- commands
// Each is an Electron IPC channel with `:` and `-` as `_`; see src/renderer/bridge.js.

#[tauri::command]
fn huddle_get<R: Runtime>(app: AppHandle<R>) -> Snapshot {
    snapshot_of(&app)
}

/// The window is sized to the card; the renderer reports its height.
#[tauri::command]
fn huddle_resize<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Shared>,
    height: Option<f64>,
) {
    let Some(height) = height.filter(|h| h.is_finite()) else {
        return;
    };
    lock(&state).height = height.ceil().clamp(60.0, 1200.0) as i32;
    placement::resize(&window);
    widget::appear(&window);
}

#[tauri::command]
fn huddle_hide<R: Runtime>(app: AppHandle<R>) {
    widget::hide(&app);
}

#[tauri::command]
fn huddle_toggle_compact<R: Runtime>(app: AppHandle<R>, state: State<'_, Shared>) {
    {
        let mut huddle = lock(&state);
        huddle.settings.compact = !huddle.settings.compact;
        huddle.save();
    }
    push(&app);
}

#[tauri::command]
fn huddle_menu<R: Runtime>(app: AppHandle<R>) {
    tray::popup_menu(&app);
}

#[tauri::command]
fn huddle_open_settings<R: Runtime>(app: AppHandle<R>) {
    settings_window::open(&app);
}

// --------------------------------------------------------------- lifecycle

/// The app's state and commands, without windows; tests use it with the mock runtime.
pub fn builder<R: Runtime>(
    builder: Builder<R>,
    settings_file: PathBuf,
    launch: Launch,
) -> Builder<R> {
    builder_with(builder, settings_file, launch, Refresher::default())
}

/// The same with other providers than the real ones, for the tests.
pub fn builder_with<R: Runtime>(
    builder: Builder<R>,
    settings_file: PathBuf,
    launch: Launch,
    refresher: Refresher,
) -> Builder<R> {
    let huddle = Huddle {
        settings: settings::load(&settings_file),
        file: settings_file,
        launch,
        providers: Vec::new(),
        detected: BTreeMap::new(),
        ready: false,
        height: START_HEIGHT,
        update: Update::default(),
    };
    builder
        .manage(Mutex::new(huddle))
        .manage(refresher)
        .manage(settings_window::Turns::default())
        .manage(widget::Widget::default())
        .manage(Mutex::new(updates::Timer::default()))
        .invoke_handler(tauri::generate_handler![
            huddle_get,
            refresh::huddle_refresh,
            huddle_resize,
            huddle_hide,
            huddle_toggle_compact,
            huddle_menu,
            huddle_open_settings,
            settings_window::settings_get,
            settings_window::settings_finish_onboarding,
            settings_window::settings_set_enabled,
            settings_window::settings_set_alerts,
            settings_window::settings_set_thresholds,
            settings_window::settings_move,
            settings_window::settings_remove,
            settings_window::settings_add,
            settings_window::settings_pick_folder,
            settings_window::settings_connect,
            settings_window::settings_disconnect,
            settings_window::settings_link,
            settings_window::settings_set_check_updates,
            settings_window::settings_check_updates,
            settings_window::settings_update_action,
        ])
}

/// Electron's `userData` folder, so both builds share one settings file.
fn settings_file() -> PathBuf {
    let app_data = std::env::var_os("APPDATA").unwrap_or_default();
    PathBuf::from(app_data)
        .join("Token Huddle")
        .join("settings.json")
}

/// Where Token Huddle keeps what the tools hand it.
fn data_dir(settings_file: &Path) -> PathBuf {
    settings_file.with_file_name("bridge")
}

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let launch = Launch::from_env(&args, |name| std::env::var(name).ok());
    let context = tauri::generate_context!();
    #[cfg(all(debug_assertions, windows))]
    if let Some(options) = screenshot::Options::from_args(&args) {
        return screenshot::run(options, launch, context);
    }
    // The single-instance plugin comes first: a second launch ends there,
    // before it has a window or a tray icon.
    let app = Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            widget::show(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_menu_event(|app, event| tray::click(app, event.id().as_ref()));
    builder(app, settings_file(), launch)
        .setup(move |app| {
            widget::open(app.handle())?;
            tray::setup(app.handle())?;
            toasts::setup(app.handle());
            if let Some(item) = LoginItem::installed() {
                app.manage(item);
            }
            if !tauri::is_dev() {
                app.manage(updates::Package {
                    portable: cfg!(feature = "portable"),
                    updater: Box::new(releases::Releases::new(app.handle())),
                });
            }
            updates::start(app.handle(), CHECK_DELAY, CHECK_INTERVAL);
            refresh::start(app.handle(), refresh::EVERY);
            updater_cache::remove_at_start(launch);
            Ok(())
        })
        // The Windows app mode changed: the `system` theme follows it.
        .on_window_event(|window, event| {
            if let WindowEvent::ThemeChanged(_) = event {
                push(window.app_handle());
            }
        })
        .build(context)
        .expect("Token Huddle failed to start")
        .run(|_app, event| {
            // The last window has closed, but the app lives on in the tray. Quit has a code.
            if let RunEvent::ExitRequested {
                api, code: None, ..
            } = event
            {
                api.prevent_exit();
            }
        });
}
