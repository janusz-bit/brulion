//! Human-friendly date formats for the UI (`dates/format.h`): "dziś 09:00", "jutro", "pt 17 paź";
//! "heute 09:00", "Fr., 17. Okt.".

use jiff::civil::Date;

use crate::calendar::{DateSpec, clock_time, day_of_week, days_to};
use crate::names::{NameForm, UiLocale, month_name, weekday_name};

/// "wczoraj" / "dziś" / "jutro" ("yesterday", "today", "tomorrow"; "gestern", "heute", "morgen")
/// for -1, 0 and 1 days from today; "" for any other.
pub fn relative_day_word(days: i64, locale: UiLocale) -> &'static str {
    if !(-1..=1).contains(&days) {
        return "";
    }
    let words = match locale {
        UiLocale::Polish => ["wczoraj", "dziś", "jutro"],
        UiLocale::German => ["gestern", "heute", "morgen"],
        UiLocale::English => ["yesterday", "today", "tomorrow"],
    };
    words[(days + 1) as usize]
}

/// A date without relative words: "pt 17 paź" / "Fri, Oct 17" / "Fr., 17. Okt."; with the year
/// ("17 paź 2027", "Oct 17, 2027", "17. Okt. 2027") when `current_year` is given and differs.
pub fn format_date_short(date: Date, locale: UiLocale, current_year: Option<i32>) -> String {
    let day = date.day();
    let month = month_name(i64::from(date.month()), locale, NameForm::Short);
    let weekday = weekday_name(i64::from(day_of_week(date)), locale, NameForm::Short);
    let same_year = current_year.is_none_or(|y| y == i32::from(date.year()));
    let year = date.year();
    match (locale, same_year) {
        (UiLocale::Polish, true) => format!("{weekday} {day} {month}"),
        (UiLocale::Polish, false) => format!("{day} {month} {year}"),
        (UiLocale::German, true) => format!("{weekday}, {day}. {month}"),
        (UiLocale::German, false) => format!("{day}. {month} {year}"),
        (UiLocale::English, true) => format!("{weekday}, {month} {day}"),
        (UiLocale::English, false) => format!("{month} {day}, {year}"),
    }
}

/// A date relative to `today`, plus the 24-hour time when the spec has one: yesterday / today /
/// tomorrow as words, other days of today's year as "pt 17 paź", other years with the year;
/// "dziś 09:00", "pt 17 paź 18:30". Without `today` (the C++'s invalid date) no relative words,
/// and the year always shows.
pub fn format_human(spec: &DateSpec, locale: UiLocale, today: Option<Date>) -> String {
    let mut out = today
        .map_or("", |t| relative_day_word(days_to(t, spec.date), locale))
        .to_string();
    if out.is_empty() {
        // (Without a "today" the year always shows: the C++ passes year 0, which no date has.)
        out = format_date_short(
            spec.date,
            locale,
            Some(today.map_or(0, |t| i32::from(t.year()))),
        );
    }
    if let Some(time) = spec.time {
        out.push(' ');
        out.push_str(&clock_time(time));
    }
    out
}

/// The date picker's short date, always with the weekday: "pt, 17 paź" / "Fri, Oct 17" /
/// "Fr., 17. Okt."; the year after it when it is not `current_year`.
pub fn format_date_with_weekday(date: Date, locale: UiLocale, current_year: i32) -> String {
    let weekday = weekday_name(i64::from(day_of_week(date)), locale, NameForm::Short);
    let month = month_name(i64::from(date.month()), locale, NameForm::Short);
    let day = date.day();
    let year = (i32::from(date.year()) != current_year).then(|| date.year().to_string());
    match locale {
        UiLocale::Polish => {
            format!("{weekday}, {day} {month}") + &year.map(|y| format!(" {y}")).unwrap_or_default()
        }
        UiLocale::German => {
            format!("{weekday}, {day}. {month}")
                + &year.map(|y| format!(" {y}")).unwrap_or_default()
        }
        UiLocale::English => {
            format!("{weekday}, {month} {day}")
                + &year.map(|y| format!(", {y}")).unwrap_or_default()
        }
    }
}
