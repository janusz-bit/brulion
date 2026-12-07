//! Property tests for `brulion-app-calendars`.

use std::collections::HashSet;

use brulion_app_calendars::{
    EventDetails, PALETTE, SubscriptionUpdate, default_task_page, error_text,
    format::apply_subscription_values, journal_line_from_details, next_palette_color,
    password_file_path, periods_text, read_secret_file, saving_problem_text, write_secret_file,
};
use brulion_caldav::eventchange::EventProblem;
use brulion_caldav::files::MemFiles;
use brulion_caldav::freebusy::{BusyKind, BusyPeriod};
use brulion_caldav::store::Subscription;
use brulion_util::unicode::is_letter_or_number;
use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use proptest::prelude::*;

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw bundled")
}

proptest! {
    #[test]
    fn palette_color_assignment_always_picks_palette_entry(
        used_mask in 0u16..(1u16 << 10),
        count in 1usize..30,
    ) {
        let mut used = HashSet::new();
        for (i, &c) in PALETTE.iter().enumerate() {
            if (used_mask & (1u16 << i)) != 0 {
                used.insert(c.to_owned());
            }
        }
        let mut next = 0usize;
        let mut picked = Vec::with_capacity(count);
        for _ in 0..count {
            let color = next_palette_color(&used, &mut next);
            let in_palette = PALETTE.contains(&color.as_str());
            prop_assert!(in_palette);
            picked.push(color);
        }
        let unused_count = PALETTE.len() - used.len();
        let prefix = picked.len().min(unused_count);
        let prefix_unique: HashSet<&str> = picked[..prefix].iter().map(String::as_str).collect();
        let all_unused = picked[..prefix].iter().all(|c| !used.contains(c));
        prop_assert_eq!(prefix_unique.len(), prefix);
        prop_assert!(all_unused);
    }

    #[test]
    fn default_task_page_ends_with_md_and_uses_folder(
        name in ".{0,60}",
        folder in "[A-Za-z0-9_ -]{0,20}",
        pl in any::<bool>(),
    ) {
        let lang = if pl { "pl" } else { "en" };
        let page = default_task_page(&name, &folder, lang);
        let expected_folder = if !folder.is_empty() {
            folder.as_str()
        } else if pl {
            "Kalendarze"
        } else {
            "Calendars"
        };
        let expected_prefix = format!("{expected_folder}/");
        let starts_ok = page.starts_with(&expected_prefix);
        let ends_ok = page.ends_with(".md");
        let stem_non_empty = page.len() > expected_prefix.len() + 3;
        prop_assert!(starts_ok);
        prop_assert!(ends_ok);
        prop_assert!(stem_non_empty);
    }

    #[test]
    fn password_file_path_keeps_only_safe_chars(
        folder in "/[a-z]{1,12}",
        account_id in ".{0,40}",
    ) {
        let path = password_file_path(&folder, &account_id);
        let prefix = format!("{folder}/caldav-");
        let starts_ok = path.starts_with(&prefix);
        prop_assert!(starts_ok);
        let suffix = &path[prefix.len()..];
        let all_safe = suffix.chars().all(|c| is_letter_or_number(c) || c == '-');
        prop_assert!(all_safe);
        let empty_folder = password_file_path("", &account_id);
        prop_assert!(empty_folder.is_empty());
    }

    #[test]
    fn error_text_and_saving_problem_non_empty(code in "[a-zA-Z0-9_-]{1,24}") {
        let text = error_text(&code);
        prop_assert!(!text.is_empty());
        for problem in [
            EventProblem::NoCalendar,
            EventProblem::Subscription,
            EventProblem::ReadOnly,
            EventProblem::NoEvents,
            EventProblem::EventsHidden,
            EventProblem::NotFound,
            EventProblem::NoOccurrence,
            EventProblem::NoTitle,
            EventProblem::NoStart,
            EventProblem::EndBeforeStart,
            EventProblem::AllDayWithTime,
            EventProblem::UnknownRule,
            EventProblem::OccurrenceRule,
            EventProblem::NotInvited,
            EventProblem::NoAnswer,
            EventProblem::NotOrganizer,
            EventProblem::NoAddress,
        ] {
            let msg = saving_problem_text(problem);
            prop_assert!(!msg.is_empty());
        }
    }

    #[test]
    fn subscription_refresh_minutes_clamped(raw in -100_000i32..100_000i32) {
        let mut sub = Subscription::default();
        let update = SubscriptionUpdate {
            refresh_minutes: Some(raw),
            ..SubscriptionUpdate::default()
        };
        apply_subscription_values(&mut sub, &update);
        let in_bounds = (15..=10_080).contains(&sub.refresh_minutes);
        prop_assert!(in_bounds);
    }

    #[test]
    fn periods_text_contains_en_dash_for_every_period(
        offsets in prop::collection::vec((0i64..48 * 3600, 60i64..4 * 3600), 1..6),
    ) {
        let base = Timestamp::from_second(1_796_025_600).expect("valid timestamp");
        let periods: Vec<BusyPeriod> = offsets
            .iter()
            .map(|&(start_off, dur)| BusyPeriod {
                start: Timestamp::from_second(base.as_second() + start_off).expect("start"),
                end: Timestamp::from_second(base.as_second() + start_off + dur).expect("end"),
                kind: BusyKind::Busy,
            })
            .collect();
        let text = periods_text(&periods, date(2026, 11, 30), &warsaw());
        let dashes = text.chars().filter(|&c| c == '–').count();
        let commas = text.matches(", ").count();
        prop_assert_eq!(dashes, periods.len());
        prop_assert_eq!(commas + 1, periods.len());
    }

    #[test]
    fn journal_line_never_has_newline_before_location(
        title in ".{1,80}",
        location in ".{0,60}",
        calendar_name in "[A-Za-zĄĆĘŁŃÓŚŹŻąćęłńóśźż0-9 ]{0,24}",
    ) {
        let details = EventDetails {
            title,
            location,
            calendar_name,
            start_date: "2026-11-21".to_owned(),
            start_time: "13:00".to_owned(),
            end_date: "2026-11-21".to_owned(),
            end_time: "14:00".to_owned(),
            ..EventDetails::default()
        };
        let line = journal_line_from_details(&details);
        let starts_bullet = line.starts_with("- 13:00–14:00 ");
        let lines: Vec<&str> = line.split('\n').collect();
        let line_count_ok = lines.len() == 1 || (lines.len() == 2 && lines[1].starts_with("  location:: "));
        prop_assert!(starts_bullet);
        prop_assert!(line_count_ok);
    }

    #[test]
    fn secret_file_round_trips_and_deletes_on_empty(
        secret in "[A-Za-z0-9ĄĆĘŁŃÓŚŹŻąćęłńóśźż!@#%^&*_+-]{1,64}",
        account in "[a-z0-9-]{1,16}",
    ) {
        let files = MemFiles::new();
        let path = password_file_path("/secrets", &account);
        let wrote = write_secret_file(&files, &path, &secret);
        prop_assert!(wrote);
        let read_back = read_secret_file(&files, &path);
        prop_assert_eq!(read_back, secret);
        let cleared = write_secret_file(&files, &path, "");
        prop_assert!(cleared);
        let after = read_secret_file(&files, &path);
        prop_assert!(after.is_empty());
    }
}
