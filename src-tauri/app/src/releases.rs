//! The updates on this project's GitHub Releases, read with Tauri's updater
//! plugin. Where they are, and the public key that every installer must be
//! signed with, is in tauri.conf.json. The requests say nothing about the user
//! or the installed version.

use std::{
    sync::{Mutex, PoisonError},
    time::Duration,
};

use tauri::{AppHandle, Runtime, Url, async_runtime::block_on};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::{
    tray,
    updates::{Install, Updater},
};

/// How long the server may stay silent, as with electron-updater. The plugin
/// itself would wait forever.
const SILENCE: Duration = Duration::from_secs(60);

pub struct Releases<R: Runtime> {
    app: AppHandle<R>,
    /// What the last check found.
    found: Mutex<Option<Update>>,
}

impl<R: Runtime> Releases<R> {
    /// The app needs the updater plugin.
    pub fn new(app: &AppHandle<R>) -> Self {
        Self {
            app: app.clone(),
            found: Mutex::default(),
        }
    }

    /// Nothing signs latest.json itself, so the file it names has to be in the
    /// release of its version, beside the address that latest.json came from.
    fn is_in_release(&self, update: &Update) -> bool {
        let config = self.app.config().plugins.0.get("updater");
        let endpoint = config.and_then(|config| config["endpoints"][0].as_str());
        let folder = endpoint
            .and_then(|endpoint| endpoint.parse::<Url>().ok())
            // From releases/latest/download/latest.json.
            .and_then(|url| {
                url.join(&format!("../../download/v{}/", update.version))
                    .ok()
            });
        folder.is_some_and(|folder| update.download_url.as_str().starts_with(folder.as_str()))
    }
}

fn text(error: tauri_plugin_updater::Error) -> String {
    error.to_string()
}

impl<R: Runtime> Updater for Releases<R> {
    fn check(&self) -> Result<Option<String>, String> {
        let app = self.app.clone();
        let updater = self
            .app
            .updater_builder()
            .configure_client(|client| client.connect_timeout(SILENCE).read_timeout(SILENCE))
            // GitHub's "latest" release is never a pre-release. Should one be
            // marked as latest by mistake, a normal version still skips it.
            .version_comparator(|current, release| {
                release.version > current
                    && (release.version.pre.is_empty() || !current.pre.is_empty())
            })
            // Instead of the plugin's own clean-up, which also takes the tray
            // icon away for good when the installer then does not start.
            .on_before_exit(move || tray::set_visible(&app, false))
            .build()
            .map_err(text)?;
        let update = block_on(updater.check()).map_err(text)?;
        if update.as_ref().is_some_and(|u| !self.is_in_release(u)) {
            return Err("The installer is not in this project's releases".into());
        }
        let version = update.as_ref().map(|update| update.version.clone());
        *self.found.lock().unwrap_or_else(PoisonError::into_inner) = update;
        Ok(version)
    }

    fn download(&self, version: &str, progress: &dyn Fn(f64)) -> Result<Install, String> {
        let found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        let update = found
            .clone()
            .filter(|update| update.version == version)
            .ok_or("This version is not the one that the last check found")?;
        drop(found);
        let mut received = 0;
        let on_chunk = |bytes: usize, total: Option<u64>| {
            received += bytes;
            if let Some(total) = total {
                progress(received as f64 / total as f64 * 100.0);
            }
        };
        let installer = block_on(update.download(on_chunk, || {})).map_err(text)?;
        let app = self.app.clone();
        Ok(Box::new(move || {
            let result = update.install(installer);
            // Still here: the installer did not start, so the app goes on.
            tray::set_visible(&app, true);
            result.map_err(text)
        }))
    }

    #[cfg(windows)]
    fn open(&self, url: &str) {
        use windows::{
            Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
            core::{HSTRING, w},
        };

        let url = HSTRING::from(url);
        let _ = crate::apartment::run(move || {
            // SAFETY: a plain call; the texts outlive it.
            unsafe { ShellExecuteW(None, w!("open"), &url, None, None, SW_SHOWNORMAL) };
            Ok(())
        });
    }

    /// Only Windows ships.
    #[cfg(not(windows))]
    fn open(&self, _url: &str) {}
}
