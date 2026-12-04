//! Property tests: every period's name reads back to its start, in every usable format the
//! tests know; typed phrases never panic.

use brulion_dates::{Date, Now, QtLocale, UiLocale, Weekday};
use brulion_periodic::*;
use proptest::prelude::*;

fn any_date() -> impl Strategy<Value = Date> {
    (1i16..=9998, 1i8..=12, 1i8..=28).prop_map(|(y, m, d)| Date::new(y, m, d).unwrap())
}

proptest! {
    #[test]
    fn weekly_names_read_back(date in any_date(), format in prop::sample::select(vec![
        "yyyy-'W'ww", "yyyy-'W'w", "'Tydzień' ww yyyy", "yyyy/'W'ww", "'Tydz.' w, yyyy",
    ])) {
        let name = name_for(Period::Week, date, format, QtLocale::C);
        prop_assert!(!name.is_empty());
        prop_assert_eq!(date_from_name(Period::Week, &name, format), period_start(Period::Week, date));
        prop_assert_eq!(date_from_name(Period::Week, &name.to_uppercase(), format), period_start(Period::Week, date));
    }

    #[test]
    fn monthly_names_read_back(date in any_date(), format in prop::sample::select(vec![
        "yyyy-MM", "MMMM yyyy", "MMM yyyy", "yyyy/MM", "MM.yyyy", "yyyy-MM 'miesiąc'", "Myyyy",
    ])) {
        for locale in [QtLocale::C, QtLocale::Polish] {
            let name = name_for(Period::Month, date, format, locale);
            prop_assert_eq!(date_from_name(Period::Month, &name, format), period_start(Period::Month, date), "{}", name);
        }
    }

    #[test]
    fn phrases_never_panic(text in "\\PC{0,24}") {
        let now = Now::floating(Date::new(2026, 11, 3).unwrap().at(10, 0, 0, 0));
        for period in [Period::Week, Period::Month] {
            if let Some(start) = parse_period_phrase(period, &text, &now, Weekday::Monday, UiLocale::Polish, None) {
                prop_assert_eq!(period_start(period, start), Some(start));
            }
            let _ = date_from_name(period, &text, default_file_format(period));
            let _ = periodic_note_from_path(&text, &PeriodicSettings::default());
        }
    }
}
