use std::{sync::mpsc, time::Duration};

use huddle_core::debounce::debounce;

#[test]
fn a_burst_of_calls_runs_the_action_once_after_the_last() {
    let (ran, runs) = mpsc::channel();
    let call = debounce(Duration::from_millis(200), move || ran.send(()).unwrap());

    for _ in 0..20 {
        call();
    }

    runs.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(runs.recv_timeout(Duration::from_millis(600)).is_err());

    call();
    runs.recv_timeout(Duration::from_secs(10)).unwrap();
}
