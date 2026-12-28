//! The run that the uninstaller starts with `--uninstall-cleanup`: no window,
//! tray or hotkey. Ported from `runCleanup` in src/main/main.js.

use std::{path::PathBuf, sync::mpsc, thread, time::Duration};

use huddle_core::{
    cleanup::disconnect_all,
    providers::{PROVIDERS, Provider},
    settings,
};

use crate::{data_dir, login_item::LoginItem, settings_file};

/// The uninstaller waits for at most 10 s in all, the start of the app included.
const LIMIT: Duration = Duration::from_secs(9);

pub fn run() {
    clean(
        settings_file(),
        LoginItem::installed(),
        PROVIDERS.to_vec(),
        LIMIT,
    );
}

/// Turns off "Start with Windows" and disconnects every saved card. Returns at
/// the latest after `limit`, also when something hangs or panics, so it can
/// never block or fail the uninstaller.
pub fn clean(
    settings_file: PathBuf,
    login_item: Option<LoginItem>,
    providers: Vec<&'static dyn Provider>,
    limit: Duration,
) {
    let (done, wait) = mpsc::channel::<()>();
    thread::spawn(move || {
        // Dropped at the end and by a panic, which both end the wait.
        let _done = done;
        // First, so that no card can keep it from happening.
        if let Some(item) = login_item {
            item.set(false);
        }
        let saved = settings::load(&settings_file).instances();
        disconnect_all(&saved, &providers, &data_dir(&settings_file));
    });
    let _ = wait.recv_timeout(limit);
}
