//! The folder where the updater of 0.1.x (electron-updater) kept its setup
//! files. Nothing uses it after the move to the Tauri build.

use std::{fs, path::Path};

/// electron-builder's `updaterCacheDirName`; test/packaging.test.js checks it.
const FOLDER: &str = "token-huddle-updater";

/// Removes it. Best effort: the setup that did the move can still run from
/// there, and what is in use stays for the next try.
pub fn remove(local_app_data: &Path) {
    let cache = local_app_data.join(FOLDER);
    // For a link or a junction `is_dir` is false, and `remove_dir_all` removes
    // one inside the folder without following it.
    let is_folder = fs::symlink_metadata(&cache).is_ok_and(|found| found.is_dir());
    if cache.is_absolute() && is_folder {
        let _ = fs::remove_dir_all(&cache);
    }
}
