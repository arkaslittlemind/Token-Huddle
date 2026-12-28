//! Ends the app with a message of its own when there is no WebView2 runtime.
//! Tauri's message does not say which app has the problem.

use std::process;

use huddle_core::missing_webview::{DETAIL, HEADING, LINK, TITLE};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, S_OK, WPARAM},
        UI::{
            Controls::{
                TASKDIALOG_NOTIFICATIONS, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_ERROR_ICON,
                TDCBF_CLOSE_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION, TDF_ENABLE_HYPERLINKS,
                TDF_SIZE_TO_CONTENT, TDN_HYPERLINK_CLICKED, TaskDialogIndirect,
            },
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            Shell::ShellExecuteW,
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HRESULT, HSTRING, PCWSTR, Result, w},
};

/// Call it before the app starts. It only asks Windows for the runtime's
/// version, as Tauri does too, and makes no network call.
pub fn exit_if_missing() {
    if tauri::webview_version().is_err() {
        let _ = crate::apartment::run(show);
        process::exit(1);
    }
}

fn show() -> Result<()> {
    let title = HSTRING::from(TITLE);
    let heading = HSTRING::from(HEADING);
    let detail = HSTRING::from(DETAIL);
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_ENABLE_HYPERLINKS | TDF_SIZE_TO_CONTENT,
        dwCommonButtons: TDCBF_CLOSE_BUTTON,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        Anonymous1: TASKDIALOGCONFIG_0 {
            pszMainIcon: TD_ERROR_ICON,
        },
        pszMainInstruction: PCWSTR(heading.as_ptr()),
        pszContent: PCWSTR(detail.as_ptr()),
        pfCallback: Some(notified),
        ..Default::default()
    };
    // SAFETY: the texts outlive the call, which returns once the dialog is
    // closed. Tauri has not made the process DPI aware yet, and without that
    // Windows stretches the dialog, which blurs it.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        TaskDialogIndirect(&config, None, None, None)
    }
}

/// Opens the download page in the browser when the user clicks the link.
unsafe extern "system" fn notified(
    _dialog: HWND,
    what: TASKDIALOG_NOTIFICATIONS,
    _wparam: WPARAM,
    _lparam: LPARAM,
    _data: isize,
) -> HRESULT {
    if what == TDN_HYPERLINK_CLICKED {
        let link = HSTRING::from(LINK);
        // SAFETY: a plain call; the text outlives it.
        unsafe { ShellExecuteW(None, w!("open"), &link, None, None, SW_SHOWNORMAL) };
    }
    S_OK
}
