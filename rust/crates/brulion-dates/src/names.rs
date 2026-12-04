//! Weekday and month names and small language helpers (`dates/names.h`).

use jiff::civil::Date;

use crate::calendar::day_of_week;

/// The language of user-visible date texts (the UI language). Files always use canonical
/// English tokens; English is the default UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiLocale {
    Polish,
    English,
    German,
}

/// The grammatical form of a Polish name. English and German names have no cases: every form
/// except Short gives the full name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NameForm {
    /// "środa", "październik" (also the English full name).
    Nominative,
    /// "środy", "października" ("15 października").
    Genitive,
    /// "środę" ("w środę"); months: same as nominative.
    Accusative,
    /// "śr", "paź" / "Wed", "Oct".
    Short,
}

type Names7 = [&'static str; 7];
type Names12 = [&'static str; 12];

const PL_WEEKDAYS: Names7 = [
    "poniedziałek",
    "wtorek",
    "środa",
    "czwartek",
    "piątek",
    "sobota",
    "niedziela",
];
const PL_WEEKDAYS_GEN: Names7 = [
    "poniedziałku",
    "wtorku",
    "środy",
    "czwartku",
    "piątku",
    "soboty",
    "niedzieli",
];
const PL_WEEKDAYS_ACC: Names7 = [
    "poniedziałek",
    "wtorek",
    "środę",
    "czwartek",
    "piątek",
    "sobotę",
    "niedzielę",
];
const PL_WEEKDAYS_SHORT: Names7 = ["pn", "wt", "śr", "czw", "pt", "sob", "nd"];
const EN_WEEKDAYS: Names7 = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const EN_WEEKDAYS_SHORT: Names7 = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const DE_WEEKDAYS: Names7 = [
    "Montag",
    "Dienstag",
    "Mittwoch",
    "Donnerstag",
    "Freitag",
    "Samstag",
    "Sonntag",
];
const DE_WEEKDAYS_SHORT: Names7 = ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."];

const PL_MONTHS: Names12 = [
    "styczeń",
    "luty",
    "marzec",
    "kwiecień",
    "maj",
    "czerwiec",
    "lipiec",
    "sierpień",
    "wrzesień",
    "październik",
    "listopad",
    "grudzień",
];
const PL_MONTHS_GEN: Names12 = [
    "stycznia",
    "lutego",
    "marca",
    "kwietnia",
    "maja",
    "czerwca",
    "lipca",
    "sierpnia",
    "września",
    "października",
    "listopada",
    "grudnia",
];
const PL_MONTHS_SHORT: Names12 = [
    "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
];
const EN_MONTHS: Names12 = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const EN_MONTHS_SHORT: Names12 = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DE_MONTHS: Names12 = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
const DE_MONTHS_SHORT: Names12 = [
    "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sep.", "Okt.", "Nov.", "Dez.",
];

fn pick<const N: usize>(names: &[&'static str; N], one_based: i64) -> &'static str {
    if one_based < 1 || one_based > N as i64 {
        return "";
    }
    names[(one_based - 1) as usize]
}

fn polish_weekday_table(form: NameForm) -> &'static Names7 {
    match form {
        NameForm::Genitive => &PL_WEEKDAYS_GEN,
        NameForm::Accusative => &PL_WEEKDAYS_ACC,
        NameForm::Short => &PL_WEEKDAYS_SHORT,
        NameForm::Nominative => &PL_WEEKDAYS,
    }
}

fn polish_month_table(form: NameForm) -> &'static Names12 {
    match form {
        NameForm::Genitive => &PL_MONTHS_GEN,
        NameForm::Short => &PL_MONTHS_SHORT,
        NameForm::Nominative | NameForm::Accusative => &PL_MONTHS,
    }
}

/// A Polish weekday name, lower case (1 = Monday … 7 = Sunday; "" outside).
pub fn polish_weekday_name(day_of_week: i64, form: NameForm) -> &'static str {
    pick(polish_weekday_table(form), day_of_week)
}

/// A Polish month name, lower case (1–12; "" outside).
pub fn polish_month_name(month: i64, form: NameForm) -> &'static str {
    pick(polish_month_table(form), month)
}

/// A localised weekday name: Polish lower case ("piątek", "pt"), English and German capitalised
/// ("Friday", "Fri"; "Freitag", "Fr.").
pub fn weekday_name(day_of_week: i64, locale: UiLocale, form: NameForm) -> &'static str {
    let short = form == NameForm::Short;
    let table = match locale {
        UiLocale::Polish => polish_weekday_table(form),
        UiLocale::German if short => &DE_WEEKDAYS_SHORT,
        UiLocale::German => &DE_WEEKDAYS,
        UiLocale::English if short => &EN_WEEKDAYS_SHORT,
        UiLocale::English => &EN_WEEKDAYS,
    };
    pick(table, day_of_week)
}

/// A localised month name: "października" (Genitive) / "October" / "Oktober", "paź" / "Oct" /
/// "Okt." (Short).
pub fn month_name(month: i64, locale: UiLocale, form: NameForm) -> &'static str {
    let short = form == NameForm::Short;
    let table = match locale {
        UiLocale::Polish => polish_month_table(form),
        UiLocale::German if short => &DE_MONTHS_SHORT,
        UiLocale::German => &DE_MONTHS,
        UiLocale::English if short => &EN_MONTHS_SHORT,
        UiLocale::English => &EN_MONTHS,
    };
    pick(table, month)
}

/// The long date of a day's heading: "wtorek, 27 października 2026" / "Tuesday, October 27,
/// 2026" / "Dienstag, 27. Oktober 2026".
pub fn long_date(date: Date, locale: UiLocale) -> String {
    let weekday = weekday_name(i64::from(day_of_week(date)), locale, NameForm::Nominative);
    let month = i64::from(date.month());
    let (day, year) = (date.day(), date.year());
    match locale {
        UiLocale::English => format!(
            "{weekday}, {} {day}, {year}",
            month_name(month, locale, NameForm::Nominative)
        ),
        UiLocale::German => format!(
            "{weekday}, {day}. {} {year}",
            month_name(month, locale, NameForm::Nominative)
        ),
        UiLocale::Polish => format!(
            "{weekday}, {day} {} {year}",
            month_name(month, locale, NameForm::Genitive)
        ),
    }
}

/// The English ordinal: 1st 2nd 3rd 4th 11th 12th 13th 21st 22nd 101st 111th.
pub fn english_ordinal(n: i64) -> String {
    let (mod100, mod10) = (n % 100, n % 10);
    let suffix = if (11..=13).contains(&mod100) {
        "th"
    } else {
        match mod10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{n}{suffix}")
}

/// The Polish plural form of a count: `one` for 1, `few` for 2–4, 22–24, … (not 12–14), else
/// `many`. `polish_plural(5, "tydzień", "tygodnie", "tygodni") == "tygodni"`.
pub fn polish_plural<'a>(n: i64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    if n == 1 {
        return one;
    }
    let (mod10, mod100) = (n % 10, n % 100);
    if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
        few
    } else {
        many
    }
}
