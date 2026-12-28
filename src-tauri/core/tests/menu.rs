// The menu of src/main/main.js `buildMenu()`, which has no JS test of its own.
use huddle_core::{
    menu::{self, Effect, Item, State},
    settings::Settings,
    updates::{self, Event, Options},
};

const INSTALLED: Options = Options {
    packaged: true,
    portable: false,
    demo: false,
    enabled: true,
};

fn build(settings: &Settings) -> Vec<Item> {
    menu::build(State {
        settings,
        widget_visible: true,
        hotkey_ready: true,
        open_at_login: Some(false),
        update: &updates::present(&updates::State::default(), INSTALLED),
    })
}

/// One line per item, submenus indented: `[x]` checked, `[ ]` unchecked, `(off)` disabled.
fn outline(items: &[Item]) -> Vec<String> {
    let off = |enabled: bool| if enabled { "" } else { " (off)" };
    items
        .iter()
        .flat_map(|item| match item {
            Item::Separator => vec!["---".to_owned()],
            Item::Action { label, enabled, .. } => vec![format!("{label}{}", off(*enabled))],
            Item::Check {
                label,
                enabled,
                checked,
                ..
            } => vec![format!(
                "[{}] {label}{}",
                if *checked { "x" } else { " " },
                off(*enabled)
            )],
            Item::Submenu { label, items } => std::iter::once((*label).to_owned())
                .chain(outline(items).into_iter().map(|line| format!("  {line}")))
                .collect(),
        })
        .collect()
}

/// The id behind a label, looked up in the menu as a click does.
fn id_of(items: &[Item], label: &str) -> String {
    fn find(items: &[Item], wanted: &str) -> Option<String> {
        items.iter().find_map(|item| match item {
            Item::Action { id, label, .. } | Item::Check { id, label, .. } if label == wanted => {
                Some(id.clone())
            }
            Item::Submenu { items, .. } => find(items, wanted),
            _ => None,
        })
    }
    find(items, label).unwrap_or_else(|| panic!("no menu item {label}"))
}

fn checked_in(items: &[Item], group: &str) -> Vec<String> {
    let Some(Item::Submenu { items, .. }) = items
        .iter()
        .find(|item| matches!(item, Item::Submenu { label, .. } if *label == group))
    else {
        panic!("no submenu {group}");
    };
    items
        .iter()
        .filter_map(|item| match item {
            Item::Check {
                label,
                checked: true,
                ..
            } => Some(label.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_menu_has_the_items_and_labels_of_electron_in_the_same_order() {
    assert_eq!(
        outline(&build(&Settings::default())),
        [
            "Show or hide: Ctrl+Alt+H (off)",
            "Hide widget",
            "Refresh now",
            "Settings…",
            "---",
            "[ ] Compact view",
            "Theme",
            "  [ ] System",
            "  [ ] Light",
            "  [x] Dark",
            "Style",
            "  [x] Solid",
            "  [ ] Translucent",
            "Size",
            "  [x] 100%",
            "  [ ] 115%",
            "  [ ] 130%",
            "[ ] Local files only (do not ask Codex for live limits)",
            "[ ] Start with Windows",
            "[x] Automatically check for updates",
            "---",
            "Quit Token Huddle",
        ]
    );
}

#[test]
fn a_hotkey_that_another_app_holds_is_named_in_the_first_item() {
    let settings = Settings::default();
    let items = menu::build(State {
        settings: &settings,
        widget_visible: true,
        hotkey_ready: false,
        open_at_login: Some(false),
        update: &updates::present(&updates::State::default(), INSTALLED),
    });

    assert_eq!(
        outline(&items)[0],
        "Hotkey Ctrl+Alt+H is in use by another app (off)"
    );
}

#[test]
fn a_hidden_widget_is_offered_to_be_shown() {
    let settings = Settings::default();
    let items = menu::build(State {
        settings: &settings,
        widget_visible: false,
        hotkey_ready: true,
        open_at_login: Some(false),
        update: &updates::present(&updates::State::default(), INSTALLED),
    });

    assert_eq!(outline(&items)[1], "Show widget");
}

#[test]
fn an_update_is_offered_after_refresh_now_and_only_an_offer_can_be_clicked() {
    let settings = Settings::default();
    let mut state = updates::State::default();
    for (event, shown) in [
        (Event::Checking { manual: false }, "Settings…"),
        (
            Event::Available {
                version: "0.2.0".into(),
            },
            "Install update 0.2.0",
        ),
        (Event::InstallClicked, "Downloading update 0.2.0 (0%) (off)"),
        (Event::Downloaded, "Restarting to install 0.2.0 (off)"),
    ] {
        state = state.reduce(&event);
        let items = menu::build(State {
            settings: &settings,
            widget_visible: true,
            hotkey_ready: true,
            open_at_login: Some(false),
            update: &updates::present(&state, INSTALLED),
        });
        assert_eq!(outline(&items)[2..4], ["Refresh now", shown]);
        if let Item::Action { id, label, .. } = &items[3]
            && label != "Settings…"
        {
            assert_eq!(id, menu::UPDATE);
        }
    }
}

#[test]
fn start_with_windows_shows_the_login_item() {
    let settings = Settings::default();
    for (open_at_login, line) in [
        (Some(true), "[x] Start with Windows"),
        (Some(false), "[ ] Start with Windows"),
        // A build that has no login item.
        (None, "[ ] Start with Windows (off)"),
    ] {
        let items = menu::build(State {
            settings: &settings,
            widget_visible: true,
            hotkey_ready: true,
            open_at_login,
            update: &updates::present(&updates::State::default(), INSTALLED),
        });

        assert!(outline(&items).contains(&line.to_owned()), "{line}");
    }
}

#[test]
fn exactly_one_item_is_checked_in_each_appearance_group_after_every_change() {
    let mut settings = Settings::default();
    let mut expected = [
        ("Theme", "Dark".to_owned()),
        ("Style", "Solid".to_owned()),
        ("Size", "100%".to_owned()),
    ];
    for (group, label) in [
        (0, "System"),
        (2, "130%"),
        (1, "Translucent"),
        (0, "Light"),
        (0, "Light"),
        (2, "115%"),
        (0, "Dark"),
        (1, "Solid"),
        (2, "100%"),
    ] {
        let id = id_of(&build(&settings), label);
        assert_eq!(menu::change(&mut settings, &id), Some(Effect::Push));
        expected[group].1 = label.to_owned();

        let items = build(&settings);
        for (group, label) in &expected {
            assert_eq!(checked_in(&items, group), [label.as_str()], "{group}");
        }
    }
}

#[test]
fn an_appearance_click_changes_the_saved_value() {
    let mut settings = Settings::default();
    for label in ["System", "Translucent", "130%"] {
        let id = id_of(&build(&settings), label);
        menu::change(&mut settings, &id);
    }

    assert_eq!(settings.appearance.theme, "system");
    assert_eq!(settings.appearance.style, "translucent");
    assert_eq!(settings.appearance.size, 130);
}

#[test]
fn the_switches_turn_their_setting_on_and_off() {
    type Read = fn(&Settings) -> bool;
    for (label, read, effect) in [
        ("Compact view", (|s| s.compact) as Read, Effect::Push),
        // A new source for the numbers needs a new reading, not only a redraw.
        (
            "Local files only (do not ask Codex for live limits)",
            |s| s.local_only,
            Effect::Refresh,
        ),
        (
            "Automatically check for updates",
            |s| s.check_updates,
            Effect::UpdateChecks,
        ),
    ] {
        let mut settings = Settings::default();
        let before = read(&settings);
        let id = id_of(&build(&settings), label);

        assert_eq!(menu::change(&mut settings, &id), Some(effect), "{label}");
        assert_eq!(read(&settings), !before, "{label}");
        assert!(
            outline(&build(&settings))
                .contains(&format!("[{}] {label}", if before { " " } else { "x" })),
            "{label}"
        );

        menu::change(&mut settings, &id);
        assert_eq!(read(&settings), before, "{label}");
    }
}

#[test]
fn items_that_are_not_settings_and_unknown_ids_change_nothing() {
    let mut settings = Settings::default();
    let items = build(&settings);
    for id in [
        id_of(&items, "Hide widget"),
        id_of(&items, "Refresh now"),
        id_of(&items, "Quit Token Huddle"),
        id_of(&items, "Start with Windows"),
        "theme:blue".to_owned(),
        "size:120".to_owned(),
        String::new(),
    ] {
        assert_eq!(menu::change(&mut settings, &id), None, "{id}");
    }
    assert_eq!(settings, Settings::default());
}
