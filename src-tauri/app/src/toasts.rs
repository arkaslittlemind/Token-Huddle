//! Windows toasts for the threshold alerts. When an alert is due is in
//! `huddle_core::alerts`. Tauri's notification plugin cannot report a click on
//! a toast, so this uses the crate under it.

use std::thread;

use huddle_core::alerts::Alert;
use tauri::{AppHandle, Manager, Runtime};

/// Shows one toast. Managed only by an app that can show toasts: without it
/// nothing is recorded as sent, so alerts still fire once they work.
pub struct Toaster(pub Box<dyn Fn(&Alert) + Send + Sync>);

/// On a thread of its own, so a toast that hangs or fails never stops the refreshes.
pub(crate) fn show<R: Runtime>(app: &AppHandle<R>, alerts: Vec<Alert>) {
    if alerts.is_empty() {
        return;
    }
    let app = app.clone();
    thread::spawn(move || {
        if let Some(toaster) = app.try_state::<Toaster>() {
            alerts.iter().for_each(|alert| (toaster.0)(alert));
        }
    });
}

#[cfg(windows)]
pub(crate) fn setup<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    app.manage(Toaster(Box::new(move |alert| {
        // The alert stays recorded as sent, as in Electron.
        let _ = toast(&handle, alert);
    })));
}

/// Only Windows ships.
#[cfg(not(windows))]
pub(crate) fn setup<R: Runtime>(_app: &AppHandle<R>) {}

/// The toast belongs to the app's identifier. The installer's Start menu
/// shortcut carries the same id, which gives the toast its name and icon.
#[cfg(windows)]
fn toast<R: Runtime>(
    app: &AppHandle<R>,
    alert: &Alert,
) -> Result<(), tauri_winrt_notification::Error> {
    use tauri_winrt_notification::{IconCrop, Toast};

    let handle = app.clone();
    let mut toast = Toast::new(&app.config().identifier)
        .title(&alert.title)
        .text1(&alert.body)
        // Arrives on a thread of Windows.
        .on_activated(move |_| {
            let app = handle.clone();
            let _ = handle.run_on_main_thread(move || crate::tray::show_widget(&app));
            Ok(())
        });
    // Toasts take their image from a file. Written each time, because the
    // temporary folder can be emptied while the app runs.
    let icon = std::env::temp_dir().join("token-huddle-alert.png");
    if std::fs::write(&icon, include_bytes!("../icons/alert.png")).is_ok() {
        toast = toast.icon(&icon, IconCrop::Square, "Token Huddle");
    }
    toast.show()
}
