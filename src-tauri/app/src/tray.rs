//! The tray icon, the options menu and the hotkey. What the menu contains and
//! changes is in `huddle_core::menu`.

use huddle_core::{
    menu::{self, Effect, Item, State},
    tooltip::tooltip,
};
use serde_json::Value;
use tauri::{
    AppHandle, Manager, Runtime,
    image::Image,
    include_image,
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::{
    Shared, lock, login_item::LoginItem, push, refresh, settings_window, taskbar_theme, updates,
    widget,
};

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
                widget::toggle(app);
            }
        });
    app.manage(HotkeyReady(registered.is_ok()));
    Ok(())
}

// -------------------------------------------------------------------- menu

/// The native menu for the current state. It is built again each time it opens.
pub fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let widget_visible = widget::is_shown(app);
    let hotkey_ready = app.try_state::<HotkeyReady>().is_some_and(|s| s.0);
    let open_at_login = app.try_state::<LoginItem>().map(|item| item.is_on());
    let update = updates::view(app);
    let items = menu::build(State {
        settings: &lock(&app.state::<Shared>()).settings,
        widget_visible,
        hotkey_ready,
        open_at_login,
        update: &update,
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
            let Ok(menu) = menu(&handle) else { return };
            if let Some(window) = widget::window(&handle) {
                let _ = window.popup_menu(&menu);
            } else if let Some(tray) = handle.tray_by_id(TRAY) {
                // The hidden widget has no window for the menu to belong to.
                let _ = tray.set_menu(Some(menu));
                let _ = tray.show_menu();
            }
        });
    });
}

/// A click on the menu item `id`.
pub fn click<R: Runtime>(app: &AppHandle<R>, id: &str) {
    match id {
        menu::TOGGLE_WIDGET => widget::toggle(app),
        menu::REFRESH => refresh::spawn(app, true),
        menu::UPDATE => {
            updates::act(app);
        }
        menu::OPEN_SETTINGS => settings_window::open(app),
        menu::START_WITH_WINDOWS => {
            if let Some(item) = app.try_state::<LoginItem>() {
                item.set(!item.is_on());
            }
        }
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
        Some(Effect::Refresh) => refresh::spawn(app, true),
        Some(Effect::UpdateChecks) => updates::switched(app),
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
                    MouseButton::Left => widget::show(tray.app_handle()),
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
    let large = taskbar_theme::small_icon_size() > 16;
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

/// Waits for the main thread.
pub(crate) fn set_visible<R: Runtime>(app: &AppHandle<R>, visible: bool) {
    if let Some(tray) = app.tray_by_id(TRAY) {
        let _ = tray.set_visible(visible);
    }
}
