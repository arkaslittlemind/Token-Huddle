//! The widget's window. Hiding the widget closes its window: WebView2, which
//! needs far more memory than the rest of the app, then ends too. Showing it
//! opens a new one in the same place.

use std::{
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};

use tauri::{
    AppHandle, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
    webview::PageLoadEvent,
};

use crate::{Shared, WIDGET, lock, placement, webview, window_events};

/// How long a closed window may take to go away.
const CLOSING: Duration = Duration::from_secs(5);

/// How long a loaded page may take to report its height before the window is
/// shown without it.
const REPORTING: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(crate) struct Widget {
    /// What the user wants. The window follows it.
    shown: AtomicBool,
    /// Held while the window is opened or closed.
    turn: Mutex<()>,
    /// Set until the newest window has appeared.
    appearing: Mutex<Option<Appearing>>,
    /// How many windows were opened, which numbers them.
    opened: AtomicU64,
}

struct Appearing {
    window: u64,
    /// The user asked for the widget, so it gets the keyboard too.
    focus: bool,
}

pub(crate) fn window<R: Runtime>(app: &AppHandle<R>) -> Option<WebviewWindow<R>> {
    app.get_webview_window(WIDGET)
}

pub(crate) fn is_shown<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.state::<Widget>().shown.load(SeqCst)
}

/// At the start of the app, on the main thread.
pub(crate) fn open<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    app.state::<Widget>().shown.store(true, SeqCst);
    create(app, false)
}

/// Shows the widget and brings it to the front. Call this and [`hide`] on the
/// main thread, so that the last call wins.
pub(crate) fn show<R: Runtime>(app: &AppHandle<R>) {
    let was_shown = app.state::<Widget>().shown.swap(true, SeqCst);
    let window = window(app);
    // While its page loads the window is not visible yet; then it shows itself.
    if let Some(window) = window.filter(|w| !was_shown || w.is_visible().unwrap_or(false)) {
        let _ = window.set_always_on_top(true);
        if window.is_minimized().unwrap_or(false) {
            let _ = window.unminimize();
        }
        placement::keep_in_view(&window);
        let _ = window.show();
        let _ = window.set_focus();
    }
    settle(app);
}

pub(crate) fn hide<R: Runtime>(app: &AppHandle<R>) {
    app.state::<Widget>().shown.store(false, SeqCst);
    if let Some(window) = window(app) {
        // At once; closing takes a moment longer.
        let _ = window.hide();
    }
    settle(app);
}

pub(crate) fn toggle<R: Runtime>(app: &AppHandle<R>) {
    if is_shown(app) { hide(app) } else { show(app) }
}

/// Shows a new window for the first time: when its page has reported a height,
/// so that it does not change its size in view. Later calls do nothing. Call it
/// on the main thread, as [`show`].
pub(crate) fn appear<R: Runtime>(window: &WebviewWindow<R>) {
    appear_if(window, |_| true);
}

fn appear_if<R: Runtime>(window: &WebviewWindow<R>, wanted: impl FnOnce(&mut Appearing) -> bool) {
    let widget = window.state::<Widget>();
    let appearing = widget
        .appearing
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take_if(wanted);
    if let Some(appearing) = appearing.filter(|_| is_shown(window.app_handle())) {
        let _ = window.show();
        if appearing.focus {
            let _ = window.set_focus();
        }
    }
}

/// So that the window appears also when its page never reports a height. By then
/// it can be closed and the next one be waiting, which this must not count as shown.
fn appear_soon<R: Runtime>(window: WebviewWindow<R>, number: u64) {
    thread::spawn(move || {
        thread::sleep(REPORTING);
        let app = window.app_handle().clone();
        let _ = app.run_on_main_thread(move || appear_if(&window, |a| a.window == number));
    });
}

/// Opens or closes the window until it is as the user wants it, also when they
/// change their mind meanwhile. On a thread of its own: on Windows, building a
/// window in an event handler deadlocks (see `WebviewWindowBuilder::new`).
fn settle<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    thread::spawn(move || {
        let widget = app.state::<Widget>();
        let _turn = widget.turn.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match (is_shown(&app), window(&app)) {
                (true, None) => {
                    if create(&app, true).is_err() {
                        // So that the next click tries again.
                        widget.shown.store(false, SeqCst);
                        return;
                    }
                }
                (false, Some(window)) => {
                    if !close(&app, &window) {
                        return;
                    }
                }
                _ => return,
            }
        }
    });
}

/// Whether the window is gone. Only then can a new one have its name.
fn close<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) -> bool {
    let deadline = Instant::now() + CLOSING;
    if window.destroy().is_err() {
        return false;
    }
    while self::window(app).is_some() {
        if Instant::now() > deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

/// `focus`: see [`Appearing`].
fn create<R: Runtime>(app: &AppHandle<R>, focus: bool) -> tauri::Result<()> {
    let (width, height) = {
        let state = app.state::<Shared>();
        let huddle = lock(&state);
        (huddle.widget_width(), huddle.height)
    };
    let widget = app.state::<Widget>();
    let number = widget.opened.fetch_add(1, SeqCst);
    *widget
        .appearing
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Appearing {
        window: number,
        focus,
    });
    let window = WebviewWindowBuilder::new(app, WIDGET, WebviewUrl::App("index.html".into()))
        .title("Token Huddle")
        .inner_size(f64::from(width), f64::from(height))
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
        .additional_browser_args(webview::BROWSER_ARGS)
        .on_page_load(move |window, payload| {
            if payload.event() == PageLoadEvent::Finished {
                appear_soon(window, number);
            }
        })
        .build()?;
    webview::use_little_memory(&window);
    hide_on_close(&window);
    // The window belongs to the main thread, and Windows lets only that thread
    // watch it. At the start this is the main thread already.
    app.run_on_main_thread(move || {
        window_events::watch(&window);
        placement::open(&window);
    })
}

/// The app lives in the tray: closing the widget (Alt+F4) hides it and does not quit.
fn hide_on_close<R: Runtime>(window: &WebviewWindow<R>) {
    let app = window.app_handle().clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            hide(&app);
        }
    });
}
