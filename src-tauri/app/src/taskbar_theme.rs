//! The light or dark theme of the Windows taskbar, which the tray icon follows,
//! and the size of its icons.
//! It is separate from the app theme, and Tauri's theme event follows only that.
//! Also the app theme, for when there is no window to ask.

use windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, WPARAM},
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON, WM_NCDESTROY, WM_SETTINGCHANGE},
        },
    },
    core::{PCWSTR, w},
};

/// Any value that no other subclass of the same window uses.
const SUBCLASS_ID: usize = 0x7468_0013;

type OnChange = Box<dyn Fn()>;

/// Light unless Windows says otherwise, as in Electron.
pub fn is_light() -> bool {
    setting_is_light(w!("SystemUsesLightTheme"))
}

/// The Windows app mode.
pub fn apps_are_light() -> bool {
    setting_is_light(w!("AppsUseLightTheme"))
}

fn setting_is_light(name: PCWSTR) -> bool {
    let mut light: u32 = 1;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the out pointers are a DWORD and its size, as RRF_RT_REG_DWORD needs.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        )
    };
    status != ERROR_SUCCESS || light != 0
}

/// The width of a tray icon in pixels: 16 at 100% scaling.
pub fn small_icon_size() -> i32 {
    // SAFETY: takes no pointers.
    unsafe { GetSystemMetrics(SM_CXSMICON) }
}

/// Calls `on_change` each time Windows announces new theme colours, until the
/// window is destroyed. `hwnd` must be a top-level window of this thread: only
/// those get the broadcast.
///
/// `on_change` runs inside the window procedure, so it must not call back into
/// the owner of the window.
pub fn watch(hwnd: isize, on_change: impl Fn() + 'static) {
    let data: *mut OnChange = Box::into_raw(Box::new(Box::new(on_change)));
    // SAFETY: `data` stays valid until WM_NCDESTROY, where the subclass frees it.
    unsafe {
        if !SetWindowSubclass(HWND(hwnd as _), Some(subclass), SUBCLASS_ID, data as usize).as_bool()
        {
            drop(Box::from_raw(data));
        }
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    let data = data as *mut OnChange;
    // SAFETY: `data` comes from `watch`, and a WM_SETTINGCHANGE has null or a
    // zero-terminated wide string in `lparam`.
    unsafe {
        match msg {
            WM_SETTINGCHANGE if is_text(lparam.0 as *const u16, "ImmersiveColorSet") => (*data)(),
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID);
                drop(Box::from_raw(data));
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }
}

/// # Safety
/// `wide` is null or points to a zero-terminated string.
unsafe fn is_text(wide: *const u16, expected: &str) -> bool {
    !wide.is_null()
        && expected
            .encode_utf16()
            .chain([0])
            .enumerate()
            // SAFETY: `all` stops at the first difference, so never past the terminator.
            .all(|(i, unit)| unsafe { *wide.add(i) } == unit)
}
