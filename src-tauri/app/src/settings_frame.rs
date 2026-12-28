//! Gives the settings window the size that Electron gave it. Tauri sets the
//! size of the page alone, and the frame around it has another size in DIPs at
//! each scaling. So this sets the size of the whole window, and Windows takes
//! the real frame off it.

use huddle_core::settings_window::{MIN_SIZE, SIZE, pixels};
use tauri::{Runtime, WebviewWindow};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            MINMAXINFO, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetWindowPos,
            WM_GETMINMAXINFO, WM_NCDESTROY,
        },
    },
};

const SUBCLASS_ID: usize = 0x5448_0049;

/// Sets the size for the scaling of the window's screen, and the smallest size
/// for every scaling.
pub(crate) fn fit<R: Runtime>(window: &WebviewWindow<R>) {
    let fitted = window.clone();
    let _ = window.run_on_main_thread(move || {
        let Ok(hwnd) = fitted.hwnd() else { return };
        let flags = SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER;
        // SAFETY: the window belongs to this thread, and `procedure` keeps no data.
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(procedure), SUBCLASS_ID, 0);
            let (width, height) = pixels(SIZE, GetDpiForWindow(hwnd));
            let _ = SetWindowPos(hwnd, None, 0, 0, width, height, flags);
        }
    });
}

/// Tauri has a smallest size too, but only for the page, and setting it again
/// after a change of scaling would restore a maximized window.
unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: Windows passes a MINMAXINFO with WM_GETMINMAXINFO.
    unsafe {
        if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(procedure), SUBCLASS_ID);
        }
        let result = DefSubclassProc(hwnd, message, wparam, lparam);
        if message == WM_GETMINMAXINFO {
            let (x, y) = pixels(MIN_SIZE, GetDpiForWindow(hwnd));
            (*(lparam.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x, y };
        }
        result
    }
}
