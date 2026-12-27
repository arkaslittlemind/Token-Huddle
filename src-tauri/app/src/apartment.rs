//! A thread for the Windows dialogs. The folder dialog needs a single-threaded
//! apartment. The task dialog opens without one, but then UI Automation, which
//! screen readers use, found its text only the first time.

use windows::{
    Win32::{
        Foundation::E_FAIL,
        System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
        },
    },
    core::Result,
};

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: made only after CoInitializeEx succeeded on this thread.
        unsafe { CoUninitialize() }
    }
}

/// Runs `work` on a new thread and waits for it.
pub(crate) fn run<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let thread = std::thread::spawn(move || {
        // SAFETY: a new thread, so nothing else has set its apartment.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
        let _apartment = Apartment;
        work()
    });
    thread.join().unwrap_or_else(|_| Err(E_FAIL.into()))
}
