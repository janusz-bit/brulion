//! Property tests for `brulion-app-entry`.

use std::rc::Rc;

use brulion_app_entry::testing::{FakeDesktopEnv, FakeSystemClipboard};
use brulion_app_entry::{
    ClipboardData, ClipboardMode, JournalViewState, PlatformClipboardBridge, decode_saved_state,
    encode_saved_state, journal_metrics, linux_start, parse_svg_size, text_column,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn saved_state_round_trip(
        year in 2000u16..2099u16,
        month in 1u8..=12u8,
        day in 1u8..=28u8,
        offset_i in -10_000i32..10_000i32,
        block in prop::option::of(0i32..500i32),
        into_i in 0i32..5000i32,
    ) {
        let state = JournalViewState {
            date: format!("{year:04}-{month:02}-{day:02}"),
            offset: offset_i as f32,
            block,
            into_block: if block.is_some() { into_i as f32 } else { 0.0 },
        };
        let json = encode_saved_state(&state);
        let decoded = decode_saved_state(&json).expect("valid round-trip");
        prop_assert_eq!(decoded, state);
    }

    #[test]
    fn decode_saved_state_never_panics(input in ".*") {
        let _ = decode_saved_state(&input);
    }

    #[test]
    fn linux_start_picks_last_vault_not_at_zero(
        args in prop::collection::vec(
            prop_oneof![
                Just("--vault".to_owned()),
                Just("--profile".to_owned()),
                Just("".to_owned()),
                "[a-zA-Z0-9/_ąćęłńóśźż ]{1,16}",
            ],
            1..12,
        ),
    ) {
        let env = FakeDesktopEnv::default();
        let res = linux_start(&args, "/fonts", &env);
        let last_vault_idx = args.iter().rposition(|a| a == "--vault").filter(|&i| i > 0);
        let expected = last_vault_idx
            .and_then(|i| args.get(i + 1))
            .filter(|v| !v.is_empty());
        match (res, expected) {
            (Ok(d), Some(v)) => prop_assert_eq!(&d.start.notebook, v),
            (Err(_), None) => {}
            (other, exp) => {
                return Err(TestCaseError::fail(format!(
                    "mismatch: {other:?} vs {exp:?}"
                )));
            }
        }
    }

    #[test]
    fn text_column_invariants(view_width in 0.0f32..4000.0f32, touch in prop::bool::ANY) {
        let m = journal_metrics(touch);
        let col = text_column(view_width, m);
        let expected_pad = if view_width < m.compact_below {
            m.compact_padding
        } else {
            m.padding
        };
        prop_assert!(col.x >= expected_pad);
        prop_assert!(col.width >= 120.0);
        prop_assert!(col.width <= m.measure);
    }

    #[test]
    fn clipboard_slots_stay_independent(
        clip_text in "[a-zA-Z0-9 ąćęłńóśźż]{0,30}",
        clip_html in "[a-z<> ąćęłńóśźż]{0,30}",
        sel_text in "[a-zA-Z0-9 ąćęłńóśźż]{0,30}",
    ) {
        let sys = Rc::new(FakeSystemClipboard::new());
        let bridge = PlatformClipboardBridge::new(sys);
        bridge.set_mime_data(
            Some(ClipboardData::with_html(clip_text.clone(), clip_html.clone())),
            ClipboardMode::Clipboard,
        );
        bridge.set_text(sel_text.clone(), ClipboardMode::Selection);
        let c = bridge.mime_data(ClipboardMode::Clipboard).expect("clip");
        let s = bridge.mime_data(ClipboardMode::Selection).expect("sel");
        prop_assert_eq!(c.text, clip_text);
        prop_assert_eq!(c.html.as_deref(), Some(clip_html.as_str()));
        prop_assert_eq!(s.text, sel_text);
        prop_assert_eq!(s.html, None);
    }

    #[test]
    fn parse_svg_size_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        let _ = parse_svg_size(&bytes);
    }
}
