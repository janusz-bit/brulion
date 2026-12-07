//! Ports all UI-free logic tests of `tests/app/entry/tst_app_entry.cpp`:
//! session startup/teardown, saved journal state codec & deferred restoration (including all 4
//! unusable-state `_data` rows and user-scroll-wins), journal column geometry, localized dates,
//! notebook open failure, clipboard bridge, picture codec bridge (PNG/JPEG/SVG), and URL opener
//! bridge.

use std::rc::Rc;

use brulion_app_entry::testing::{
    FakeEntryHost, FakeImagePlatform, FakeSystemClipboard, FakeUrlOpener,
};
use brulion_app_entry::{
    AppSession, AppStart, ClipboardData, ClipboardMode, EntryEvent, FALLBACK_FONT_FAMILIES,
    JournalViewState, PlatformClipboardBridge, PlatformPictureCodecBridge, PlatformUrlBridge,
    SvgSize, decode_saved_state, encode_saved_state, format_journal_date, journal_look,
    journal_metrics, parse_svg_size, text_column,
};
use brulion_util::pixels::Pixels;
use brulion_vault::MemFs;

fn sample_start() -> AppStart {
    AppStart {
        notebook: "/tmp/test//Notatki/./".to_owned(),
        data_dir: "/tmp/test/data".to_owned(),
        config_dir: "/tmp/test/config".to_owned(),
        locale: "pl-PL".to_owned(),
        touch: false,
        saved_state: String::new(),
    }
}

#[test]
fn opens_the_journal_and_releases_in_order() {
    let fs = MemFs::new();
    let host = Rc::new(FakeEntryHost::new());
    {
        let mut session = AppSession::make_app(sample_start(), &fs, host.clone()).expect("open");
        assert_eq!(session.notebook_path(), "/tmp/test/Notatki");
        assert!(
            session
                .device_state_dir()
                .starts_with("/tmp/test/data/vaults/")
        );
        assert_eq!(host.font_loads.get(), 1);
        assert_eq!(
            host.fallback_families.borrow().as_slice(),
            &FALLBACK_FONT_FAMILIES
        );
        assert!(host.bridges_installed.get());

        session.open_window(true, 1.5, |_| false);
        assert!(session.is_window_open());
        assert!(session.is_active());
        assert_eq!(session.scale_factor(), 1.5);
        assert_eq!(host.display_scale.get(), Some(1.5));
        assert_eq!(
            session.save_state(),
            r#"{"date":"","offset":0,"view":"journal"}"#
        );

        session.on_active_changed(false);
        assert!(!session.is_active());
        assert_eq!(host.active_history.borrow().as_slice(), &[true, false]);

        let events = session.take_events();
        assert!(matches!(events[0], EntryEvent::NotebookOpened { .. }));
        assert!(matches!(events[1], EntryEvent::FontsLoaded { .. }));
        assert!(matches!(
            events[2],
            EntryEvent::WindowOpened {
                active: true,
                scale_factor: 1.5
            }
        ));
        assert_eq!(events[3], EntryEvent::ActivityChanged(false));
    }
    // Drop triggered release() in exact reverse order: scale -> bridges -> notebook.
    assert!(!host.bridges_installed.get());
    assert_eq!(host.display_scale.get(), None);
    let log = host.lifecycle_log.borrow();
    let tail = &log[log.len() - 3..];
    assert_eq!(
        tail,
        &[
            "set_display_scale:None",
            "uninstall_bridges",
            "close_notebook"
        ]
    );
}

#[test]
fn saved_state_restores_the_journals_place() {
    let original = JournalViewState {
        date: "2026-10-10".to_owned(),
        offset: 420.0,
        block: Some(12),
        into_block: 18.5,
    };
    let saved = encode_saved_state(&original);
    assert!(saved.contains(r#""block":12"#));
    assert_eq!(decode_saved_state(&saved), Some(original.clone()));

    let fs = MemFs::new();
    let host = Rc::new(FakeEntryHost::new());
    let mut start = sample_start();
    start.saved_state = saved.clone();
    let mut session = AppSession::make_app(start, &fs, host).expect("open");
    assert!(session.has_pending_restore());

    // Opened before days are listed: stays pending.
    session.open_window(true, 1.0, |_| false);
    assert!(session.has_pending_restore());
    assert_eq!(
        session.save_state(),
        r#"{"date":"","offset":0,"view":"journal"}"#
    );

    // Days arrive including 2026-10-10: restores once and clears pending state.
    assert!(session.on_days_listed(|d| d == "2026-10-10"));
    assert!(!session.has_pending_restore());
    assert_eq!(session.save_state(), saved);
    let events = session.take_events();
    assert!(events.contains(&EntryEvent::RestoreRequested(original)));
}

#[test]
fn saved_today_and_user_first() {
    let fs = MemFs::new();

    // 1. Today's place (first day, row 0) is restored immediately when listed.
    let today_saved = r#"{"view":"journal","date":"2026-10-18","offset":300}"#;
    let mut start1 = sample_start();
    start1.saved_state = today_saved.to_owned();
    let mut s1 = AppSession::make_app(start1, &fs, Rc::new(FakeEntryHost::new())).expect("open");
    s1.open_window(true, 1.0, |d| d == "2026-10-18");
    assert!(!s1.has_pending_restore());
    assert!(s1.save_state().contains("2026-10-18"));
    assert_eq!(s1.view_state().block, None); // pre-block saved state compatibility

    // 2. Day not listed yet: user scrolls first -> user's position wins even when day arrives later.
    let mut start2 = sample_start();
    start2.saved_state = r#"{"view":"journal","date":"2026-10-09","offset":0}"#.to_owned();
    let mut s2 = AppSession::make_app(start2, &fs, Rc::new(FakeEntryHost::new())).expect("open");
    s2.open_window(true, 1.0, |_| false);
    assert!(s2.has_pending_restore());
    let user_place = JournalViewState {
        date: "2026-10-17".to_owned(),
        offset: 200.0,
        block: Some(4),
        into_block: 10.0,
    };
    s2.set_view_state(user_place);
    assert!(!s2.has_pending_restore());
    let mine = s2.save_state();
    // Target day arrives later: must NOT override user's scroll.
    assert!(!s2.on_days_listed(|d| d == "2026-10-09"));
    assert_eq!(s2.save_state(), mine);
    assert!(!s2.save_state().contains("2026-10-09"));
}

#[test]
fn unusable_saved_state_rows() {
    let cases = [
        ("not JSON", "{zażółć"),
        (
            "another view",
            r#"{"view":"page","date":"2026-10-17","offset":10}"#,
        ),
        (
            "a day not listed",
            r#"{"view":"journal","date":"1999-01-01","offset":50}"#,
        ),
        ("no date", r#"{"view":"journal","offset":50}"#),
    ];
    let fs = MemFs::new();
    for (name, raw) in cases {
        let mut start = sample_start();
        start.saved_state = raw.to_owned();
        let mut session =
            AppSession::make_app(start, &fs, Rc::new(FakeEntryHost::new())).expect("open");
        session.open_window(true, 1.0, |d| d == "2026-10-17");
        session.on_days_listed(|d| d == "2026-10-17");
        assert_eq!(
            session.save_state(),
            r#"{"date":"","offset":0,"view":"journal"}"#,
            "case: {name}"
        );
    }
}

#[test]
fn words_and_long_dates_and_column_metrics() {
    let desktop = journal_look(false);
    let touch = journal_look(true);
    assert_eq!(
        desktop.prompt_today(),
        "What's on today? Click to start writing."
    );
    assert_eq!(
        touch.prompt_today(),
        "What's on today? Tap to start writing."
    );
    assert_eq!(
        desktop.prompt_day(),
        "Nothing written on this day. Click to start writing."
    );
    assert_eq!(
        touch.prompt_day(),
        "Nothing written on this day. Tap to start writing."
    );

    // Polish long date formatting (2026-10-27 is Tuesday = wtorek).
    assert_eq!(
        format_journal_date("2026-10-27", "pl-PL").as_deref(),
        Some("wtorek, 27 października 2026")
    );
    assert_eq!(
        format_journal_date("2026-10-27", "en-US").as_deref(),
        Some("Tuesday, October 27, 2026")
    );
    assert_eq!(format_journal_date("invalid", "pl-PL"), None);

    // Journal text column matches tst_app_entry::journalColumnFollowsTheWindow.
    let m = journal_metrics(false);
    let phone = text_column(360.0, m);
    assert_eq!(phone.x, 12.0);
    assert_eq!(phone.x + m.gutter, 28.0);
    assert!(phone.x + m.gutter >= 12.0 + 16.0 && phone.x + m.gutter < 80.0);

    let wide = text_column(1600.0, m);
    assert_eq!(wide.x, (1600.0 - 680.0) / 2.0);
    assert_eq!(wide.width, 680.0);
    let text_x = wide.x + m.gutter;
    assert!(text_x > 460.0 && text_x < 540.0);
}

#[test]
fn notebook_that_cannot_open() {
    let fs = MemFs::new();
    let host = Rc::new(FakeEntryHost::new());
    *host.open_error.borrow_mut() = Some("not a directory".to_owned());
    let err = AppSession::make_app(sample_start(), &fs, host.clone()).unwrap_err();
    assert_eq!(err, "not a directory");
    assert_eq!(host.font_loads.get(), 0);
    assert!(!host.bridges_installed.get());

    // Empty host error gets default fallback message.
    *host.open_error.borrow_mut() = Some(String::new());
    let err2 = AppSession::make_app(sample_start(), &fs, host).unwrap_err();
    assert_eq!(err2, "the notebook did not open");
}

#[test]
fn clipboard_is_the_platforms() {
    let sys = Rc::new(FakeSystemClipboard::new());
    let clipboard = PlatformClipboardBridge::new(sys.clone());
    let rich =
        ClipboardData::with_html("- zażółć gęślą jaźń", "<ul><li>zażółć gęślą jaźń</li></ul>");
    clipboard.set_mime_data(Some(rich.clone()), ClipboardMode::Clipboard);
    assert_eq!(
        sys.clipboard.borrow().as_deref(),
        Some("- zażółć gęślą jaźń")
    );
    // Editor's own copy: its HTML is preserved while system text matches.
    assert_eq!(clipboard.mime_data(ClipboardMode::Clipboard), Some(rich));

    // Another app overwrites system clipboard: plain text returned without stale HTML.
    *sys.clipboard.borrow_mut() = Some("z innej aplikacji".to_owned());
    let from_other = clipboard.mime_data(ClipboardMode::Clipboard).expect("data");
    assert_eq!(from_other.text, "z innej aplikacji");
    assert_eq!(from_other.html, None);

    // Primary selection is kept separate from clipboard.
    clipboard.set_text("środkowy klik", ClipboardMode::Selection);
    assert_eq!(
        sys.primary_selection.borrow().as_deref(),
        Some("środkowy klik")
    );
    assert_eq!(
        clipboard.text(ClipboardMode::Clipboard),
        "z innej aplikacji"
    );
    assert!(clipboard.image_png().is_empty());
}

#[test]
fn pictures_through_the_platform() {
    let platform = Rc::new(FakeImagePlatform::new());
    *platform.formats.borrow_mut() = vec!["png".to_owned(), "webp".to_owned()];
    platform.set_decoder(|bytes, max_side| {
        if bytes.len() != 3 {
            return None;
        }
        let side = if max_side > 0 { max_side.min(4) } else { 4 };
        Some(Pixels {
            width: side,
            height: 1,
            rgba: vec![255; side as usize * 4],
        })
    });
    let codec = PlatformPictureCodecBridge::new(platform);
    assert!(codec.can_decode("PNG"));
    assert!(codec.can_decode("webp"));
    assert!(!codec.can_decode("heic"));

    let pixels = codec.decode(b"abc", 2);
    assert_eq!(pixels.width, 2);
    assert_eq!(pixels.height, 1);
    assert!(codec.decode(b"not a picture", 0).is_null());

    let png = codec.encode(&pixels, "png");
    assert!(png.starts_with(b"\x89PNG"));
    assert!(codec.encode(&pixels, "jpeg").is_empty());

    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="45"/>"#;
    assert_eq!(
        codec.svg_size(svg, "svg"),
        Some(SvgSize {
            width: 120,
            height: 45
        })
    );
    assert_eq!(codec.svg_size(svg, "png"), None);
    assert_eq!(
        parse_svg_size(br#"<!-- c --><svg viewBox="0 0 12.2 34.1"/>"#),
        Some(SvgSize {
            width: 13,
            height: 35
        })
    );
}

#[test]
fn urls_open_through_the_platform() {
    let opener = Rc::new(FakeUrlOpener::new());
    let bridge = PlatformUrlBridge::new(opener.clone());
    assert!(bridge.open_url("https://pl.wikipedia.org/wiki/Żółw"));
    assert!(bridge.open_local_file("/home/u/Notatki/kopie zapasowe"));
    opener.opens_urls.set(false);
    assert!(!bridge.open_url("mailto:jan@example.org"));
    assert_eq!(
        opener.opened_urls.borrow().as_slice(),
        &[
            "https://pl.wikipedia.org/wiki/%C5%BB%C3%B3%C5%82w",
            "file:///home/u/Notatki/kopie%20zapasowe",
            "mailto:jan@example.org",
        ]
    );
}
