//! The tray icon, the options menu, the hotkey, and showing and hiding the
//! widget. What the menu contains and changes is in `huddle_core::menu`.

use huddle_core::{
    menu::{self, Effect, Item, State},
    tooltip::tooltip,
};
use serde_json::Value;
use tauri::{
    AppHandle, Manager, Runtime, WebviewWindow, WindowEvent,
    image::Image,
    include_image,
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

use crate::{Shared, WIDGET, huddle_open_settings, lock, push, refresh, taskbar_theme};

const TRAY: &str = "tray";
const HOTKEY: &str = "CommandOrControl+Alt+H";

/// Whether the hotkey is ours; managed once `setup` has tried to register it.
struct HotkeyReady(bool);

pub(crate) fn setup<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    create_tray(app)?;
    let registered = app
        .global_shortcut()
        .on_shortcut(HOTKEY, |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                toggle_widget(app);
            }
        });
    app.manage(HotkeyReady(registered.is_ok()));
    if let Some(window) = widget(app) {
        hide_on_close(&window);
    }
    Ok(())
}

// ------------------------------------------------------------------ widget

fn widget<R: Runtime>(app: &AppHandle<R>) -> Option<WebviewWindow<R>> {
    app.get_webview_window(WIDGET)
}

fn is_visible<R: Runtime>(app: &AppHandle<R>) -> bool {
    widget(app).is_some_and(|window| window.is_visible().unwrap_or(false))
}

pub(crate) fn show_widget<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = widget(app) else { return };
    // Electron calls keepInView() here; it comes with the placement port (#18).
    let _ = window.set_always_on_top(true);
    if window.is_minimized().unwrap_or(false) {
        let _ = window.unminimize();
    }
    let _ = window.show();
    let _ = window.set_focus();
}

fn toggle_widget<R: Runtime>(app: &AppHandle<R>) {
    match widget(app) {
        Some(window) if is_visible(app) => {
            let _ = window.hide();
        }
        _ => show_widget(app),
    }
}

/// The app lives in the tray: closing the widget (Alt+F4) hides it and does not quit.
fn hide_on_close<R: Runtime>(window: &WebviewWindow<R>) {
    let widget = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = widget.hide();
        }
    });
}

// -------------------------------------------------------------------- menu

/// The native menu for the current state. It is built again each time it opens.
pub fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let widget_visible = is_visible(app);
    let hotkey_ready = app.try_state::<HotkeyReady>().is_some_and(|s| s.0);
    let items = menu::build(State {
        settings: &lock(&app.state::<Shared>()).settings,
        widget_visible,
        hotkey_ready,
    });
    let items = native(app, &items)?;
    Menu::with_items(app, &refs(&items))
}

type NativeItem<R> = Box<dyn IsMenuItem<R>>;

fn native<R: Runtime>(app: &AppHandle<R>, items: &[Item]) -> tauri::Result<Vec<NativeItem<R>>> {
    items
        .iter()
        .map(|item| -> tauri::Result<NativeItem<R>> {
            Ok(match item {
                Item::Separator => Box::new(PredefinedMenuItem::separator(app)?),
                Item::Action { id, label, enabled } => {
                    Box::new(MenuItem::with_id(app, id, label, *enabled, None::<&str>)?)
                }
                Item::Check {
                    id,
                    label,
                    enabled,
                    checked,
                } => Box::new(CheckMenuItem::with_id(
                    app,
                    id,
                    label,
                    *enabled,
                    *checked,
                    None::<&str>,
                )?),
                Item::Submenu { label, items } => {
                    let items = native(app, items)?;
                    Box::new(Submenu::with_items(app, label, true, &refs(&items))?)
                }
            })
        })
        .collect()
}

fn refs<R: Runtime>(items: &[NativeItem<R>]) -> Vec<&dyn IsMenuItem<R>> {
    items.iter().map(AsRef::as_ref).collect()
}

/// Opens the menu at the mouse pointer, for the tray and the widget's menu button.
pub(crate) fn popup_menu<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    // An open menu runs its own message loop until it closes. Starting it from
    // a new main-thread task keeps that loop out of WebView2's and the tray's callbacks.
    tauri::async_runtime::spawn(async move {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let (Some(window), Ok(menu)) = (widget(&handle), menu(&handle)) {
                let _ = window.popup_menu(&menu);
            }
        });
    });
}

/// A click on the menu item `id`.
pub fn click<R: Runtime>(app: &AppHandle<R>, id: &str) {
    match id {
        menu::TOGGLE_WIDGET => toggle_widget(app),
        menu::REFRESH => refresh(app),
        menu::OPEN_SETTINGS => huddle_open_settings(),
        menu::QUIT => app.exit(0),
        _ => change(app, id),
    }
}

fn change<R: Runtime>(app: &AppHandle<R>, id: &str) {
    let effect = {
        let state = app.state::<Shared>();
        let mut huddle = lock(&state);
        let effect = menu::change(&mut huddle.settings, id);
        if effect.is_some() {
            huddle.save();
        }
        effect
    };
    match effect {
        Some(Effect::Push) => push(app),
        Some(Effect::Refresh) => refresh(app),
        None => {}
    }
}

// -------------------------------------------------------------------- icon

fn create_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let tray = TrayIconBuilder::with_id(TRAY)
        .icon(icon())
        .tooltip(tooltip(&[]))
        .show_menu_on_left_click(false)
        .show_menu_on_right_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                match button {
                    MouseButton::Left => show_widget(tray.app_handle()),
                    MouseButton::Right => popup_menu(tray.app_handle()),
                    MouseButton::Middle => {}
                }
            }
        })
        .build(app)?;

    let hwnd = tray.with_inner_tray_icon(|inner| inner.window_handle() as isize)?;
    let app = app.clone();
    taskbar_theme::watch(hwnd, move || {
        let app = app.clone();
        // Not at once: the broadcast can arrive while the tray icon is being changed.
        tauri::async_runtime::spawn(async move {
            if let Some(tray) = app.tray_by_id(TRAY) {
                let _ = tray.set_icon(Some(icon()));
            }
        });
    });
    Ok(())
}

/// The tray sits on the taskbar, so it follows the taskbar's light or dark theme.
fn icon() -> Image<'static> {
    // SAFETY: no arguments to get wrong; 0 on failure, which gives the 16 px image.
    let large = unsafe { GetSystemMetrics(SM_CXSMICON) } > 16;
    match (taskbar_theme::is_light(), large) {
        (false, false) => include_image!("icons/tray-dark.png"),
        (false, true) => include_image!("icons/tray-dark@2x.png"),
        (true, false) => include_image!("icons/tray-light.png"),
        (true, true) => include_image!("icons/tray-light@2x.png"),
    }
}

/// Lists the usage of `providers` in the tooltip. Does nothing before there is a tray.
pub(crate) fn set_tooltip<R: Runtime>(app: &AppHandle<R>, providers: &[Value]) {
    if let Some(tray) = app.tray_by_id(TRAY) {
        let _ = tray.set_tooltip(Some(tooltip(providers)));
    }
}
