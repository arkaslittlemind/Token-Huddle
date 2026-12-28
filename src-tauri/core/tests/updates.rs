//! Ported from test/updates.test.js. updates_parity.rs compares every state
//! with what updates.js itself gives.

use huddle_core::updates::{
    Action, Event, Options, State, View, is_valid_version, present, release_url, should_check,
};

const INSTALLED: Options = Options {
    packaged: true,
    portable: false,
    demo: false,
    enabled: true,
};
const PORTABLE: Options = Options {
    portable: true,
    ..INSTALLED
};
const SWITCHED_OFF: Options = Options {
    enabled: false,
    ..INSTALLED
};
const FROM_SOURCE: Options = Options {
    packaged: false,
    ..INSTALLED
};

const CHECKING: Event = Event::Checking { manual: false };
const MANUAL: Event = Event::Checking { manual: true };

fn available(version: &str) -> Event {
    Event::Available {
        version: version.into(),
    }
}

fn progress(percent: f64) -> Event {
    Event::Progress { percent }
}

fn after(state: &State, events: impl IntoIterator<Item = Event>) -> State {
    events
        .into_iter()
        .fold(state.clone(), |state, event| state.reduce(&event))
}

/// Runs a list of events from the initial state.
fn run(events: impl IntoIterator<Item = Event>) -> State {
    after(&State::default(), events)
}

fn quiet(status: &str) -> View {
    View {
        label: None,
        clickable: false,
        status: status.into(),
        action: None,
    }
}

fn busy(label: &str, status: &str) -> View {
    View {
        label: Some(label.into()),
        ..quiet(status)
    }
}

fn offer(label: &str, status: &str, action: Action) -> View {
    View {
        clickable: true,
        action: Some(action),
        ..busy(label, status)
    }
}

#[test]
fn only_plain_and_pre_release_versions_are_valid() {
    for ok in ["0.1.0", "1.20.300", "0.1.0-rc.2", "2.0.0-beta-1"] {
        assert!(is_valid_version(ok), "{ok}");
    }
    let long = format!("0.1.0-{}", "a".repeat(80));
    for bad in [
        "",
        "v0.1.0",
        "0.1",
        "0.1.0.4",
        "0.1.0-",
        "0.1.0-rc 2",
        "0.1.0/../x",
        "0.1.0<script>",
        "0.1.0-.",
        "0.1.0+1",
        "0.1.0\n",
        "٠.1.0",
        "..",
        &long,
    ] {
        assert!(!is_valid_version(bad), "{bad}");
    }
}

#[test]
fn a_check_needs_the_packaged_app_the_switch_on_and_no_demo() {
    let demo = Options {
        demo: true,
        ..INSTALLED
    };
    assert!(should_check(INSTALLED, false));
    assert!(!should_check(FROM_SOURCE, false));
    assert!(!should_check(SWITCHED_OFF, false));
    assert!(!should_check(demo, false));
}

#[test]
fn an_explicit_check_works_with_automatic_checks_off_but_never_in_source_or_demo_mode() {
    let source = Options {
        packaged: false,
        ..SWITCHED_OFF
    };
    let demo = Options {
        demo: true,
        ..SWITCHED_OFF
    };
    assert!(should_check(SWITCHED_OFF, true));
    assert!(!should_check(source, true));
    assert!(!should_check(demo, true));
}

#[test]
fn manual_checks_show_their_result_and_install_action_with_automatic_checks_off() {
    let portable = Options {
        portable: true,
        ..SWITCHED_OFF
    };
    let checking = run([MANUAL]);
    assert_eq!(
        present(&checking, SWITCHED_OFF).status,
        "Checking for updates."
    );
    let none = after(&checking, [Event::NotAvailable]);
    assert_eq!(
        present(&none, SWITCHED_OFF).status,
        "Token Huddle is up to date."
    );
    let found = after(&checking, [available("0.2.0")]);
    assert_eq!(present(&found, SWITCHED_OFF).action, Some(Action::Install));
    assert_eq!(present(&found, portable).action, Some(Action::OpenRelease));
    let failed = after(&found, [Event::InstallClicked, Event::Error]);
    assert_eq!(present(&failed, SWITCHED_OFF).action, Some(Action::Install));
    assert_eq!(after(&found, [CHECKING]), run([CHECKING]));
}

#[test]
fn failed_manual_checks_show_a_retry_message_and_can_be_checked_again() {
    let failed = run([MANUAL, Event::Error]);
    assert_eq!(
        present(&failed, SWITCHED_OFF),
        quiet("Could not check for updates. Try again.")
    );
    let retry = after(&failed, [MANUAL]);
    assert_eq!(
        present(&retry, SWITCHED_OFF).status,
        "Checking for updates."
    );
    assert_eq!(after(&retry, [Event::Disabled]), State::default());
}

#[test]
fn a_version_that_fails_the_check_is_a_quiet_error_and_is_never_kept() {
    let state = run([available("0.2.0\"><img>")]);
    assert_eq!(state, run([CHECKING, Event::Error]));
    assert!(!format!("{state:?}").contains("img"));
    assert_eq!(present(&state, INSTALLED), quiet(""));
}

#[test]
fn an_install_runs_from_available_through_downloading_to_ready() {
    let downloading = run([available("0.2.0"), Event::InstallClicked]);
    let label = |percent: f64| present(&after(&downloading, [progress(percent)]), INSTALLED).label;
    for (percent, shown) in [
        (41.6, 42),
        (140.0, 100),
        (-3.0, 0),
        (f64::NAN, 0),
        (f64::INFINITY, 0),
    ] {
        let expected = format!("Downloading update 0.2.0 ({shown}%)");
        assert_eq!(label(percent), Some(expected), "{percent}");
    }
    assert_eq!(downloading.version(), Some("0.2.0"));
    let ready = after(&downloading, [Event::Downloaded]);
    assert!(ready.is_busy());
    assert_eq!(ready.version(), Some("0.2.0"));
}

#[test]
fn events_that_do_not_fit_the_current_state_change_nothing() {
    let none = run([Event::NotAvailable]);
    for event in [Event::InstallClicked, progress(50.0), Event::Downloaded] {
        assert_eq!(after(&none, [event]), none);
    }
    // A background check never interrupts an install the user started.
    let downloading = run([available("0.2.0"), Event::InstallClicked]);
    for event in [CHECKING, Event::NotAvailable, available("0.3.0")] {
        assert_eq!(after(&downloading, [event]), downloading);
    }
}

#[test]
fn an_error_during_an_install_the_user_started_is_remembered_with_its_version() {
    let downloading = run([available("0.2.0"), Event::InstallClicked]);
    let failed = after(&downloading, [progress(42.0), Event::Error]);
    assert_eq!(failed.version(), Some("0.2.0"));
    // The user can try again from the failed state, and a second report changes nothing.
    assert_eq!(after(&failed, [Event::InstallClicked]), downloading);
    assert_eq!(after(&failed, [Event::Error]), failed);
    assert_eq!(run([CHECKING, Event::Error]).version(), None);
}

#[test]
fn turning_checks_off_resets_the_state_but_not_an_install_the_user_started() {
    let found = run([available("0.2.0")]);
    assert_eq!(after(&found, [Event::Disabled]), State::default());
    let downloading = after(&found, [Event::InstallClicked]);
    assert_eq!(after(&downloading, [Event::Disabled]), downloading);
    assert!(downloading.is_busy());
    assert!(!found.is_busy());
}

#[test]
fn progress_that_rounds_to_the_same_percent_changes_nothing() {
    let downloading = run([available("0.2.0"), Event::InstallClicked, progress(42.0)]);
    assert_eq!(after(&downloading, [progress(42.3)]), downloading);
}

#[test]
fn the_tray_and_settings_offer_the_install_then_show_progress_also_with_checks_turned_off() {
    let found = run([available("0.2.0")]);
    assert_eq!(
        present(&found, INSTALLED),
        offer(
            "Install update 0.2.0",
            "Version 0.2.0 is available.",
            Action::Install
        )
    );
    let downloading = after(&found, [Event::InstallClicked, progress(42.0)]);
    let ready = after(&downloading, [Event::Downloaded, Event::Disabled]);
    for options in [INSTALLED, SWITCHED_OFF] {
        assert_eq!(
            present(&downloading, options),
            busy(
                "Downloading update 0.2.0 (42%)",
                "Downloading version 0.2.0."
            )
        );
        assert_eq!(
            present(&ready, options),
            busy(
                "Restarting to install 0.2.0",
                "Restarting to install version 0.2.0."
            )
        );
    }
}

#[test]
fn disabled_checks_keep_every_non_busy_state_quiet() {
    let found = run([available("0.2.0")]);
    for state in [
        State::default(),
        run([CHECKING]),
        run([Event::NotAvailable]),
        run([CHECKING, Event::Error]),
        after(&found, [Event::InstallClicked, Event::Error]),
        found,
    ] {
        for options in [INSTALLED, PORTABLE] {
            let options = Options {
                enabled: false,
                ..options
            };
            assert_eq!(present(&state, options), quiet("Update checks are off."));
        }
    }
}

#[test]
fn an_unpackaged_app_keeps_its_explanation_even_with_a_busy_update_state() {
    let downloading = run([available("0.2.0"), Event::InstallClicked]);
    let ready = after(&downloading, [Event::Downloaded]);
    for state in [State::default(), downloading, ready] {
        assert_eq!(
            present(&state, FROM_SOURCE),
            quiet("Updates are checked only in the installed and portable app.")
        );
    }
}

#[test]
fn the_portable_build_links_to_the_download_and_never_installs() {
    assert_eq!(
        present(&run([available("0.2.0")]), PORTABLE),
        offer(
            "Download 0.2.0",
            "Version 0.2.0 is available. The portable app cannot update itself: download the new version.",
            Action::OpenRelease,
        )
    );
}

#[test]
fn a_background_check_error_shows_nothing_and_a_failed_install_offers_a_retry() {
    let check = run([CHECKING, Event::Error]);
    assert_eq!(present(&check, INSTALLED), quiet(""));
    let install = run([available("0.2.0"), Event::InstallClicked, Event::Error]);
    assert_eq!(
        present(&install, INSTALLED),
        offer(
            "Install update 0.2.0",
            "Update failed. Try again from the tray or Settings.",
            Action::Install
        )
    );
}

#[test]
fn quiet_states_have_a_status_line_but_no_tray_item() {
    assert_eq!(
        present(&run([CHECKING]), INSTALLED),
        quiet("Checking for updates.")
    );
    assert_eq!(
        present(&run([Event::NotAvailable]), INSTALLED),
        quiet("Token Huddle is up to date.")
    );
    assert_eq!(present(&State::default(), INSTALLED), quiet(""));
}

#[test]
fn the_release_page_is_of_this_project_and_only_for_a_valid_version() {
    assert_eq!(
        release_url("0.2.0").as_deref(),
        Some("https://github.com/arkaslittlemind/token-huddle/releases/tag/v0.2.0")
    );
    assert_eq!(release_url("0.2.0/../../evil"), None);
}
