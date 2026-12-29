//! "Start with Windows": the app's entry in the user's `Run` key, as Electron's
//! `app.setLoginItemSettings` writes it, so that the setting of 0.1.x carries over.

use std::{env, iter, os::windows::ffi::OsStrExt, path::Path};

use windows::{
    Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    },
    core::{HSTRING, PCWSTR, w},
};

/// 0.1.x (Electron) named the entry after the AppUserModelID, which is the
/// `identifier` in tauri.conf.json.
const NAME: PCWSTR = w!("com.arkaslittlemind.tokenhuddle");

pub struct LoginItem {
    run: HSTRING,
    /// Where Task Manager keeps which entries the user has turned off.
    approved: HSTRING,
    /// The command line with its terminating zero, as it is in the registry.
    command: Vec<u16>,
}

impl LoginItem {
    /// `None` in a debug build, whose executable would take over the entry of
    /// an installed Token Huddle.
    pub fn installed() -> Option<Self> {
        if cfg!(debug_assertions) {
            return None;
        }
        // The portable build runs in place, so this is the real file there too.
        let exe = env::current_exe().ok()?;
        Some(Self::at(r"Software\Microsoft\Windows\CurrentVersion", &exe))
    }

    /// With another key of the current user in place of `CurrentVersion`, for the tests.
    pub fn at(key: &str, exe: &Path) -> Self {
        let quote = || iter::once(u16::from(b'"'));
        Self {
            run: format!(r"{key}\Run").into(),
            approved: format!(r"{key}\Explorer\StartupApproved\Run").into(),
            command: quote()
                .chain(exe.as_os_str().encode_wide())
                .chain(quote())
                .chain([0])
                .collect(),
        }
    }

    /// As Electron's `openAtLogin`: whether the entry is exactly this
    /// executable. An entry turned off in Task Manager counts too.
    pub fn is_on(&self) -> bool {
        let mut found = vec![0u16; self.command.len()];
        let mut size = size_of_val(&found[..]) as u32;
        // SAFETY: the out pointers are a buffer and its size in bytes. A longer
        // text is an error and leaves the buffer different from the command.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &self.run,
                NAME,
                RRF_RT_REG_SZ,
                None,
                Some(found.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        status.is_ok() && found == self.command
    }

    /// Off removes the entry also when it belongs to another copy of Token
    /// Huddle, as in Electron. Best effort: the menu shows what came of it.
    pub fn set(&self, on: bool) {
        // SAFETY: the data pointer and its size in bytes are those of `command`.
        unsafe {
            if on {
                let _ = RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &self.run,
                    NAME,
                    REG_SZ.0,
                    Some(self.command.as_ptr().cast()),
                    size_of_val(&self.command[..]) as u32,
                );
            } else {
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &self.run, NAME);
            }
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &self.approved, NAME);
        }
    }
}
