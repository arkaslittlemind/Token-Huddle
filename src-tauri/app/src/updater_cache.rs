//! Removes the download cache that 0.1.x left behind. Only at a normal start of
//! the installed app, and never while 0.1.x is still installed: on a computer
//! where Token Huddle is developed, the cache can belong to a real 0.1.x.

use std::{env, fs, path::PathBuf, thread};

use huddle_core::{snapshot::Launch, updater_cache};
use windows::{
    Win32::{
        Foundation::ERROR_FILE_NOT_FOUND,
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegGetValueW,
            RegOpenKeyExW,
        },
    },
    core::{HSTRING, w},
};

const UNINSTALL: &str = r"Microsoft\Windows\CurrentVersion\Uninstall";
/// The `ELECTRON_GUID` of windows/hooks.nsh.
const ELECTRON: &str = "03d69dd4-444d-501f-93fc-56f85b5301e8";

/// How and where this app was started. The tests make their own.
pub struct Start {
    pub debug: bool,
    pub portable: bool,
    pub launch: Launch,
    pub exe: PathBuf,
    pub local_app_data: PathBuf,
    /// The key of the current user in place of `Software`.
    pub software: String,
}

impl Start {
    pub fn this_run(launch: Launch) -> Option<Self> {
        Some(Self {
            debug: cfg!(debug_assertions),
            portable: cfg!(feature = "portable"),
            launch,
            exe: env::current_exe().ok()?,
            local_app_data: env::var_os("LOCALAPPDATA")?.into(),
            software: "Software".into(),
        })
    }

    /// Whether this is the executable that Tauri's setup installed. A release
    /// build can also run from a build folder.
    fn is_installed(&self) -> bool {
        let folder = install_folder(&format!(r"{}\{UNINSTALL}\Token Huddle", self.software))
            .and_then(|folder| fs::canonicalize(folder).ok());
        let exe = fs::canonicalize(&self.exe).ok();
        folder.is_some() && exe.as_deref().and_then(|exe| exe.parent()) == folder.as_deref()
    }

    /// 0.1.x has two keys, and its uninstaller removes both.
    fn has_electron(&self) -> bool {
        let Self { software, .. } = self;
        key_exists(&format!(r"{software}\{UNINSTALL}\{ELECTRON}"))
            || key_exists(&format!(r"{software}\{ELECTRON}"))
    }
}

/// In the background, so that the widget does not wait for the disk.
pub(crate) fn remove_at_start(launch: Launch) {
    if let Some(start) = Start::this_run(launch) {
        thread::spawn(move || remove(&start));
    }
}

/// `launch`: the memory gate starts the app with `force_local`, and with the
/// real `%LOCALAPPDATA%`.
pub fn remove(start: &Start) {
    let normal = !start.debug && !start.portable && start.launch == Launch::default();
    if normal && start.is_installed() && !start.has_electron() {
        updater_cache::remove(&start.local_app_data);
    }
}

/// Only "not found" counts as no: a key that cannot be read is there.
fn key_exists(key: &str) -> bool {
    let mut found = HKEY::default();
    // SAFETY: the out pointer is a live handle, closed once when it was opened.
    unsafe {
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            None,
            KEY_READ,
            &mut found,
        );
        if status.is_ok() {
            let _ = RegCloseKey(found);
        }
        status != ERROR_FILE_NOT_FOUND
    }
}

/// The `InstallLocation` of an uninstall entry. Tauri writes it in quotes.
fn install_folder(key: &str) -> Option<PathBuf> {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: the out pointers are a buffer and its size in bytes. A longer
    // text is an error.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            w!("InstallLocation"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    status.ok().ok()?;
    let end = text.iter().position(|unit| *unit == 0)?;
    let text = String::from_utf16(&text[..end]).ok()?;
    Some(text.trim_matches('"').into())
}
