//! The Tauri shell: windows, commands and events around `huddle-core`. It
//! holds almost no logic. src/main/main.js is the Electron original.

#[cfg(windows)]
mod apartment;
pub mod clipboard;
pub mod consent;
pub mod folder_picker;
mod placement;
pub mod refresh;
#[cfg(all(debug_assertions, windows))]
mod screenshot;
pub mod settings_window;
mod taskbar_theme;
pub mod toasts;
pub mod tray;
mod window_events;

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};

use huddle_core::{
    desktop::widget_width,
    settings::{self, Settings},
    snapshot::{self, Launch, Snapshot},
};
use serde_json::Value;
use tauri::{
    AppHandle, Builder, Emitter, Manager, Runtime, State, Theme, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent, webview::PageLoadEvent,
};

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
}

impl Huddle {
    fn save(&self) {
        // Settings are a convenience; never crash over them.
        let _ = settings::save(&self.file, &self.settings);
    }

    /// Where Token Huddle keeps what the tools hand it.
    fn data_dir(&self) -> PathBuf {
        self.file.with_file_name("bridge")
    }

    fn widget_width(&self) -> i32 {
        widget_width(self.settings.appearance.size)
    }
}

type Shared = Mutex<Huddle>;

fn lock(state: &Shared) -> MutexGuard<'_, Huddle> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The Windows app mode, which the `system` theme follows. Off the main thread
/// `theme()` waits for the main thread, which may be waiting for the `Shared`
/// lock. Never hold `Shared` across a call to a window or the app.
fn system_dark<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.get_webview_window(WIDGET)
        .and_then(|window| window.theme().ok())
        .is_none_or(|theme| theme == Theme::Dark)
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
}

#[tauri::command]
fn huddle_hide<R: Runtime>(window: WebviewWindow<R>) {
    let _ = window.hide();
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
    };
    builder
        .manage(Mutex::new(huddle))
        .manage(refresher)
        .manage(settings_window::Turns::default())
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

fn create_widget<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let state = app.state::<Shared>();
    let width = lock(&state).widget_width();
    let window = WebviewWindowBuilder::new(app, WIDGET, WebviewUrl::App("index.html".into()))
        .title("Token Huddle")
        .inner_size(f64::from(width), f64::from(START_HEIGHT))
        .decorations(false)
        .transparent(true)
        // Without it, Windows 11 left a white patch in the transparent margin
        // after the window resized (compact view off and on again).
        .no_redirection_bitmap(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .on_page_load(|window, payload| {
            if payload.event() == PageLoadEvent::Finished {
                let _ = window.show();
            }
        })
        .build()?;
    window_events::watch(&window);
    placement::open(&window);
    Ok(())
}

/// Electron's `userData` folder, so both builds share one settings file.
fn settings_file() -> PathBuf {
    let app_data = std::env::var_os("APPDATA").unwrap_or_default();
    PathBuf::from(app_data)
        .join("Token Huddle")
        .join("settings.json")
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
            tray::show_widget(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .on_menu_event(|app, event| tray::click(app, event.id().as_ref()));
    builder(app, settings_file(), launch)
        .setup(|app| {
            create_widget(app.handle())?;
            tray::setup(app.handle())?;
            toasts::setup(app.handle());
            refresh::start(app.handle(), refresh::EVERY);
            Ok(())
        })
        // The Windows app mode changed: the `system` theme follows it.
        .on_window_event(|window, event| {
            if let WindowEvent::ThemeChanged(_) = event {
                push(window.app_handle());
            }
        })
        .run(context)
        .expect("Token Huddle failed to start");
}
