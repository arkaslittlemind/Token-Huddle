//! The options menu on Tauri's mock runtime: the native menu that opens, and
//! what its clicks do. The tray icon itself is checked by hand.

use std::{
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use huddle_core::snapshot::Launch;
use serde_json::Value;
use tauri::{
    App, Listener, Manager,
    menu::{MenuItemKind, Submenu},
    test::{MockRuntime, mock_builder},
};
use token_huddle::{refresh::Refresher, tray};

/// A refresh runs on its own thread, so its update arrives a little later.
const WAIT: Duration = Duration::from_secs(10);

struct Huddle {
    app: App<MockRuntime>,
    dir: tempfile::TempDir,
}

impl Huddle {
    /// With the widget hidden; `with_widget` shows it.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let app = token_huddle::builder_with(
            mock_builder(),
            dir.path().join("settings.json"),
            Launch {
                demo: true,
                force_local: false,
            },
            // No probing for tools on the developer's machine.
            Refresher::new(Vec::new()),
        )
        .build(tauri::generate_context!())
        .unwrap();
        Self { app, dir }
    }

    fn with_widget() -> Self {
        let huddle = Self::new();
        huddle.click("Show widget");
        huddle
    }

    fn items(&self) -> Vec<MenuItemKind<MockRuntime>> {
        tray::menu(self.app.handle()).unwrap().items().unwrap()
    }

    fn labels(&self) -> Vec<String> {
        self.items().iter().map(text).collect()
    }

    fn submenu(&self, label: &str) -> Submenu<MockRuntime> {
        self.items()
            .iter()
            .filter_map(|item| item.as_submenu().cloned())
            .find(|submenu| submenu.text().unwrap() == label)
            .unwrap()
    }

    fn checked_in(&self, group: &str) -> Vec<String> {
        self.submenu(group)
            .items()
            .unwrap()
            .iter()
            .filter(|item| item.as_check_menuitem_unchecked().is_checked().unwrap())
            .map(text)
            .collect()
    }

    fn is_checked(&self, label: &str) -> bool {
        self.items()
            .iter()
            .find(|item| text(item) == label)
            .unwrap()
            .as_check_menuitem_unchecked()
            .is_checked()
            .unwrap()
    }

    /// Clicks the item in a newly built menu, as the native menu reports it: by its id.
    fn click(&self, label: &str) {
        let mut items = self.items();
        for group in ["Theme", "Style", "Size"] {
            items.extend(self.submenu(group).items().unwrap());
        }
        let item = items.iter().find(|item| text(item) == label).unwrap();
        tray::click(self.app.handle(), item.id().as_ref());
    }

    fn settings_file(&self) -> PathBuf {
        self.dir.path().join("settings.json")
    }

    fn saved(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.settings_file()).unwrap()).unwrap()
    }

    /// The states pushed to the widget from now on.
    fn updates(&self) -> mpsc::Receiver<Value> {
        let (send, receive) = mpsc::channel();
        self.app.listen_any("huddle:update", move |event| {
            let _ = send.send(serde_json::from_str(event.payload()).unwrap());
        });
        receive
    }
}

fn text(item: &MenuItemKind<MockRuntime>) -> String {
    match item {
        MenuItemKind::MenuItem(item) => item.text(),
        MenuItemKind::Submenu(item) => item.text(),
        MenuItemKind::Check(item) => item.text(),
        MenuItemKind::Predefined(_) => Ok("---".to_owned()),
        MenuItemKind::Icon(item) => item.text(),
    }
    .unwrap()
}

#[test]
fn the_native_menu_has_every_item_in_order() {
    assert_eq!(
        Huddle::with_widget().labels(),
        [
            // Nothing registered the hotkey here, so the menu reports the failure.
            "Hotkey Ctrl+Alt+H is in use by another app",
            "Hide widget",
            "Refresh now",
            "Settings…",
            "---",
            "Compact view",
            "Theme",
            "Style",
            "Size",
            "Local files only (do not ask Codex for live limits)",
            "Start with Windows",
            "Automatically check for updates",
            "---",
            "Quit Token Huddle",
        ]
    );
}

#[test]
fn the_menu_shows_and_hides_the_widget() {
    let huddle = Huddle::new();
    assert_eq!(huddle.labels()[1], "Show widget");
    assert!(huddle.app.get_webview_window("widget").is_none());

    huddle.click("Show widget");

    assert_eq!(huddle.labels()[1], "Hide widget");
    let until = Instant::now() + WAIT;
    while huddle.app.get_webview_window("widget").is_none() {
        assert!(Instant::now() < until, "the widget's window did not open");
        thread::sleep(Duration::from_millis(10));
    }

    huddle.click("Hide widget");

    assert_eq!(huddle.labels()[1], "Show widget");
}

#[test]
fn an_appearance_click_is_checked_alone_saved_and_pushed() {
    let huddle = Huddle::with_widget();
    let updates = huddle.updates();

    for (group, key, label, value) in [
        ("Theme", "theme", "Light", Value::from("light")),
        ("Theme", "theme", "Light", Value::from("light")),
        ("Style", "style", "Translucent", Value::from("translucent")),
        ("Size", "size", "130%", Value::from(130)),
        ("Theme", "theme", "Dark", Value::from("dark")),
        ("Size", "size", "115%", Value::from(115)),
    ] {
        huddle.click(label);

        assert_eq!(huddle.checked_in(group), [label]);
        for group in ["Theme", "Style", "Size"] {
            assert_eq!(huddle.checked_in(group).len(), 1, "{group}");
        }
        assert_eq!(huddle.saved()[key], value);
        assert_eq!(updates.try_recv().unwrap()[key], value);
    }
}

#[test]
fn compact_view_is_toggled_saved_and_pushed() {
    let huddle = Huddle::with_widget();
    let updates = huddle.updates();

    for on in [true, false] {
        huddle.click("Compact view");

        assert_eq!(huddle.is_checked("Compact view"), on);
        assert_eq!(huddle.saved()["compact"], on);
        assert_eq!(updates.try_recv().unwrap()["compact"], on);
    }
}

#[test]
fn local_files_only_is_saved_and_reads_the_tools_again() {
    let huddle = Huddle::with_widget();
    let updates = huddle.updates();

    huddle.click("Local files only (do not ask Codex for live limits)");

    assert!(huddle.is_checked("Local files only (do not ask Codex for live limits)"));
    assert_eq!(huddle.saved()["localOnly"], true);
    let update = updates.recv_timeout(WAIT).unwrap();
    assert_eq!(update["localOnly"], true);
    assert_eq!(update["ready"], true, "the first refresh has run");
}

#[test]
fn refresh_now_fills_the_cards_without_writing_settings() {
    let huddle = Huddle::with_widget();
    let updates = huddle.updates();

    huddle.click("Refresh now");

    let update = updates.recv_timeout(WAIT).unwrap();
    assert_eq!(update["providers"].as_array().unwrap().len(), 3);
    assert!(!huddle.settings_file().exists());
}

#[test]
fn the_update_check_switch_is_saved() {
    let huddle = Huddle::with_widget();
    assert!(huddle.is_checked("Automatically check for updates"));

    huddle.click("Automatically check for updates");

    assert!(!huddle.is_checked("Automatically check for updates"));
    assert_eq!(huddle.saved()["checkUpdates"], false);
}
