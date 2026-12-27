//! The Windows folder dialog, for the folder of an added account. Tauri's
//! dialog plugin has no option to show hidden folders, which Electron's dialog
//! does, and a tool's data folder can be hidden.

use tauri::{Runtime, WebviewWindow};

/// Replaces the dialog when it is managed by the app; for the tests.
pub struct FolderPicker(pub Box<dyn Fn() -> Option<String> + Send + Sync>);

#[cfg(windows)]
const TITLE: &str = "Choose the folder this account keeps its data in";

/// Shows the dialog in front of `window`, which takes no input meanwhile.
/// Blocks until the user has picked a folder or cancelled (`None`), so never
/// call it on the main thread.
#[cfg(windows)]
pub(crate) fn pick<R: Runtime>(window: &WebviewWindow<R>) -> Option<String> {
    let owner = window.hwnd().ok()?.0 as isize;
    // A new thread, because the dialog needs one that is a single-threaded apartment.
    std::thread::spawn(move || show(owner).ok())
        .join()
        .ok()
        .flatten()
}

#[cfg(windows)]
fn show(owner: isize) -> windows::core::Result<String> {
    use windows::{
        Win32::{
            Foundation::HWND,
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
            },
            UI::Shell::{
                FOS_FORCEFILESYSTEM, FOS_FORCESHOWHIDDEN, FOS_PICKFOLDERS, FileOpenDialog,
                IFileOpenDialog, SIGDN_FILESYSPATH,
            },
        },
        core::HSTRING,
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: made only after CoInitializeEx succeeded on this thread.
            unsafe { CoUninitialize() }
        }
    }

    // SAFETY: plain COM calls on this thread's own objects, which are released
    // before the apartment (declared first, so dropped last). The path is
    // copied before its memory is freed.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(&HSTRING::from(TITLE))?;
        let options = FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_FORCESHOWHIDDEN;
        dialog.SetOptions(dialog.GetOptions()? | options)?;
        // Cancel is an error here.
        dialog.Show(Some(HWND(owner as *mut _)))?;
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0 as *const _));
        Ok(text?)
    }
}

/// Only Windows ships.
#[cfg(not(windows))]
pub(crate) fn pick<R: Runtime>(_window: &WebviewWindow<R>) -> Option<String> {
    None
}
