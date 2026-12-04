//! Property tests: any text is read without a panic; a rule read is kept and read back; a next
//! run is always later than the run before it.

use brulion_dates::{Date, DateSpec, Now, TimeZone, UiLocale, compare_date_specs, make_time};
use brulion_schedule::*;
use proptest::prelude::*;

fn phrase() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just("codziennie"),
            Just("co"),
            Just("3"),
            Just("godziny"),
            Just("o"),
            Just("7:30"),
            Just("w"),
            Just("poniedziałki"),
            Just("dni robocze"),
            Just("every"),
            Just("day"),
            Just("at"),
            Just("9am"),
            Just("täglich"),
            Just("um"),
            Just("jutro"),
            Just("piątek"),
            Just("po wykonaniu"),
            Just("minut"),
            Just("żółw"),
            Just("!"),
            Just("."),
        ],
        0..6,
    )
    .prop_map(|w| w.join(" "))
}

proptest! {
    #[test]
    fn phrases_read_and_kept(text in phrase(), locale in prop::sample::select(vec![UiLocale::Polish, UiLocale::English, UiLocale::German])) {
        let zone = TimeZone::get("Europe/Warsaw").unwrap();
        let now = Now::new(Date::new(2026, 11, 22).unwrap().at(10, 0, 0, 0), zone.clone());
        if let Ok(when) = parse_when(&text, &now, locale) {
            prop_assert!(when.is_valid());
            prop_assert_eq!(when_from_json(&when_to_json(&when)), Some(when.clone()));
            let _ = describe_when(&when, locale, Some(now.date()));
            let after = DateSpec::new(now.date(), make_time(10, 0));
            if let Some(next) = next_run(&when, &after, &zone) {
                prop_assert!(compare_date_specs(&next, &after).is_gt(), "{:?} → {}", when, next);
            }
        }
    }

    #[test]
    fn any_text_is_safe(text in "\\PC{0,30}") {
        let now = Now::floating(Date::new(2026, 11, 22).unwrap().at(10, 0, 0, 0));
        let _ = parse_when(&text, &now, UiLocale::Polish);
        let _ = parse_schedules(text.as_bytes());
    }
}
