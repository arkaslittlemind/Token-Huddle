//! How WebView2 runs. Its processes need most of the app's memory, and the
//! release gate allows half of what Electron used (GitHub issues 15 and 51).

use tauri::{Runtime, WebviewWindow};

/// For every window: windows that share a data folder must have the same
/// arguments. The processor draws the pages, which is enough for a small card
/// and saves the graphics memory. The features are off in every Tauri app; to
/// set an argument is to set them too.
pub(crate) const BROWSER_ARGS: &str =
    "--disable-gpu --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";

/// Asks WebView2 to give back what the page does not use now. A runtime that
/// is too old for this just uses more.
#[cfg(windows)]
pub(crate) fn use_little_memory<R: Runtime>(window: &WebviewWindow<R>) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, ICoreWebView2_19,
    };
    use windows::core::Interface;

    let _ = window.with_webview(|webview| {
        let set = || -> windows::core::Result<()> {
            // SAFETY: this runs on the main thread, which owns the webview.
            unsafe {
                let webview: ICoreWebView2_19 = webview.controller().CoreWebView2()?.cast()?;
                webview.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW)
            }
        };
        let _ = set();
    });
}

#[cfg(not(windows))]
pub(crate) fn use_little_memory<R: Runtime>(_window: &WebviewWindow<R>) {}
