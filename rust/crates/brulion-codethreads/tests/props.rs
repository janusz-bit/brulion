//! Property tests: a time written reads back; settling, snoozing and their undoing read back and
//! keep the page; any day count is safe (no panic past the calendar's end).

use brulion_codethreads::*;
use jiff::civil::{DateTime, date};
use proptest::prelude::*;

fn time() -> impl Strategy<Value = DateTime> {
    (-9998i16..=9999, 1i8..=12, 1i8..=28, 0i8..24, 0i8..60)
        .prop_filter("no year 0 in Qt's calendar", |(y, ..)| *y != 0)
        .prop_map(|(y, m, d, h, min)| date(y, m, d).at(h, min, 0, 0))
}

fn page() -> impl Strategy<Value = String> {
    (
        proptest::collection::vec("[a-z]{1,8}: [a-zżółć0-9 ]{0,10}", 0..4),
        "[^\\r\\n]{0,30}",
        any::<bool>(),
    )
        .prop_map(|(keys, body, frontmatter)| {
            if frontmatter {
                format!(
                    "---\n{}---\n- 🧑 {body}\n",
                    keys.iter().map(|k| format!("{k}\n")).collect::<String>()
                )
            } else {
                format!("- 🧑 {body}\n")
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn times_read_back(t in time()) {
        prop_assert_eq!(parse_time(&format_time(t)), Some(t));
    }

    #[test]
    fn settling_reads_back(content in page(), t in time()) {
        let settled = settle(&content, t);
        prop_assert_eq!(read_state(&settled).settled, Some(t));
        prop_assert!(read_state(&settled).snoozed_until.is_none());
        let snoozed = snooze(&settled, Some(t));
        prop_assert!(read_state(&snoozed).settled.is_none());
        prop_assert_eq!(read_state(&snoozed).snoozed_until, Some(t));
        let woken = reactivated(&snoozed);
        prop_assert_eq!(read_state(&woken), State::default());
        prop_assert_eq!(reactivated(&woken), woken.clone());
    }

    #[test]
    fn any_day_count_is_safe(t in time(), days in any::<i64>()) {
        let now = date(2026, 11, 28).at(12, 0, 0, 0);
        let s = State { settled: Some(t), ..State::default() };
        let _ = settles_from_inactivity(&State::default(), &Facts::default(), Some(t), now, days, false);
        let _ = removes_worktree(&s, PullRequest::None, Cleanup::Days(days), now, 0, false);
        let _ = removes_idle_worktree(Some(t), days, now, 0, false);
    }
}
