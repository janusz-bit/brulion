//! Property tests: the line format reads back what it wrote, the parser takes anything, the
//! redaction is idempotent and keeps text without triggers.

use brulion_log::*;
use jiff::tz::TimeZone;
use proptest::prelude::*;

fn zone() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("the zone database")
}

fn level() -> impl Strategy<Value = Level> {
    prop::sample::select(Level::ALL.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn a_line_reads_back(
        time in -2_000_000_000_000i64..4_000_000_000_000,
        level in level(),
        category in "[a-z.]{1,20}",
        message in "[a-zA-Ząćęłńóśźż0-9 \t\n:#/🦕]{0,60}",
        repeat in 1i32..50,
        later in 0i64..100_000,
    ) {
        let z = zone();
        // Times as the file keeps them: whole milliseconds of wall-clock time read back.
        let time = parse_time(&format_time(time, &z), &z).unwrap();
        let e = Entry {
            time,
            level,
            category,
            message: message.trim_start_matches('\t').replace('\n', "\nx"),
            repeat,
            last_time: if repeat > 1 { time + later } else { 0 },
            ..Entry::default()
        };
        let parsed = parse_lines(&format_line(&e, &z), &z);
        prop_assert_eq!(parsed.len(), 1);
        let mut expected = e.clone();
        if repeat > 1 {
            expected.last_time = parse_time(&format_time(e.last_time, &z), &z).unwrap();
        }
        prop_assert_eq!(&parsed[0], &expected);
    }

    #[test]
    fn the_parser_takes_anything(text in "\\PC{0,200}", raw in prop::collection::vec(any::<u8>(), 0..200)) {
        let z = zone();
        for t in [text, String::from_utf8_lossy(&raw).into_owned()] {
            let entries = parse_lines(&t, &z);
            for e in &entries {
                prop_assert!(!format_line(e, &z).is_empty());
            }
        }
    }

    #[test]
    fn stamps_read_back(ms in -60_000_000_000_000i64..250_000_000_000_000) {
        let z = zone();
        let text = format_time(ms, &z);
        prop_assert_eq!(text.len(), 23);
        // A stamp names the same wall-clock time again (in a fold the first instant).
        let back = parse_time(&text, &z).unwrap();
        prop_assert_eq!(format_time(back, &z), text);
    }

    #[test]
    fn redaction_is_idempotent(text in "[a-zA-Z0-9 =:@\"/?&;.,_\\-\\\\\n\tżó🦕*]{0,120}") {
        let once = redact_patterns(&text);
        prop_assert_eq!(redact_patterns(&once), once.clone());
    }

    #[test]
    fn text_without_triggers_stays(text in "[a-zA-Z0-9 ,.;żółćę\n]{0,200}") {
        prop_assume!(!text.contains("Basic") && !text.contains("Bearer") && !text.contains("eyJ"));
        prop_assert_eq!(redact_patterns(&text), text);
    }

    #[test]
    fn truncation_keeps_whole_characters(n in 3990usize..4010, tail in "[a😀ż]{0,4}") {
        let text = "😀".repeat(n / 2) + &tail;
        let cut = truncate_message(&text);
        let units = text.encode_utf16().count();
        if units <= MAX_MESSAGE_CHARS {
            prop_assert_eq!(cut, text);
        } else {
            prop_assert!(cut.contains("… [+"));
            let kept = &cut[..cut.find('…').unwrap()];
            prop_assert!(kept.encode_utf16().count() <= MAX_MESSAGE_CHARS);
            prop_assert!(text.starts_with(kept));
        }
    }
}
