//! Property tests: the window machine keeps its promises for any recording and anything heard, the
//! text helpers never panic and keep their limits, the /proc readers read or refuse any bytes.

use brulion_speech::{
    LiveRules, LiveWindows, Segment, parse_proc_stat, parse_process_time, speech_threads,
    spoken_segments, text_tail, without_loops, without_repeat,
};
use brulion_util::strings::utf16_len;
use proptest::prelude::*;

fn text() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-zżółćA-Z0-9 .,…\\[\\]()*♪😀\n-]{0,60}").expect("a pattern")
}

fn segment() -> impl Strategy<Value = Segment> {
    (-500i64..40000, -500i64..40000, text()).prop_map(|(a, b, t)| Segment::new(a, b, t))
}

proptest! {
    #[test]
    fn windows_never_go_backwards(
        chunks in proptest::collection::vec(0usize..4000, 1..20),
        heard in proptest::collection::vec(proptest::collection::vec(segment(), 0..5), 20),
    ) {
        let mut live = LiveWindows::new(1000);
        let mut last_from = 0;
        for (i, n) in chunks.iter().enumerate() {
            live.append(&vec![0.1; *n]);
            if live.due() {
                let w = live.take();
                prop_assert!(!w.is_null());
                prop_assert!(w.from >= last_from, "{} < {last_from}", w.from);
                prop_assert!(w.to - w.from <= live.rules().longest_ms);
                prop_assert_eq!(w.samples.len() as i64, w.to - w.from);
                last_from = w.from;
                live.heard(&w, &heard[i]);
            }
            prop_assert!(live.recorded_ms() >= 0);
            let text = live.text();
            prop_assert_eq!(text.trim(), text.as_str());
        }
    }

    #[test]
    fn text_helpers_keep_their_limits(t in text(), max in -3i32..40) {
        let tail = text_tail(&t, max);
        if max <= 0 {
            prop_assert_eq!(tail, "");
        } else {
            let shown = tail.strip_prefix('…').unwrap_or(&tail);
            prop_assert!(utf16_len(shown) <= max as usize || !tail.starts_with('…'));
            prop_assert!(t.trim().ends_with(shown));
        }
        let unlooped = without_loops(&t);
        prop_assert!(utf16_len(&unlooped) <= utf16_len(&t));
        let again = without_loops(&unlooped);
        prop_assert!(utf16_len(&again) <= utf16_len(&unlooped));
        let repeated = without_repeat(&t, &t);
        prop_assert!(utf16_len(&repeated) <= utf16_len(t.trim()));
    }

    #[test]
    fn spoken_segments_are_trimmed_and_ordered(segments in proptest::collection::vec(segment(), 0..8)) {
        let kept = spoken_segments(&segments);
        prop_assert!(kept.len() <= segments.len());
        for s in &kept {
            prop_assert!(!s.text.is_empty());
            prop_assert_eq!(s.text.trim(), s.text.as_str());
        }
    }

    #[test]
    fn proc_files_are_read_or_refused(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
        let _ = parse_proc_stat(&bytes);
        let _ = parse_process_time(&bytes);
    }

    #[test]
    fn threads_are_between_one_and_four(fast in -2i32..20, cpus in -2i32..64, busy in -2.0f64..80.0) {
        let n = speech_threads(fast, cpus, busy);
        prop_assert!((1..=4).contains(&n));
    }

    #[test]
    fn rules_of_any_size_work(step in 1i64..5000, length in 1i64..20000, longest in 1i64..40000, n in 1usize..20000) {
        let rules = LiveRules { step_ms: step, length_ms: length, longest_ms: longest, ..LiveRules::default() };
        let mut live = LiveWindows::with_rules(1000, rules);
        live.append(&vec![0.0; n]);
        let w = live.take();
        prop_assert!(w.is_null() || w.to - w.from <= longest);
    }
}
