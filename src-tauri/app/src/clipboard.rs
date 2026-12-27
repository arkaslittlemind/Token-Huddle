//! Puts text on the Windows clipboard, for "Copy prefix".

use tauri::{Runtime, WebviewWindow};

type Write = dyn Fn(&str) -> Result<(), String> + Send + Sync;

/// Replaces the clipboard when it is managed by the app; for the tests.
pub struct Clipboard(pub Box<Write>);

/// `window` becomes the owner of the clipboard, which Windows requires for new
/// data. The clipboard can be in use by another program, so this tries for a
/// moment; never call it on the main thread.
#[cfg(windows)]
pub(crate) fn write<R: Runtime>(window: &WebviewWindow<R>, text: &str) -> Result<(), String> {
    use std::{thread::sleep, time::Duration};
    use windows::Win32::System::DataExchange::{CloseClipboard, OpenClipboard};

    let owner = window.hwnd().map_err(|error| error.to_string())?;
    let mut tries = 10;
    // SAFETY: a plain call with the handle of an open window.
    while let Err(error) = unsafe { OpenClipboard(Some(owner)) } {
        tries -= 1;
        if tries == 0 {
            return Err(format!("Could not copy the prefix: {}", error.message()));
        }
        sleep(Duration::from_millis(20));
    }
    let result = put(text);
    // SAFETY: this thread opened it above.
    let _ = unsafe { CloseClipboard() };
    result.map_err(|error| format!("Could not copy the prefix: {}", error.message()))
}

/// Replaces what is on the clipboard, which this thread has open.
#[cfg(windows)]
fn put(text: &str) -> windows::core::Result<()> {
    use windows::Win32::{
        Foundation::{GlobalFree, HANDLE},
        System::{
            DataExchange::{EmptyClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    };
    const CF_UNICODETEXT: u32 = 13;

    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: the memory is as long as the text, and Windows owns it once
    // SetClipboardData succeeds; until then it is freed here.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(&text[..]))?;
        let target = GlobalLock(memory).cast::<u16>();
        let result = if target.is_null() {
            Err(windows::core::Error::from_thread())
        } else {
            target.copy_from_nonoverlapping(text.as_ptr(), text.len());
            let _ = GlobalUnlock(memory);
            EmptyClipboard().and_then(|()| SetClipboardData(CF_UNICODETEXT, Some(HANDLE(memory.0))))
        };
        if result.is_err() {
            let _ = GlobalFree(Some(memory));
        }
        result.map(|_| ())
    }
}

/// Only Windows ships.
#[cfg(not(windows))]
pub(crate) fn write<R: Runtime>(_: &WebviewWindow<R>, _: &str) -> Result<(), String> {
    Err("Copying works on Windows only for now.".into())
}
