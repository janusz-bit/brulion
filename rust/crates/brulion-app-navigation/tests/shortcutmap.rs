//! All 12 test functions and `_data` rows ported from `tests/app/shell/tst_shortcutmap.cpp`.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use brulion_app_navigation::keys::{
    CONTROL_MODIFIER, KEY_5, KEY_ALT_GR, KEY_BACKTAB, KEY_CONTROL, KEY_F8, KEY_J, KEY_UNKNOWN,
    KEYPAD_MODIFIER, SHIFT_MODIFIER,
};
use brulion_app_navigation::{
    MemoryShortcutSettings, ShortcutAction, ShortcutBinding, ShortcutMap, ShortcutMapEvent,
    ShortcutSettingValue, ShortcutStatus,
};

fn sample_actions() -> Vec<ShortcutAction> {
    vec![
        ShortcutAction::new("palette", "Paleta poleceń", "Ctrl+K"),
        ShortcutAction::new("journal.today", "Dzisiejszy dziennik", "Ctrl+J"),
        ShortcutAction::new("journal.yesterday", "Wczorajszy dziennik", ""),
        ShortcutAction::new("go.settings", "Ustawienia", "Ctrl+,"),
        ShortcutAction::new("panel.toggle", "Panel boczny", "Ctrl+\\"),
        ShortcutAction::new("view.focus", "Tryb skupienia", "F8"),
        ShortcutAction::new("nav.back", "Wstecz", "Alt+Left"),
    ]
}

fn new_settings() -> Rc<RefCell<MemoryShortcutSettings>> {
    Rc::new(RefCell::new(MemoryShortcutSettings::default()))
}

#[test]
fn normalize_rows() {
    let rows: &[(&str, &str, &str)] = &[
        ("as written", "Ctrl+Shift+F", "Ctrl+Shift+F"),
        ("lower case", "ctrl+shift+f", "Ctrl+Shift+F"),
        ("spaces around", "  Ctrl+J \t", "Ctrl+J"),
        ("modifier order", "Shift+Ctrl+F", "Ctrl+Shift+F"),
        ("comma key", "Ctrl+,", "Ctrl+,"),
        ("plus key", "Ctrl++", "Ctrl++"),
        ("backslash", "Ctrl+\\", "Ctrl+\\"),
        ("arrow", "Alt+Left", "Alt+Left"),
        ("function key", "F8", "F8"),
        ("letter alone", "a", "A"),
        ("empty", "", ""),
        ("blank", "   ", ""),
        ("two chords", "Ctrl+K, Ctrl+S", ""),
        ("unknown key", "Ctrl+Zażółć", ""),
        ("modifier alone", "Ctrl", ""),
        ("garbage", "Ctrl+Shift+Nonsense", ""),
    ];
    for &(name, text, expected) in rows {
        assert_eq!(ShortcutMap::normalize(text), expected, "row: {name}");
    }
}

#[test]
fn check_rows() {
    let rows: &[(&str, &str, &str, ShortcutStatus, &str)] = &[
        (
            "free",
            "journal.today",
            "Ctrl+Alt+J",
            ShortcutStatus::Ok,
            "",
        ),
        (
            "free function key",
            "journal.yesterday",
            "Shift+F5",
            ShortcutStatus::Ok,
            "",
        ),
        (
            "its own",
            "journal.today",
            "ctrl+j",
            ShortcutStatus::Same,
            "",
        ),
        (
            "another's",
            "journal.today",
            "Ctrl+K",
            ShortcutStatus::Conflict,
            "palette",
        ),
        (
            "another's in other words",
            "journal.yesterday",
            "ctrl+\\",
            ShortcutStatus::Conflict,
            "panel.toggle",
        ),
        ("letter", "journal.today", "J", ShortcutStatus::Typing, ""),
        (
            "shift letter",
            "journal.today",
            "Shift+J",
            ShortcutStatus::Typing,
            "",
        ),
        ("escape", "journal.today", "Esc", ShortcutStatus::Typing, ""),
        ("tab", "journal.today", "Tab", ShortcutStatus::Typing, ""),
        (
            "copy",
            "journal.today",
            "Ctrl+C",
            ShortcutStatus::Reserved,
            "",
        ),
        (
            "undo",
            "journal.today",
            "Ctrl+Z",
            ShortcutStatus::Reserved,
            "",
        ),
        (
            "fold",
            "journal.today",
            "Ctrl+.",
            ShortcutStatus::Reserved,
            "",
        ),
        (
            "move block",
            "journal.today",
            "Alt+Up",
            ShortcutStatus::Reserved,
            "",
        ),
        (
            "drawing duplicate",
            "journal.today",
            "Ctrl+D",
            ShortcutStatus::Reserved,
            "",
        ),
        (
            "pdf next match",
            "journal.today",
            "F3",
            ShortcutStatus::Reserved,
            "",
        ),
        (
            "the chat's third conversation",
            "journal.today",
            "Alt+3",
            ShortcutStatus::Reserved,
            "",
        ),
        (
            "altgr ą",
            "journal.today",
            "Ctrl+Alt+A",
            ShortcutStatus::Reserved,
            "",
        ),
        (
            "altgr ż",
            "journal.today",
            "Ctrl+Alt+Z",
            ShortcutStatus::Reserved,
            "",
        ),
        (
            "altgr capital Ś",
            "journal.today",
            "Ctrl+Alt+Shift+S",
            ShortcutStatus::Reserved,
            "",
        ),
        (
            "two chords",
            "journal.today",
            "Ctrl+K, Ctrl+J",
            ShortcutStatus::Invalid,
            "",
        ),
        (
            "nonsense",
            "journal.today",
            "Hyper+Zażółć",
            ShortcutStatus::Invalid,
            "",
        ),
        (
            "unknown command",
            "nie.ma",
            "Ctrl+Alt+J",
            ShortcutStatus::Unknown,
            "",
        ),
    ];

    for &(name, id, sequence, status, conflict_id) in rows {
        let mut map = ShortcutMap::new(Some(new_settings()));
        map.set_actions(sample_actions());
        let verdict = map.check(id, sequence);
        assert_eq!(verdict.status, status, "row: {name}");
        assert_eq!(verdict.conflict_id, conflict_id, "row: {name}");
        assert_eq!(
            verdict.message.is_empty(),
            status == ShortcutStatus::Ok || status == ShortcutStatus::Same,
            "row: {name}"
        );
        if status == ShortcutStatus::Conflict {
            assert!(
                verdict.message.contains(map.title(conflict_id)),
                "row: {name}"
            );
        }
        assert_eq!(
            map.assign(id, sequence, false),
            status == ShortcutStatus::Ok || status == ShortcutStatus::Same,
            "row: {name}"
        );
    }
}

#[test]
fn defaults() {
    let mut map = ShortcutMap::new(Some(new_settings()));
    map.set_actions(sample_actions());
    assert_eq!(map.sequence("journal.today"), "Ctrl+J");
    assert_eq!(map.sequence("journal.yesterday"), "");
    assert_eq!(map.sequence("nie.ma"), "");
    assert_eq!(map.action_for("ctrl+k"), "palette");
    assert_eq!(map.custom_count(), 0);
    assert_eq!(map.sequences().len(), 6);
    assert_eq!(map.bindings().len(), 6);
    assert_eq!(map.bindings()[0].id, "palette");
    assert!(!map.is_custom("journal.today"));
}

#[test]
fn assign_and_persist() {
    let settings = new_settings();
    {
        let mut map = ShortcutMap::new(Some(settings.clone()));
        map.set_actions(sample_actions());
        map.take_events();
        assert!(map.assign("journal.today", "ctrl+alt+j", false));
        assert_eq!(map.take_events(), vec![ShortcutMapEvent::Changed]);
        assert_eq!(map.sequence("journal.today"), "Ctrl+Alt+J");
        assert_eq!(map.action_for("Ctrl+J"), ""); // old one is free
        assert!(map.is_custom("journal.today"));

        assert!(map.assign("journal.yesterday", "Ctrl+J", false));
        map.clear("panel.toggle");
        assert_eq!(map.sequence("panel.toggle"), "");
        assert_eq!(map.custom_count(), 3);
        assert!(map.assign("go.settings", "Ctrl+Shift+,", false));
    }

    let mut map = ShortcutMap::new(Some(settings.clone()));
    map.set_actions(sample_actions());
    assert_eq!(map.sequence("journal.today"), "Ctrl+Alt+J");
    assert_eq!(map.sequence("journal.yesterday"), "Ctrl+J");
    assert_eq!(map.sequence("panel.toggle"), "");
    assert_eq!(map.sequence("go.settings"), "Ctrl+Shift+,");
    assert_eq!(map.custom_count(), 4);

    // Assigning its default again: no longer custom.
    assert!(map.assign("journal.today", "Ctrl+Alt+J", false));
    map.clear("journal.yesterday"); // default is none: not custom either
    assert!(map.assign("journal.today", "Ctrl+J", false));
    assert!(!map.is_custom("journal.today"));
    assert!(!map.is_custom("journal.yesterday"));
    assert!(!settings.borrow().overrides.contains_key("journal.today"));
    assert!(
        !settings
            .borrow()
            .overrides
            .contains_key("journal.yesterday")
    );
}

#[test]
fn conflicts_and_take_over() {
    let settings = new_settings();
    let mut map = ShortcutMap::new(Some(settings.clone()));
    map.set_actions(sample_actions());

    // Refused without take_over.
    assert!(!map.assign("journal.today", "Ctrl+K", false));
    assert_eq!(map.sequence("palette"), "Ctrl+K");
    assert_eq!(map.sequence("journal.today"), "Ctrl+J");

    // Taken over: palette is left without one.
    assert!(map.assign("journal.today", "Ctrl+K", true));
    assert_eq!(map.sequence("journal.today"), "Ctrl+K");
    assert_eq!(map.sequence("palette"), "");
    assert!(map.is_custom("palette"));
    assert_eq!(map.action_for("Ctrl+K"), "journal.today");

    // Reset palette: takes Ctrl+K back, today's journal has none.
    assert_eq!(map.reset("palette"), "journal.today");
    assert_eq!(map.sequence("palette"), "Ctrl+K");
    assert_eq!(map.sequence("journal.today"), "");

    // Reset today's journal: its default is free again.
    assert_eq!(map.reset("journal.today"), "");
    assert_eq!(map.sequence("journal.today"), "Ctrl+J");
    assert_eq!(map.custom_count(), 0);

    // A reserved key is never taken over.
    assert!(!map.assign("journal.today", "Ctrl+C", true));

    // Reset all.
    assert!(map.assign("view.focus", "F9", false));
    assert!(map.assign("nav.back", "Alt+Shift+Left", false));
    map.reset_all();
    assert_eq!(map.custom_count(), 0);
    assert_eq!(map.sequence("view.focus"), "F8");
    assert!(settings.borrow().overrides.is_empty());
}

#[test]
fn entries_filtering() {
    let mut map = ShortcutMap::new(Some(new_settings()));
    map.set_actions(sample_actions());
    assert_eq!(map.entries("", false).len(), sample_actions().len());
    assert_eq!(map.entries("", true).len(), 6);

    let ids = |query: &str| -> Vec<String> {
        map.entries(query, false)
            .into_iter()
            .map(|e| e.id)
            .collect()
    };
    assert_eq!(ids("DZIENNIK"), vec!["journal.today", "journal.yesterday"]);
    assert_eq!(ids("polecen"), vec!["palette"]);
    assert_eq!(ids("view.focus"), vec!["view.focus"]);
    assert_eq!(ids("alt+left"), vec!["nav.back"]);
    assert!(ids("żaden").is_empty());

    assert!(map.assign("journal.yesterday", "Ctrl+Alt+Y", false));
    let matches = map.entries("wczoraj", false);
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].sequence, "Ctrl+Alt+Y");
    assert_eq!(matches[0].default_sequence, "");
    assert!(matches[0].custom);
}

#[test]
fn keys_rows() {
    let rows: &[(&str, i32, i32, &str)] = &[
        ("ctrl+j", KEY_J, CONTROL_MODIFIER, "Ctrl+J"),
        (
            "keypad",
            KEY_5,
            CONTROL_MODIFIER | KEYPAD_MODIFIER,
            "Ctrl+5",
        ),
        ("backtab", KEY_BACKTAB, SHIFT_MODIFIER, "Shift+Tab"),
        ("function key", KEY_F8, 0, "F8"),
        ("modifier alone", KEY_CONTROL, CONTROL_MODIFIER, ""),
        ("altgr alone", KEY_ALT_GR, 0, ""),
        ("unknown", KEY_UNKNOWN, 0, ""),
        ("no key", 0, CONTROL_MODIFIER, ""),
    ];
    for &(name, key, modifiers, expected) in rows {
        assert_eq!(
            ShortcutMap::sequence_for_key(key, modifiers),
            expected,
            "row: {name}"
        );
    }
}

#[test]
fn malformed_settings() {
    let settings = new_settings();
    {
        let mut s = settings.borrow_mut();
        s.overrides.insert(
            "journal.today".to_owned(),
            ShortcutSettingValue::String("Ctrl+K, Ctrl+S".to_owned()),
        );
        s.overrides
            .insert("journal.yesterday".to_owned(), ShortcutSettingValue::Other);
        s.overrides.insert(
            "go.settings".to_owned(),
            ShortcutSettingValue::String("Ctrl+C".to_owned()),
        );
        s.overrides.insert(
            "view.focus".to_owned(),
            ShortcutSettingValue::String("Q".to_owned()),
        );
        s.overrides.insert(
            "nav.back".to_owned(),
            ShortcutSettingValue::String("Ctrl+Alt+Brak".to_owned()),
        );
        s.overrides.insert(
            "nie.ma".to_owned(),
            ShortcutSettingValue::String("Ctrl+Alt+N".to_owned()),
        );
        s.overrides
            .insert("panel.toggle".to_owned(), ShortcutSettingValue::Other);
    }
    let mut map = ShortcutMap::new(Some(settings));
    map.set_actions(sample_actions());
    assert_eq!(map.custom_count(), 0);
    for a in sample_actions() {
        assert_eq!(map.sequence(&a.id), a.default_sequence);
    }

    // Hand-edited settings: invalid list ignored, valid string applied, empty string clears default.
    let edited = new_settings();
    {
        let mut s = edited.borrow_mut();
        s.overrides
            .insert("journal.today".to_owned(), ShortcutSettingValue::Other);
        s.overrides.insert(
            "journal.yesterday".to_owned(),
            ShortcutSettingValue::String("Ctrl+Alt+Y".to_owned()),
        );
        s.overrides.insert(
            "palette".to_owned(),
            ShortcutSettingValue::String(String::new()),
        );
    }
    let mut map2 = ShortcutMap::new(Some(edited));
    map2.set_actions(sample_actions());
    assert_eq!(map2.sequence("journal.today"), "Ctrl+J");
    assert_eq!(map2.sequence("journal.yesterday"), "Ctrl+Alt+Y");
    assert_eq!(map2.sequence("palette"), "");
    assert!(map2.is_custom("palette"));
}

#[test]
fn stored_conflicts() {
    let settings = new_settings();
    {
        let mut s = settings.borrow_mut();
        s.overrides.insert(
            "journal.yesterday".to_owned(),
            ShortcutSettingValue::String("Ctrl+Alt+Y".to_owned()),
        );
        s.overrides.insert(
            "view.focus".to_owned(),
            ShortcutSettingValue::String("Ctrl+Alt+Y".to_owned()),
        );
        s.overrides.insert(
            "nav.back".to_owned(),
            ShortcutSettingValue::String("Ctrl+J".to_owned()),
        );
    }
    let mut map = ShortcutMap::new(Some(settings));
    map.set_actions(sample_actions());
    assert_eq!(map.sequence("journal.yesterday"), "Ctrl+Alt+Y");
    assert_eq!(map.sequence("view.focus"), "F8");
    assert_eq!(map.sequence("nav.back"), "Ctrl+J");
    assert_eq!(map.sequence("journal.today"), "");
    assert_eq!(map.action_for("Ctrl+J"), "nav.back");

    let mut seen = HashSet::new();
    for b in map.bindings() {
        assert!(seen.insert(b.sequence.clone()), "duplicate {}", b.sequence);
    }
}

#[test]
fn shell_bindings() {
    let mut map = ShortcutMap::default();
    let mut actions = sample_actions();
    actions.push(ShortcutAction::new(
        "page.find",
        "Znajdź w notatce",
        "Ctrl+F",
    ));
    actions.push(ShortcutAction::new(
        "page.source",
        "Źródło Markdown",
        "Ctrl+E",
    ));
    actions.push(ShortcutAction::new(
        "block.copyRef",
        "Kopiuj odwołanie do bloku",
        "Ctrl+Shift+C",
    ));
    map.set_actions(actions);

    let ids = |rows: Vec<ShortcutBinding>| -> Vec<String> {
        rows.into_iter()
            .map(|r| {
                assert_eq!(r.action, r.id);
                r.id
            })
            .collect()
    };
    assert_eq!(map.bindings().len(), 9);
    let shell = ids(map.shell_bindings());
    assert_eq!(
        shell,
        vec![
            "palette",
            "journal.today",
            "go.settings",
            "panel.toggle",
            "view.focus",
            "nav.back",
        ]
    );
    // Another key for block.copyRef: the shell's shortcut handles it.
    assert!(map.assign("block.copyRef", "Ctrl+Alt+R", false));
    assert!(ids(map.shell_bindings()).contains(&"block.copyRef".to_owned()));
    assert!(!ids(map.shell_bindings()).contains(&"page.find".to_owned()));
}

#[test]
fn code_scope() {
    let settings = new_settings();
    let mut map = ShortcutMap::new(Some(settings.clone()));
    let mut actions = sample_actions();
    actions.push(ShortcutAction::new(
        "page.switch",
        "Przejdź do strony",
        "Ctrl+O",
    ));
    actions.push(
        ShortcutAction::new(
            "code.openInEditor",
            "Tryb kodu: Otwórz w edytorze",
            "Ctrl+O",
        )
        .with_scope("code"),
    );
    actions.push(
        ShortcutAction::new("code.toggleChanges", "Tryb kodu: Zmiany", "Ctrl+D").with_scope("code"),
    );
    actions.push(
        ShortcutAction::new(
            "code.nextThread",
            "Tryb kodu: Następny wątek",
            "Ctrl+Shift+]",
        )
        .with_scope("code"),
    );
    actions.push(
        ShortcutAction::new("code.branches", "Tryb kodu: Gałęzie", "Ctrl+Shift+G")
            .with_scope("code"),
    );
    actions.push(
        ShortcutAction::new(
            "code.script.kalkulator.testy",
            "Uruchom: Testy — kalkulator",
            "Ctrl+D",
        )
        .with_scope("code"),
    );
    map.set_actions(actions.clone());

    assert_eq!(map.sequence("page.switch"), "Ctrl+O");
    assert_eq!(map.sequence("code.openInEditor"), "Ctrl+O");
    assert_eq!(map.sequence("code.toggleChanges"), "Ctrl+D");
    assert_eq!(map.sequence("code.nextThread"), "Ctrl+Shift+]");
    assert_eq!(map.sequence("code.branches"), "Ctrl+Shift+G");
    assert_eq!(map.sequence("code.script.kalkulator.testy"), "");
    assert_eq!(map.action_for("Ctrl+O"), "page.switch");
    assert_eq!(map.action_in("Ctrl+O", "code"), "code.openInEditor");
    assert_eq!(map.action_for("Ctrl+D"), "code.toggleChanges");
    assert_eq!(map.scope_of("code.branches"), "code");
    assert_eq!(map.scope_of("page.switch"), "");

    let mut saw_shadowed = false;
    let mut saw_code = false;
    for b in map.shell_bindings() {
        if b.id == "page.switch" {
            saw_shadowed = b.shadowed && b.scope.is_empty();
        }
        if b.id == "code.openInEditor" {
            saw_code = b.scope == "code" && !b.shadowed;
        }
        if b.id == "journal.today" {
            assert!(!b.shadowed);
        }
    }
    assert!(saw_shadowed && saw_code);

    assert_eq!(
        map.check("journal.today", "Ctrl+D").status,
        ShortcutStatus::Reserved
    );
    let verdict = map.check("code.branches", "Ctrl+D");
    assert_eq!(verdict.status, ShortcutStatus::Conflict);
    assert_eq!(verdict.conflict_id, "code.toggleChanges");
    assert_eq!(
        map.check("code.branches", "Ctrl+J").status,
        ShortcutStatus::Ok
    );
    assert!(map.assign("code.branches", "Ctrl+J", false));
    assert_eq!(map.sequence("journal.today"), "Ctrl+J");
    assert_eq!(map.action_in("Ctrl+J", "code"), "code.branches");

    // Text editing and AltGr keys stay reserved in Code mode too.
    assert_eq!(
        map.check("code.branches", "Ctrl+C").status,
        ShortcutStatus::Reserved
    );
    assert_eq!(
        map.check("code.branches", "Ctrl+Alt+S").status,
        ShortcutStatus::Reserved
    );

    // Unregistered script checked in scope.
    assert_eq!(
        map.check_in("code", "Ctrl+Shift+G", "").status,
        ShortcutStatus::Ok
    );
    assert_eq!(
        map.check_in("code", "Ctrl+D", "").conflict_id,
        "code.toggleChanges"
    );
    assert_eq!(
        map.check_in("code", "Ctrl+D", "code.toggleChanges").status,
        ShortcutStatus::Same
    );
    assert_eq!(map.check_in("code", "x", "").status, ShortcutStatus::Typing);

    // Persisted and read back in scope.
    let mut again = ShortcutMap::new(Some(settings));
    again.set_actions(actions);
    assert_eq!(again.sequence("code.branches"), "Ctrl+J");
    assert_eq!(again.sequence("journal.today"), "Ctrl+J");
    assert_eq!(again.entries("Gałęzie", false)[0].scope, "code");
}

#[test]
fn without_settings() {
    let mut map = ShortcutMap::default();
    map.set_actions(sample_actions());
    assert!(map.assign("journal.today", "Ctrl+Alt+J", false));
    assert_eq!(map.sequence("journal.today"), "Ctrl+Alt+J");
    map.reset_all();
    assert_eq!(map.sequence("journal.today"), "Ctrl+J");
}
