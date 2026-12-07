//! Port of `tests/app/shell/tst_notificationcenter.cpp` + property tests.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_app_services::notificationcenter::{
    LOG_KEY, MAX_AGE_DAYS, MAX_ENTRIES, MAX_PER_HOUR, MAX_TEXT, MAX_TITLE, NotificationCenter,
    NotificationEvent, NotificationKind, NotificationPost, PostResult,
};
use brulion_host::Clock;
use brulion_host::testing::FixedClock;
use brulion_qtjson::Value;
use brulion_util::strings::utf16_len;
use brulion_vault::{LocalStore, MemFs, VaultFs};
use jiff::civil::date;
use proptest::prelude::*;

fn make_clock(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Arc<FixedClock> {
    let dt = date(year, month, day).at(hour, minute, 0, 0);
    let utc_ms = jiff::Timestamp::from_second(1_794_312_000)
        .expect("valid timestamp")
        .as_millisecond();
    Arc::new(FixedClock::new(dt, utc_ms))
}

fn make_store() -> (Arc<MemFs>, Rc<RefCell<LocalStore>>) {
    let fs = Arc::new(MemFs::new());
    let store = Rc::new(RefCell::new(LocalStore::new(
        Arc::clone(&fs) as Arc<dyn VaultFs>,
        "/state/store.json",
    )));
    (fs, store)
}

#[test]
fn clean_strips_controls_collapses_lines_and_preserves_surrogates() {
    // Control chars stripped except \n and \t; outer whitespace trimmed; \n\n\n -> \n\n.
    let raw = "  \u{0000}\u{001b}Żółta\r\n\n\n\n\tnotatka\u{0007}  ";
    assert_eq!(NotificationCenter::clean(raw, 100), "Żółta\n\n\tnotatka");

    // Truncation in UTF-16 code units never splits a surrogate pair (😀 = 2 UTF-16 units).
    assert_eq!(NotificationCenter::clean("abc😀😀", 5), "abc…");
    assert_eq!(NotificationCenter::clean("abc😀😀", 6), "abc😀…");
    assert_eq!(NotificationCenter::clean("abc😀", 5), "abc😀");
}

#[test]
fn record_read_state_and_day_sections() {
    let clock = make_clock(2026, 11, 10, 14, 30);
    let active = Arc::new(AtomicBool::new(false));
    let active_flag = Arc::clone(&active);

    let mut nc = NotificationCenter::new(Arc::clone(&clock) as Arc<dyn Clock>);
    nc.set_app_active(move || active_flag.load(Ordering::SeqCst));

    // Recorded while background -> unread.
    let id1 = nc.record(
        NotificationKind::Reminder,
        "Przypomnienie",
        "Kupić\nmleko",
        "W sklepie za rogiem",
        "Dziennik/2026-11-10.md",
    );
    assert_eq!(nc.count(), 1);
    assert_eq!(nc.unread(), 1);
    assert_eq!(nc.entries(false)[0].title, "Kupić mleko");
    assert_eq!(nc.entries(false)[0].section, "today");
    assert_eq!(nc.entries(false)[0].time, "14:30");

    // Recorded while foreground -> already read.
    active.store(true, Ordering::SeqCst);
    clock.advance(24 * 3_600_000); // next day: 2026-11-11
    let id2 = nc.record(
        NotificationKind::Chat,
        "Asystent",
        "Odpowiedź gotowa",
        "Sprawdź notatkę",
        "Czaty/plan.md",
    );
    assert_ne!(id1, id2);
    assert_eq!(nc.count(), 2);
    assert_eq!(nc.unread(), 1);

    let all = nc.entries(false);
    assert_eq!(all[0].section, "today");
    assert!(all[0].read);
    assert_eq!(all[1].section, "yesterday");
    assert!(!all[1].read);

    // Unread-only filter returns only id1.
    let unread = nc.entries(true);
    assert_eq!(unread.len(), 1);
    assert_eq!(unread[0].entry_id, id1);

    // Advance another day -> id1 moves to ISO date section.
    clock.advance(24 * 3_600_000);
    let aged = nc.entries(false);
    assert_eq!(aged[1].section, "2026-11-10");
}

#[test]
fn mark_read_opened_all_remove_and_clear() {
    let clock = make_clock(2026, 11, 10, 9, 0);
    let mut nc = NotificationCenter::new(Arc::clone(&clock) as Arc<dyn Clock>);

    let id1 = nc.record(
        NotificationKind::Reminder,
        "",
        "A",
        "tekst A",
        "Notatki/Dom.md",
    );
    let id2 = nc.record(
        NotificationKind::Reminder,
        "",
        "B",
        "tekst B",
        "notatki/dom.md",
    );
    let id3 = nc.record(NotificationKind::Chat, "", "C", "tekst C", "Czaty/1.md");
    assert_eq!(nc.unread(), 3);

    // Case-insensitive mark_opened marks both id1 and id2.
    nc.mark_opened("NOTATKI/DOM.MD");
    assert_eq!(nc.unread(), 1);

    // mark_read on already-read entry does not bump revision.
    let rev = nc.revision();
    nc.mark_read(id1);
    assert_eq!(nc.revision(), rev);

    // mark_read on unread id3 marks it read.
    nc.mark_read(id3);
    assert_eq!(nc.unread(), 0);
    assert!(nc.revision() > rev);

    // Remove one entry, then clear all.
    nc.remove(id2);
    assert_eq!(nc.count(), 2);
    nc.clear();
    assert_eq!(nc.count(), 0);

    // Record more and mark_all_read.
    nc.record(
        NotificationKind::Timer,
        "Stoper",
        "Koniec",
        "Minęło 25 min",
        "",
    );
    nc.record(NotificationKind::Script, "Skrypt", "Gotowe", "OK", "");
    assert_eq!(nc.unread(), 2);
    nc.mark_all_read();
    assert_eq!(nc.unread(), 0);
}

#[test]
fn post_gating_title_formatting_and_rate_limit() {
    let clock = make_clock(2026, 11, 10, 10, 0);
    let mut nc = NotificationCenter::new(Arc::clone(&clock) as Arc<dyn Clock>);

    // Disabled kind -> "off".
    nc.set_allowed(NotificationKind::Agent, false);
    let res = nc.post(&NotificationPost {
        kind: NotificationKind::Agent,
        key: "conv/1".to_owned(),
        who: "Claude Code".to_owned(),
        title: "Gotowe".to_owned(),
        text: "Zakończono zadanie".to_owned(),
        open: "Czaty/1.md".to_owned(),
    });
    assert_eq!(res.error_code(), "off");
    assert_eq!(nc.count(), 0);

    // Re-enable agents; scripts are always allowed.
    nc.set_allowed(NotificationKind::Agent, true);
    nc.set_allowed(NotificationKind::Script, false);
    assert!(nc.allowed(NotificationKind::Script));

    // Empty body after cleaning -> "empty".
    let res = nc.post(&NotificationPost {
        kind: NotificationKind::Agent,
        key: "conv/1".to_owned(),
        who: "Agent".to_owned(),
        title: "Tytuł".to_owned(),
        text: "  \u{0000}\u{001b}  ".to_owned(),
        open: String::new(),
    });
    assert_eq!(res.error_code(), "empty");

    // Title formatting: who + heading -> "who: heading", who alone -> "who", neither -> "Brulion".
    nc.take_events();
    let ok = nc.post(&NotificationPost {
        kind: NotificationKind::Agent,
        key: "Conv/1".to_owned(),
        who: "Claude Code".to_owned(),
        title: "Testy przeszły".to_owned(),
        text: "Wszystkie 42 testy OK".to_owned(),
        open: "Czaty/1.md".to_owned(),
    });
    assert_eq!(ok, PostResult::Shown);
    assert_eq!(nc.entries(false)[0].title, "Claude Code: Testy przeszły");
    let events = nc.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        NotificationEvent::Shown { kind, title, in_app, .. }
            if kind == "agent" && title == "Claude Code: Testy przeszły" && !in_app
    )));

    assert_eq!(
        nc.post(&NotificationPost {
            kind: NotificationKind::Script,
            key: String::new(),
            who: String::new(),
            title: String::new(),
            text: "Komunikat bez tytułu".to_owned(),
            open: String::new(),
        }),
        PostResult::Shown
    );
    assert_eq!(nc.entries(false)[0].title, "Brulion");

    // Rate limit: MAX_PER_HOUR per (kind, lower(key)). We already posted 1 for agent:conv/1.
    for i in 1..MAX_PER_HOUR {
        let r = nc.post(&NotificationPost {
            kind: NotificationKind::Agent,
            key: "conv/1".to_owned(),
            who: "Claude Code".to_owned(),
            title: String::new(),
            text: format!("Wiadomość #{i}"),
            open: String::new(),
        });
        assert_eq!(r, PostResult::Shown);
    }
    let blocked = nc.post(&NotificationPost {
        kind: NotificationKind::Agent,
        key: "CONV/1".to_owned(),
        who: "Claude Code".to_owned(),
        title: String::new(),
        text: "Za dużo!".to_owned(),
        open: String::new(),
    });
    assert_eq!(blocked.error_code(), "limit");
    assert!(blocked.retry_ms().is_some_and(|ms| ms >= 1000));

    // Another source key is still allowed.
    let other = nc.post(&NotificationPost {
        kind: NotificationKind::Agent,
        key: "conv/2".to_owned(),
        who: "Claude Code".to_owned(),
        title: String::new(),
        text: "Inna rozmowa".to_owned(),
        open: String::new(),
    });
    assert_eq!(other, PostResult::Shown);

    // After an hour passes, conv/1 can post again.
    clock.advance(3_600_000);
    let after_hour = nc.post(&NotificationPost {
        kind: NotificationKind::Agent,
        key: "conv/1".to_owned(),
        who: "Claude Code".to_owned(),
        title: String::new(),
        text: "Po godzinie".to_owned(),
        open: String::new(),
    });
    assert_eq!(after_hour, PostResult::Shown);
}

#[test]
fn persistence_pruning_and_max_entries_cap() {
    let clock = make_clock(2026, 11, 10, 12, 0);
    let (fs, store) = make_store();

    {
        let mut nc = NotificationCenter::new(Arc::clone(&clock) as Arc<dyn Clock>);
        nc.attach(Some(Rc::clone(&store)));
        for i in 0..(MAX_ENTRIES + 15) {
            nc.record(
                NotificationKind::Reminder,
                "Źródło",
                &format!("Wpis #{i}"),
                "Treść",
                "",
            );
        }
        assert_eq!(nc.count(), MAX_ENTRIES);
        store.borrow_mut().flush();
    }

    // Reload into a fresh center from the same store file.
    let store2 = Rc::new(RefCell::new(LocalStore::new(
        Arc::clone(&fs) as Arc<dyn VaultFs>,
        "/state/store.json",
    )));
    let mut nc2 = NotificationCenter::new(Arc::clone(&clock) as Arc<dyn Clock>);
    nc2.attach(Some(Rc::clone(&store2)));
    assert_eq!(nc2.count(), MAX_ENTRIES);

    // Advance past MAX_AGE_DAYS -> all old entries pruned on reload.
    clock.advance((MAX_AGE_DAYS + 2) * 24 * 3_600_000);
    let mut nc3 = NotificationCenter::new(Arc::clone(&clock) as Arc<dyn Clock>);
    nc3.attach(Some(Rc::clone(&store2)));
    assert_eq!(nc3.count(), 0);

    // Clear removes the key from LocalStore.
    nc2.clear();
    assert_eq!(store2.borrow().get(LOG_KEY), Value::Undefined);
}

proptest! {
    #[test]
    fn prop_clean_respects_utf16_limit_and_no_triple_newlines(
        raw in "\\PC{0,200}",
        max in 1usize..120,
    ) {
        let cleaned = NotificationCenter::clean(&raw, max);
        prop_assert!(utf16_len(&cleaned) <= max);
        prop_assert!(!cleaned.contains("\n\n\n"));
        prop_assert_eq!(cleaned.as_str(), cleaned.trim());
    }

    #[test]
    fn prop_post_title_and_body_always_bounded(
        who in "\\PC{0,150}",
        title in "\\PC{0,150}",
        text in "[a-ząćęłńóśźżA-Z0-9 \n]{1,1200}",
    ) {
        let clock = make_clock(2026, 11, 10, 12, 0);
        let mut nc = NotificationCenter::new(Arc::clone(&clock) as Arc<dyn Clock>);
        let res = nc.post(&NotificationPost {
            kind: NotificationKind::Extension,
            key: "ext".to_owned(),
            who,
            title,
            text,
            open: String::new(),
        });
        if res == PostResult::Shown {
            let e = &nc.entries(false)[0];
            prop_assert!(utf16_len(&e.text) <= MAX_TEXT);
            prop_assert!(!e.title.contains('\n'));
            prop_assert!(utf16_len(&e.source) <= MAX_TITLE);
        }
    }
}
