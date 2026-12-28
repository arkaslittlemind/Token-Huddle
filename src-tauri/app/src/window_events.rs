//! What Tauri does not tell or do for the widget's window: the end of a drag,
//! a change of the screens, and moving and resizing in one step.
//!
//! Only Windows ships. The other version runs on Tauri's own events, and is
//! compiled on Windows too so that it keeps building.

#[cfg(windows)]
pub use hook::{is_dragged, set_bounds, watch};
#[cfg(not(windows))]
pub use portable::{is_dragged, set_bounds, watch};

#[cfg(windows)]
mod hook {
    use huddle_core::placement::Rect;
    use tauri::{Runtime, WebviewWindow};
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GUI_INMOVESIZE, GUITHREADINFO, GetGUIThreadInfo, GetWindowRect,
                GetWindowThreadProcessId, PostMessageW, SPI_SETWORKAREA, SWP_NOACTIVATE,
                SWP_NOOWNERZORDER, SWP_NOZORDER, SetWindowPos, WM_APP, WM_DISPLAYCHANGE,
                WM_DPICHANGED, WM_EXITSIZEMOVE, WM_NCDESTROY, WM_SETTINGCHANGE,
            },
        },
    };

    use crate::placement;

    const SUBCLASS_ID: usize = 0x5448_0018;
    // Posted to the window itself, so that placing starts after Tauri has
    // finished with the message that caused it.
    const DROPPED: u32 = WM_APP + 0x180;
    const SCREENS_CHANGED: u32 = WM_APP + 0x181;

    /// Places the widget again after a drag and after a change of the screens.
    /// Call it on the main thread.
    pub fn watch<R: Runtime>(window: &WebviewWindow<R>) {
        let Ok(hwnd) = window.hwnd() else { return };
        let data = Box::into_raw(Box::new(window.clone()));
        // SAFETY: the window belongs to this thread, and `data` lives until WM_NCDESTROY frees it.
        unsafe {
            if !SetWindowSubclass(hwnd, Some(procedure::<R>), SUBCLASS_ID, data as usize).as_bool()
            {
                drop(Box::from_raw(data));
                debug_assert!(false, "watch must run on the window's thread");
            }
        }
    }

    unsafe extern "system" fn procedure<R: Runtime>(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        data: usize,
    ) -> LRESULT {
        let window = data as *const WebviewWindow<R>;
        // SAFETY: `watch` passed `data`, and nothing uses it after WM_NCDESTROY.
        unsafe {
            let post = |message| {
                let _ = PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0));
            };
            match message {
                WM_EXITSIZEMOVE => post(DROPPED),
                WM_DISPLAYCHANGE | WM_DPICHANGED => post(SCREENS_CHANGED),
                WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => post(SCREENS_CHANGED),
                DROPPED => {
                    placement::dropped(&*window);
                    return LRESULT(0);
                }
                SCREENS_CHANGED => {
                    placement::keep_in_view(&*window);
                    return LRESULT(0);
                }
                WM_NCDESTROY => {
                    let _ = RemoveWindowSubclass(hwnd, Some(procedure::<R>), SUBCLASS_ID);
                    drop(Box::from_raw(window.cast_mut()));
                }
                _ => {}
            }
            DefSubclassProc(hwnd, message, wparam, lparam)
        }
    }

    pub fn is_dragged<R: Runtime>(window: &WebviewWindow<R>) -> bool {
        let Ok(hwnd) = window.hwnd() else {
            return false;
        };
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: both calls only read; `info` has its size set.
        unsafe {
            let thread = GetWindowThreadProcessId(hwnd, None);
            GetGUIThreadInfo(thread, &mut info).is_ok()
                && info.flags.contains(GUI_INMOVESIZE)
                && info.hwndMoveSize == hwnd
        }
    }

    /// In one call: as two, the bottom edge jumps while the widget grows upward.
    pub fn set_bounds<R: Runtime>(window: &WebviewWindow<R>, pixels: Rect) {
        let Ok(hwnd) = window.hwnd() else { return };
        // SAFETY: plain calls on a live window.
        unsafe {
            let place = || {
                SetWindowPos(
                    hwnd,
                    None,
                    pixels.x,
                    pixels.y,
                    pixels.width,
                    pixels.height,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER,
                )
            };
            // On the way to a screen with other scaling, Tauri rescales the
            // size, which was already right for that screen; so set it again.
            let mut now = RECT::default();
            if place().is_ok()
                && GetWindowRect(hwnd, &mut now).is_ok()
                && (now.right - now.left, now.bottom - now.top) != (pixels.width, pixels.height)
            {
                let _ = place();
            }
        }
    }
}

#[cfg_attr(windows, allow(dead_code))]
mod portable {
    use std::time::Duration;

    use huddle_core::{debounce::debounce, placement::Rect};
    use tauri::{PhysicalPosition, PhysicalSize, Runtime, WebviewWindow, WindowEvent};

    use crate::placement;

    /// A drag has ended when the window has not moved for this long.
    const QUIET: Duration = Duration::from_millis(250);

    pub fn watch<R: Runtime>(window: &WebviewWindow<R>) {
        let dropped = window.clone();
        let moved = debounce(QUIET, move || {
            let window = dropped.clone();
            let _ = dropped.run_on_main_thread(move || placement::dropped(&window));
        });
        let changed = window.clone();
        window.on_window_event(move |event| match event {
            WindowEvent::Moved(_) => moved(),
            WindowEvent::ScaleFactorChanged { .. } => placement::keep_in_view(&changed),
            _ => {}
        });
    }

    /// Not known here; a move by the drag restarts the wait for its end.
    pub fn is_dragged<R: Runtime>(_window: &WebviewWindow<R>) -> bool {
        false
    }

    pub fn set_bounds<R: Runtime>(window: &WebviewWindow<R>, pixels: Rect) {
        let _ = window.set_position(PhysicalPosition::new(pixels.x, pixels.y));
        let _ = window.set_size(PhysicalSize::new(
            pixels.width.max(0) as u32,
            pixels.height.max(0) as u32,
        ));
    }
}
