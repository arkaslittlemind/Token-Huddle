//! "Start with Windows" in the options menu, on Tauri's mock runtime with a
//! throwaway registry key. `reg.exe` prepares the key and reads the result.
#![cfg(windows)]

use std::{
    path::Path,
    process::{Command, Output},
};

use huddle_core::snapshot::Launch;
use tauri::{
    App, Manager,
    test::{MockRuntime, mock_builder},
};
use token_huddle::{login_item::LoginItem, refresh::Refresher, tray};

const NAME: &str = "com.arkaslittlemind.tokenhuddle";
const EXE: &str = r"C:\Users\Jürgen 漢\AppData\Local\Token Huddle\token-huddle.exe";
/// What Electron 45.3.2 writes for that executable (`SetLoginItemSettings` in
/// shell/browser/browser_win.cc): the path in quotes and no arguments.
const COMMAND: &str = r#""C:\Users\Jürgen 漢\AppData\Local\Token Huddle\token-huddle.exe""#;
/// What Task Manager writes when the user turns an entry off there.
const DISABLED: &str = "0300000036A1D544496FDA01";

fn reg(args: &[&str]) -> Output {
    Command::new("reg").args(args).output().unwrap()
}

/// Stands in for `HKCU\Software\Microsoft\Windows\CurrentVersion`.
struct Registry(String);

impl Registry {
    fn new(test: &str) -> Self {
        Self(format!(
            r"Software\Token Huddle test {test} {}",
            std::process::id()
        ))
    }

    fn run(&self) -> String {
        format!(r"HKCU\{}\Run", self.0)
    }

    fn approved(&self) -> String {
        format!(r"HKCU\{}\Explorer\StartupApproved\Run", self.0)
    }

    fn write(key: &str, name: &str, kind: &str, data: &str) {
        let output = reg(&["add", key, "/v", name, "/t", kind, "/d", data, "/f"]);
        assert!(output.status.success(), "{output:?}");
    }

    fn has(key: &str, name: &str) -> bool {
        reg(&["query", key, "/v", name]).status.success()
    }

    /// Whether the entry is exactly this text. `reg query` would print it in
    /// the console's code page, so its search compares it instead.
    fn is_text(&self, data: &str) -> bool {
        let run = self.run();
        Self::has(&run, NAME)
            && reg(&["query", &run, "/f", data, "/d", "/e", "/c", "/t", "REG_SZ"])
                .status
                .success()
    }
}

impl Drop for Registry {
    fn drop(&mut self) {
        reg(&["delete", &format!(r"HKCU\{}", self.0), "/f"]);
    }
}

fn app(login_item: Option<LoginItem>) -> (App<MockRuntime>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let app = token_huddle::builder_with(
        mock_builder(),
        dir.path().join("settings.json"),
        Launch {
            demo: true,
            force_local: false,
        },
        Refresher::new(Vec::new()),
    )
    .build(tauri::generate_context!())
    .unwrap();
    if let Some(item) = login_item {
        app.manage(item);
    }
    (app, dir)
}

/// The item of a newly built menu: whether it can be clicked, and whether it is checked.
fn item(app: &App<MockRuntime>) -> (bool, bool) {
    let items = tray::menu(app.handle()).unwrap().items().unwrap();
    let item = items
        .iter()
        .filter_map(|item| item.as_check_menuitem())
        .find(|item| item.text().unwrap() == "Start with Windows")
        .unwrap();
    (item.is_enabled().unwrap(), item.is_checked().unwrap())
}

const CHECKED: (bool, bool) = (true, true);
const UNCHECKED: (bool, bool) = (true, false);

fn click(app: &App<MockRuntime>) {
    tray::click(app.handle(), "start-with-windows");
}

fn with_registry(test: &str) -> (Registry, App<MockRuntime>, tempfile::TempDir) {
    let registry = Registry::new(test);
    let (app, dir) = app(Some(LoginItem::at(&registry.0, Path::new(EXE))));
    (registry, app, dir)
}

#[test]
fn a_click_writes_the_entry_of_electron_and_the_next_one_removes_it() {
    let (registry, app, dir) = with_registry("click");
    let run = registry.run();
    Registry::write(&run, "Another program", "REG_SZ", "other.exe");
    assert_eq!(item(&app), UNCHECKED);

    click(&app);

    assert!(registry.is_text(COMMAND));
    assert_eq!(item(&app), CHECKED);

    click(&app);

    assert!(!Registry::has(&run, NAME));
    assert_eq!(item(&app), UNCHECKED);
    assert!(Registry::has(&run, "Another program"));
    assert!(!dir.path().join("settings.json").exists(), "not a setting");
}

#[test]
fn the_menu_shows_what_the_registry_says_now() {
    let (registry, app, _dir) = with_registry("now");

    Registry::write(&registry.run(), NAME, "REG_SZ", COMMAND);
    assert_eq!(item(&app), CHECKED);

    reg(&["delete", &registry.run(), "/v", NAME, "/f"]);
    assert_eq!(item(&app), UNCHECKED);
}

/// Electron's `openAtLogin` compares the whole text.
#[test]
fn an_entry_for_anything_else_is_unchecked_and_a_click_replaces_it() {
    let (registry, app, _dir) = with_registry("other");
    for other in [
        r#""C:\Portable\Token-Huddle-0.1.4-portable.exe""#.to_owned(),
        format!("{COMMAND} --demo"),
        EXE.to_owned(),
        COMMAND.to_uppercase(),
    ] {
        Registry::write(&registry.run(), NAME, "REG_SZ", &other);
        assert_eq!(item(&app), UNCHECKED, "{other}");

        click(&app);

        assert!(registry.is_text(COMMAND), "{other}");
        assert_eq!(item(&app), CHECKED, "{other}");
    }
}

/// Electron's `openAtLogin` does not look at Task Manager's switch either.
#[test]
fn an_entry_turned_off_in_task_manager_stays_checked_until_it_is_removed() {
    let (registry, app, _dir) = with_registry("approved");
    let (run, approved) = (registry.run(), registry.approved());
    Registry::write(&run, NAME, "REG_SZ", COMMAND);
    Registry::write(&approved, NAME, "REG_BINARY", DISABLED);
    Registry::write(&approved, "Another program", "REG_BINARY", DISABLED);
    assert_eq!(item(&app), CHECKED);

    click(&app);

    assert!(!Registry::has(&run, NAME));
    assert!(!Registry::has(&approved, NAME));

    // One that was left behind must not keep a new entry turned off.
    Registry::write(&approved, NAME, "REG_BINARY", DISABLED);
    click(&app);

    assert!(registry.is_text(COMMAND));
    assert!(!Registry::has(&approved, NAME));
    assert!(Registry::has(&approved, "Another program"));
}

#[test]
fn without_a_login_item_the_menu_item_is_off_and_does_nothing() {
    let (app, _dir) = app(None);

    click(&app);

    assert_eq!(item(&app), (false, false));
}

/// Tests are debug builds, so no test can reach the real `Run` key this way.
#[test]
fn a_debug_build_has_no_login_item() {
    assert!(LoginItem::installed().is_none());
}
