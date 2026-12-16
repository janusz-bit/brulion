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

    #[test]
    fn many_token_weekly_names_read_back(
        date in any_date(),
        unit in prop::sample::select(vec!["wyyyy", "wwyyyy", "w-yyyy ", "'Tydzień' w yy-yyyy "]),
        count in 1usize..=40,
    ) {
        let format = unit.repeat(count);
        prop_assume!(format.chars().count() <= MAX_FORMAT_CHARS);
        let name = name_for(Period::Week, date, &format, QtLocale::C);
        prop_assert!(!name.is_empty());
        prop_assert_eq!(date_from_name(Period::Week, &name, &format), period_start(Period::Week, date));
        prop_assert_eq!(date_from_name(Period::Week, &name.to_uppercase(), &format), period_start(Period::Week, date));
    }

    #[test]
    fn arbitrary_formats_and_names_never_panic(format in "\\PC{0,40}", name in "\\PC{0,40}") {
        for period in [Period::Week, Period::Month] {
            let usable = is_usable_format(period, &format);
            let written = name_for(period, Date::new(2026, 12, 31).unwrap(), &format, QtLocale::Polish);
            if usable {
                let read = date_from_name(period, &written, &format);
                // A usable format reads its own name back.
                prop_assert_eq!(read, period_start(period, Date::new(2026, 12, 31).unwrap()), "{}", written);
            }
            let _ = date_from_name(period, &name, &format);
            let settings = PeriodicSettings {
                weekly_file_format: format.clone(),
                monthly_file_format: format.clone(),
                ..PeriodicSettings::default()
            };
            let _ = periodic_note_from_path(&format!("journals/{name}.md"), &settings);
        }
    }

    #[test]
    fn adversarial_digit_names_never_panic(
        name in "[0-9]{0,60}",
        unit in prop::sample::select(vec!["wyyyy", "wwyyyy", "wyy", "w"]),
        count in 1usize..=12,
    ) {
        let format = format!("{}yyyy", unit.repeat(count));
        let read = date_from_name(Period::Week, &name, &format);
        if let Some(start) = read {
            prop_assert_eq!(name_for(Period::Week, start, &format, QtLocale::C), name);
        }
    }
}
