//! Runs an action once, after a burst of calls has ended.

use std::{
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

/// Every call restarts the wait; `action` runs on its own thread when `quiet`
/// has passed without one. The thread ends when the returned function is dropped.
pub fn debounce(quiet: Duration, action: impl Fn() + Send + 'static) -> impl Fn() + Send + Sync {
    let (called, calls) = mpsc::channel();
    thread::spawn(move || {
        while calls.recv().is_ok() {
            loop {
                match calls.recv_timeout(quiet) {
                    Ok(()) => {}
                    Err(RecvTimeoutError::Timeout) => break action(),
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    });
    move || {
        let _ = called.send(());
    }
}
