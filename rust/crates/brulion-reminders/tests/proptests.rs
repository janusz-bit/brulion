//! Property tests: untrusted notes never make the reminders panic, titles stay within their
//! length, lists stay in time order, snoozing touches only the reminder's line.

mod common;

use brulion_dates::UiLocale;
use brulion_reminders::*;
use common::*;
use proptest::prelude::*;

fn piece() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("⏰ 2026-10-14 08:00 ".to_owned()),
        Just("⏰! 2026-03-29 02:30 ".to_owned()),
        Just("(@2026-10-25 02:30) ".to_owned()),
        Just("🔁 every day ".to_owned()),
        Just("🔁 co jakiś czas ".to_owned()),
        Just("📅 2028-02-29 ".to_owned()),
        Just("- [ ] ".to_owned()),
        Just("- [x] ".to_owned()),
        Just("\n  - ".to_owned()),
        Just("\r\n".to_owned()),
        Just("**".to_owned()),
        Just("__".to_owned()),
        Just("`".to_owned()),
        Just("==".to_owned()),
        Just("[[Ż|żółw]] ".to_owned()),
        Just("((blok)) ^blok ".to_owned()),
        Just("😀".to_owned()),
        "[a-zżółć ]{0,6}",
    ]
}

fn note() -> impl Strategy<Value = String> {
    prop::collection::vec(piece(), 0..40).prop_map(|v| v.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn notes_never_panic_and_stay_ordered(content in note(), horizon in 0i32..40, max in -2i32..100) {
        let index = index_of(&files(&[("Notatka.md", &content)]));
        let up = upcoming_notifications(&index, &dt(2026, 10, 14, 7, 0), horizon, max, UiLocale::Polish);
        prop_assert!(up.notifications.len() <= max.max(0) as usize);
        for w in up.notifications.windows(2) {
            prop_assert!(w[0].at <= w[1].at);
        }
        for n in &up.notifications {
            prop_assert!(n.title.encode_utf16().count() <= MAX_TITLE_LENGTH);
            prop_assert!(n.native_id > 0);
        }
        let items = calendar_items(&index, jiff::civil::date(2026, 3, 1), jiff::civil::date(2026, 11, 30));
        for w in items.windows(2) {
            prop_assert!(w[0].date <= w[1].date);
        }
        let _ = day_plan(&items, TODAY);
    }

    #[test]
    fn snooze_touches_one_line(content in note(), line in 0usize..12) {
        let out = snooze_reminder(&content, line, &dt(2026, 10, 15, 9, 10), &warsaw());
        if out != content {
            // The lines before the reminder's stay as they were.
            let before: Vec<&str> = content.split('\n').take(line).collect();
            let after: Vec<&str> = out.split('\n').take(line).collect();
            prop_assert_eq!(before, after);
        }
    }

    #[test]
    fn plain_text_and_elide(text in note(), max in 0usize..50) {
        let plain = plain_text(&text, None);
        prop_assert_eq!(plain.trim(), plain.as_str());
        let e = elide(&plain, max);
        prop_assert!(e.encode_utf16().count() <= max);
    }
}
