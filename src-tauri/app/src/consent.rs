//! The dialog that shows the change Connect makes in another tool's settings,
//! before it is made. The same Windows task dialog as Electron's message box,
//! which Tauri's dialog plugin cannot show: it has no heading of its own.

use huddle_core::settings_window::Consent;
use tauri::{Runtime, WebviewWindow};

type Ask = dyn Fn(&Consent) -> Result<bool, String> + Send + Sync;

/// Replaces the dialog when it is managed by the app; for the tests.
pub struct ConsentDialog(pub Box<Ask>);

/// Whether the user agrees. The dialog is in front of `window`, which takes no
/// input meanwhile. Blocks until it is closed, so never call it on the main
/// thread. An error means that nobody was asked.
#[cfg(windows)]
pub(crate) fn ask<R: Runtime>(
    window: &WebviewWindow<R>,
    consent: &Consent,
) -> Result<bool, String> {
    let owner = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
    let consent = consent.clone();
    crate::apartment::run(move || show(owner, &consent)).map_err(|error| error.message())
}

#[cfg(windows)]
fn show(owner: isize, consent: &Consent) -> windows::core::Result<bool> {
    use windows::{
        Win32::{
            Foundation::HWND,
            UI::Controls::{
                TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_INFORMATION_ICON,
                TDCBF_CANCEL_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION,
                TDF_POSITION_RELATIVE_TO_WINDOW, TDF_USE_COMMAND_LINKS, TaskDialogIndirect,
            },
        },
        core::{HSTRING, PCWSTR},
    };

    const CONNECT: i32 = 100;
    /// In dialog units, which follow the size of the text. Room for the longest
    /// word that huddle-core leaves on one line, also in capitals.
    const WIDTH: u32 = 360;

    let connect = HSTRING::from("Connect");
    let buttons = [TASKDIALOG_BUTTON {
        nButtonID: CONNECT,
        pszButtonText: PCWSTR(connect.as_ptr()),
    }];
    let title = HSTRING::from(consent.title);
    let message = HSTRING::from(&consent.message);
    let detail = HSTRING::from(&consent.detail);
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: HWND(owner as *mut _),
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION
            | TDF_POSITION_RELATIVE_TO_WINDOW
            | TDF_USE_COMMAND_LINKS,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        Anonymous1: TASKDIALOGCONFIG_0 {
            pszMainIcon: TD_INFORMATION_ICON,
        },
        pszMainInstruction: PCWSTR(message.as_ptr()),
        pszContent: PCWSTR(detail.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: CONNECT,
        cxWidth: WIDTH,
        ..Default::default()
    };
    let mut clicked = 0;
    // SAFETY: the texts and the buttons outlive the call, which returns once
    // the dialog is closed.
    unsafe { TaskDialogIndirect(&config, Some(&mut clicked), None, None) }?;
    // Esc and the close button count as Cancel.
    Ok(clicked == CONNECT)
}
