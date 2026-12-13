//! The vocabulary and regex matchers of the natural-language date parser (see `natural.rs` for the
//! pipeline; `dates/natural_matchers.cpp`). Patterns run on folded, lower-case text; each matcher
//! has a builder that turns a match into a candidate token or rejects it.

use std::sync::OnceLock;

use fancy_regex::{Captures, Regex};
use jiff::civil::Date;

use brulion_text::{regex_alternation, unicode_regex};
use brulion_util::unicode::{is_letter, is_letter_or_number, nfc, to_lower};

use crate::calendar::{
    DateSpec, add_days, add_months, add_years, day_of_week, end_of_month, end_of_week, make_date,
    make_time, start_of_month, start_of_week,
};
use crate::names::UiLocale;
use crate::natural::{Ctx, Daypart, Meridiem, TimeSpec, TokenValue, Weakness};
use crate::vocabulary::{
    LANG_ENGLISH, LANG_GERMAN, LANG_POLISH, Langs, Vocab, collapse_spaces, lookup_month,
    lookup_weekday, month_words, number_words, parser_langs, phrase_alternation, weekday_words,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WeekdayMode {
    Next,
    This,
    NextWeek,
    Last,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Day,
    Week,
    Month,
    Year,
    Hour,
    Minute,
    Quarter,
}

pub(crate) type Caps<'t> = Captures<'t, str>;
pub(crate) type Build = fn(&Caps<'_>, &Ctx<'_>) -> Option<TokenValue>;

pub(crate) struct Matcher {
    pub re: Regex,
    pub build: Build,
}

impl std::fmt::Debug for Matcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Matcher")
            .field("re", &self.re.as_str())
            .finish()
    }
}

// =============================================================================================
// Vocabulary (folded), by language
// =============================================================================================

fn day_words() -> &'static Vocab<i64> {
    static WORDS: OnceLock<Vocab<i64>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut v = Vocab::new();
        v.add(LANG_POLISH, 0, &["dzis", "dzisiaj"]);
        v.add(LANG_POLISH, 1, &["jutro"]);
        v.add(LANG_POLISH, 2, &["pojutrze"]);
        v.add(LANG_POLISH, -1, &["wczoraj"]);
        v.add(LANG_POLISH, -2, &["przedwczoraj"]);
        // Genitive forms, only after "do"/"od"/"na": "do jutra".
        v.add(LANG_POLISH, 1, &["jutra"]);
        v.add(LANG_POLISH, 2, &["pojutrza"]);
        v.add(LANG_ENGLISH, 0, &["today"]);
        v.add(LANG_ENGLISH, 1, &["tomorrow", "tmrw"]);
        v.add(
            LANG_ENGLISH,
            2,
            &["day after tomorrow", "the day after tomorrow"],
        );
        v.add(LANG_ENGLISH, -1, &["yesterday"]);
        v.add(
            LANG_ENGLISH,
            -2,
            &["day before yesterday", "the day before yesterday"],
        );
        v.add(LANG_GERMAN, 0, &["heute"]);
        v.add(LANG_GERMAN, 1, &["morgen"]);
        v.add(LANG_GERMAN, 2, &["ubermorgen", "uebermorgen"]);
        v.add(LANG_GERMAN, -1, &["gestern"]);
        v.add(LANG_GERMAN, -2, &["vorgestern"]);
        v
    })
}

fn needs_preposition(day_word: &str) -> bool {
    day_word == "jutra" || day_word == "pojutrza"
}

/// Words before German "morgen" that make it the noun "Morgen" (morning), not "tomorrow".
fn morning_noun_before(word: &str) -> bool {
    matches!(
        word,
        "guten"
            | "gutem"
            | "schonen"
            | "jeden"
            | "jedem"
            | "den"
            | "der"
            | "dem"
            | "am"
            | "zum"
            | "vom"
            | "diesen"
            | "diesem"
            | "einen"
            | "einem"
            | "eines"
            | "heute"
            | "gestern"
            | "frischen"
    )
}

fn weekday_modes() -> &'static Vocab<WeekdayMode> {
    static MODES: OnceLock<Vocab<WeekdayMode>> = OnceLock::new();
    MODES.get_or_init(|| {
        let mut v = Vocab::new();
        v.add(
            LANG_POLISH,
            WeekdayMode::NextWeek,
            &[
                "przyszly",
                "przyszla",
                "przyszle",
                "przyszlego",
                "przyszlej",
                "nastepny",
                "nastepna",
                "nastepne",
                "nastepnego",
                "nastepnej",
                "kolejny",
                "kolejna",
                "kolejne",
            ],
        );
        v.add(
            LANG_POLISH,
            WeekdayMode::This,
            &["ten", "ta", "te", "tego", "tej"],
        );
        v.add(
            LANG_POLISH,
            WeekdayMode::Next,
            &[
                "najblizszy",
                "najblizsza",
                "najblizsze",
                "najblizszego",
                "najblizszej",
            ],
        );
        v.add(
            LANG_POLISH,
            WeekdayMode::Last,
            &[
                "zeszly",
                "zeszla",
                "zeszle",
                "zeszlego",
                "zeszlej",
                "ubiegly",
                "ubiegla",
                "ubiegle",
                "ubieglego",
                "ubieglej",
                "poprzedni",
                "poprzednia",
                "poprzednie",
                "poprzedniego",
                "poprzedniej",
            ],
        );
        v.add(LANG_ENGLISH, WeekdayMode::NextWeek, &["next"]);
        v.add(
            LANG_ENGLISH,
            WeekdayMode::This,
            &["this", "coming", "this coming"],
        );
        v.add(
            LANG_ENGLISH,
            WeekdayMode::Last,
            &["last", "previous", "past"],
        );
        v.add(
            LANG_GERMAN,
            WeekdayMode::NextWeek,
            &[
                "nachste",
                "nachsten",
                "nachster",
                "nachstes",
                "naechste",
                "naechsten",
                "naechster",
                "naechstes",
            ],
        );
        v.add(
            LANG_GERMAN,
            WeekdayMode::This,
            &[
                "kommende",
                "kommenden",
                "kommender",
                "diese",
                "diesen",
                "dieser",
            ],
        );
        v.add(
            LANG_GERMAN,
            WeekdayMode::Last,
            &[
                "letzte",
                "letzten",
                "letzter",
                "vergangene",
                "vergangenen",
                "vorige",
                "vorigen",
            ],
        );
        v
    })
}

fn units() -> &'static Vocab<Unit> {
    static UNITS: OnceLock<Vocab<Unit>> = OnceLock::new();
    UNITS.get_or_init(|| {
        let mut v = Vocab::new();
        v.add(LANG_POLISH, Unit::Day, &["dzien", "dni", "dnia"]);
        v.add(
            LANG_POLISH,
            Unit::Week,
            &["tydzien", "tygodnie", "tygodni", "tygodnia", "tyg"],
        );
        v.add(
            LANG_POLISH,
            Unit::Month,
            &["miesiac", "miesiace", "miesiecy", "miesiaca", "mies"],
        );
        v.add(LANG_POLISH, Unit::Year, &["rok", "lata", "lat", "roku"]);
        v.add(
            LANG_POLISH,
            Unit::Hour,
            &["godzina", "godzine", "godziny", "godzin", "godz"],
        );
        v.add(
            LANG_POLISH,
            Unit::Minute,
            &["minuta", "minute", "minuty", "minut"],
        );
        v.add(
            LANG_POLISH,
            Unit::Quarter,
            &["kwadrans", "kwadranse", "kwadransow", "kwadransa"],
        );
        v.add(LANG_ENGLISH, Unit::Day, &["day", "days", "d"]);
        v.add(LANG_ENGLISH, Unit::Week, &["week", "weeks", "wk", "wks"]);
        v.add(LANG_ENGLISH, Unit::Month, &["month", "months"]);
        v.add(LANG_ENGLISH, Unit::Year, &["year", "years", "yr", "yrs"]);
        v.add(
            LANG_ENGLISH,
            Unit::Hour,
            &["h", "hour", "hours", "hr", "hrs"],
        );
        v.add(
            LANG_ENGLISH,
            Unit::Minute,
            &["min", "minute", "minutes", "mins"],
        );
        v.add(LANG_GERMAN, Unit::Day, &["tag", "tage", "tagen"]);
        v.add(LANG_GERMAN, Unit::Week, &["woche", "wochen"]);
        v.add(LANG_GERMAN, Unit::Month, &["monat", "monate", "monaten"]);
        v.add(LANG_GERMAN, Unit::Year, &["jahr", "jahre", "jahren"]);
        v.add(LANG_GERMAN, Unit::Hour, &["stunde", "stunden", "std"]);
        v.add(LANG_GERMAN, Unit::Minute, &["minute", "minuten", "min"]);
        v.add(
            LANG_GERMAN,
            Unit::Quarter,
            &["viertelstunde", "viertelstunden"],
        );
        v
    })
}

/// Unit words that may stand without a number, in the case the governing word requires:
/// accusative after "za" and before "temu", genitive after "w ciągu". So the idiom "za dnia"
/// (= in daylight) is no offset.
#[derive(Clone, Copy)]
enum BareUnits {
    Accusative,
    Genitive,
    None,
}

impl BareUnits {
    fn contains(self, word: &str) -> bool {
        match self {
            BareUnits::Accusative => {
                matches!(
                    word,
                    "dzien" | "tydzien" | "miesiac" | "rok" | "godzine" | "minute" | "kwadrans"
                )
            }
            BareUnits::Genitive => {
                matches!(
                    word,
                    "dnia" | "tygodnia" | "miesiaca" | "roku" | "godziny" | "minuty" | "kwadransa"
                )
            }
            BareUnits::None => false,
        }
    }

    /// Which bare unit words a relative-offset preposition accepts (English and German need a
    /// number or an article).
    fn after(preposition: &str) -> Self {
        match preposition {
            "za" => BareUnits::Accusative,
            "w ciagu" => BareUnits::Genitive,
            _ => BareUnits::None,
        }
    }
}

/// Halves and one and a halves of a unit, by language (1 = a half, 3 = one and a half).
fn fraction_words() -> &'static Vocab<i64> {
    static WORDS: OnceLock<Vocab<i64>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut v = Vocab::new();
        v.add(LANG_POLISH, 1, &["pol"]);
        v.add(LANG_POLISH, 3, &["poltorej", "poltora"]);
        v.add(LANG_ENGLISH, 1, &["half an", "half a"]);
        v.add(
            LANG_GERMAN,
            1,
            &["einer halben", "einem halben", "einen halben"],
        );
        v.add(LANG_GERMAN, 3, &["anderthalb", "eineinhalb"]);
        v
    })
}

/// A fraction of a unit: an exact offset in minutes, or a calendar offset in months.
struct Fraction {
    minutes: i64,
    months: i64,
}

/// A fraction of an hour, a day or a year (the units of the fractions' pattern; any other: none).
fn fraction_value(word: &str, unit: Unit) -> Option<Fraction> {
    let halves = fraction_words().get(word).unwrap_or(0);
    if halves == 0 {
        return None;
    }
    match unit {
        Unit::Hour => Some(Fraction {
            minutes: 30 * halves,
            months: 0,
        }),
        Unit::Year => Some(Fraction {
            minutes: 0,
            months: 6 * halves,
        }),
        // ("półtora" of a day is no phrase anyone writes: halves of a day only.)
        Unit::Day if halves == 1 => Some(Fraction {
            minutes: 720,
            months: 0,
        }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
struct DaypartEntry {
    spec: TimeSpec,
    weak: Weakness,
    /// "tonight", "this morning" also fix the date to today.
    today: bool,
}

fn daypart_entry(part: Daypart, weak: Weakness, today: bool) -> DaypartEntry {
    DaypartEntry {
        spec: TimeSpec {
            daypart: Some(part),
            ..TimeSpec::default()
        },
        weak,
        today,
    }
}

fn clock_entry(hour: i64, midnight: bool) -> DaypartEntry {
    DaypartEntry {
        spec: TimeSpec {
            hour: Some(hour),
            minute: Some(0),
            midnight,
            ..TimeSpec::default()
        },
        weak: Weakness::None,
        today: false,
    }
}

fn dayparts() -> &'static Vocab<DaypartEntry> {
    static MAP: OnceLock<Vocab<DaypartEntry>> = OnceLock::new();
    MAP.get_or_init(|| {
        use Daypart::*;
        use Weakness::{Alone, None as Strong};
        let mut v = Vocab::new();
        v.add(
            LANG_POLISH,
            daypart_entry(Morning, Strong, false),
            &["rano", "rankiem", "z rana"],
        );
        v.add(
            LANG_POLISH,
            daypart_entry(Forenoon, Strong, false),
            &["przed poludniem"],
        );
        v.add(
            LANG_POLISH,
            daypart_entry(Afternoon, Strong, false),
            &["po poludniu", "popoludniu"],
        );
        v.add(
            LANG_POLISH,
            daypart_entry(Evening, Strong, false),
            &["wieczorem"],
        );
        v.add(
            LANG_POLISH,
            daypart_entry(Evening, Alone, false),
            &["wieczor"],
        );
        v.add(
            LANG_POLISH,
            daypart_entry(Night, Strong, false),
            &["w nocy", "noca"],
        );
        v.add(
            LANG_POLISH,
            clock_entry(12, false),
            &["w poludnie", "w samo poludnie"],
        );
        v.add(LANG_POLISH, clock_entry(0, true), &["o polnocy"]);
        v.add(
            LANG_ENGLISH,
            daypart_entry(Morning, Strong, false),
            &["in the morning"],
        );
        v.add(
            LANG_ENGLISH,
            daypart_entry(Afternoon, Strong, false),
            &["in the afternoon"],
        );
        v.add(
            LANG_ENGLISH,
            daypart_entry(Evening, Strong, false),
            &["in the evening"],
        );
        v.add(
            LANG_ENGLISH,
            daypart_entry(Night, Strong, false),
            &["at night"],
        );
        v.add(
            LANG_ENGLISH,
            daypart_entry(Morning, Alone, false),
            &["morning"],
        );
        v.add(
            LANG_ENGLISH,
            daypart_entry(Afternoon, Alone, false),
            &["afternoon"],
        );
        v.add(
            LANG_ENGLISH,
            daypart_entry(Evening, Alone, false),
            &["evening"],
        );
        v.add(LANG_ENGLISH, daypart_entry(Night, Alone, false), &["night"]);
        v.add(
            LANG_ENGLISH,
            clock_entry(12, false),
            &["noon", "at noon", "midday"],
        );
        v.add(
            LANG_ENGLISH,
            clock_entry(0, true),
            &["midnight", "at midnight"],
        );
        v.add(
            LANG_ENGLISH,
            daypart_entry(Evening, Strong, true),
            &["tonight", "this evening"],
        );
        v.add(
            LANG_ENGLISH,
            daypart_entry(Morning, Strong, true),
            &["this morning"],
        );
        v.add(
            LANG_ENGLISH,
            daypart_entry(Afternoon, Strong, true),
            &["this afternoon"],
        );
        v.add(
            LANG_GERMAN,
            daypart_entry(Morning, Strong, false),
            &["morgens", "am morgen"],
        );
        v.add(
            LANG_GERMAN,
            daypart_entry(Morning, Alone, false),
            &["fruh", "frueh"],
        );
        v.add(
            LANG_GERMAN,
            daypart_entry(Forenoon, Strong, false),
            &["vormittags", "am vormittag"],
        );
        v.add(
            LANG_GERMAN,
            daypart_entry(Forenoon, Alone, false),
            &["vormittag"],
        );
        v.add(
            LANG_GERMAN,
            daypart_entry(Afternoon, Strong, false),
            &["nachmittags", "am nachmittag"],
        );
        v.add(
            LANG_GERMAN,
            daypart_entry(Afternoon, Alone, false),
            &["nachmittag"],
        );
        v.add(
            LANG_GERMAN,
            daypart_entry(Evening, Strong, false),
            &["abends", "am abend"],
        );
        v.add(
            LANG_GERMAN,
            daypart_entry(Evening, Alone, false),
            &["abend"],
        );
        v.add(
            LANG_GERMAN,
            daypart_entry(Night, Strong, false),
            &["nachts", "in der nacht"],
        );
        v.add(LANG_GERMAN, daypart_entry(Night, Alone, false), &["nacht"]);
        v.add(
            LANG_GERMAN,
            clock_entry(12, false),
            &["mittags", "am mittag", "zu mittag"],
        );
        v.add(
            LANG_GERMAN,
            clock_entry(0, true),
            &["um mitternacht", "mitternacht"],
        );
        // "heute Morgen": "morgen" is the morning there, not tomorrow.
        v.add(
            LANG_GERMAN,
            daypart_entry(Morning, Strong, true),
            &["heute morgen", "heute fruh", "heute frueh"],
        );
        v
    })
}

/// Time-of-day phrases that may follow a bare hour: "7 rano", "8 wieczorem", "8 Uhr abends".
fn hour_dayparts() -> &'static Vocab<bool> {
    static LIST: OnceLock<Vocab<bool>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut v = Vocab::new();
        v.add(
            LANG_POLISH,
            true,
            &[
                "rano",
                "rankiem",
                "z rana",
                "przed poludniem",
                "po poludniu",
                "popoludniu",
                "wieczorem",
                "w nocy",
                "noca",
            ],
        );
        v.add(
            LANG_ENGLISH,
            true,
            &[
                "in the morning",
                "in the afternoon",
                "in the evening",
                "at night",
            ],
        );
        v.add(
            LANG_GERMAN,
            true,
            &[
                "morgens",
                "fruh",
                "frueh",
                "vormittags",
                "nachmittags",
                "abends",
                "nachts",
                "am morgen",
                "am vormittag",
                "am nachmittag",
                "am abend",
                "in der nacht",
            ],
        );
        v
    })
}

// =============================================================================================
// Small helpers
// =============================================================================================

fn has(m: &Caps<'_>, n: usize) -> bool {
    m.get(n).is_some()
}

/// The text of group `n` ("" when it did not take part: `QRegularExpressionMatch::capturedView`).
fn cap<'t>(m: &Caps<'t>, n: usize) -> &'t str {
    m.get(n).map_or("", |g| g.as_str())
}

fn cap_key(m: &Caps<'_>, n: usize) -> String {
    collapse_spaces(cap(m, n))
}

fn start(m: &Caps<'_>) -> usize {
    m.get(0).map_or(0, |g| g.start())
}

fn end(m: &Caps<'_>) -> usize {
    m.get(0).map_or(0, |g| g.end())
}

/// `QStringView::toInt` of ASCII digits: 0 when it is not a number.
fn int(s: &str) -> i64 {
    s.parse().unwrap_or(0)
}

fn date_token(date: Option<Date>, weak: Weakness) -> TokenValue {
    TokenValue {
        date,
        weak,
        ..TokenValue::default()
    }
}

fn time_token(spec: TimeSpec, weak: Weakness) -> TokenValue {
    TokenValue {
        time: Some(spec),
        weak,
        ..TokenValue::default()
    }
}

fn optional_date_token(date: Option<Date>, weak: Weakness) -> Option<TokenValue> {
    date.map(|d| date_token(Some(d), weak))
}

// =============================================================================================
// Resolution
// =============================================================================================

fn weekday_date(day: i32, mode: WeekdayMode, ctx: &Ctx<'_>) -> Option<Date> {
    let dow = day_of_week(ctx.today);
    match mode {
        WeekdayMode::Next => {
            let ahead = (day - dow + 7) % 7;
            add_days(ctx.today, i64::from(if ahead == 0 { 7 } else { ahead }))
        }
        WeekdayMode::This => add_days(ctx.today, i64::from((day - dow + 7) % 7)),
        WeekdayMode::Last => {
            let back = (dow - day + 7) % 7;
            add_days(ctx.today, -i64::from(if back == 0 { 7 } else { back }))
        }
        WeekdayMode::NextWeek => {
            let start = i32::from(ctx.week_start.to_monday_one_offset());
            add_days(
                start_of_week(ctx.today, ctx.week_start)?,
                i64::from(7 + (day - start + 7) % 7),
            )
        }
    }
}

/// A day/month without a year: this year, or the next year (with that day) when already past.
fn yearless(month: i64, day: i64, ctx: &Ctx<'_>) -> Option<Date> {
    if !(1..=12).contains(&month)
        || day < 1
        || day > i64::from(make_date(2000, month, 1)?.days_in_month())
    {
        return None;
    }
    let first = i64::from(ctx.today.year());
    (first..first + 9)
        .filter_map(|year| make_date(year, month, day))
        .find(|d| *d >= ctx.today)
}

/// A two-digit year is in the 2000s.
fn full_year(digits: &str) -> i64 {
    if digits.len() == 2 {
        2000 + int(digits)
    } else {
        int(digits)
    }
}

/// A day and month in the year of group `year_group` when that matched, else the next such day.
fn day_month_token(
    m: &Caps<'_>,
    year_group: usize,
    month: i64,
    day: i64,
    ctx: &Ctx<'_>,
) -> Option<TokenValue> {
    let date = if has(m, year_group) {
        make_date(full_year(cap(m, year_group)), month, day)
    } else {
        yearless(month, day, ctx)
    };
    optional_date_token(date, Weakness::None)
}

/// The next date (today or later) with the given day of month.
fn next_month_day(day: i64, ctx: &Ctx<'_>) -> Option<Date> {
    if !(1..=31).contains(&day) {
        return None;
    }
    let mut month = start_of_month(ctx.today);
    for _ in 0..13 {
        if day <= i64::from(month.days_in_month()) {
            let d = make_date(i64::from(month.year()), i64::from(month.month()), day)?;
            if d >= ctx.today {
                return Some(d);
            }
        }
        month = add_months(month, 1)?;
    }
    None
}

fn parse_count(word: Option<&str>) -> Option<i64> {
    let word = word?;
    if let Ok(n) = word.parse::<i64>() {
        return Some(n);
    }
    if word == "a" || word == "an" {
        return Some(1);
    }
    number_words(crate::vocabulary::ALL_LANGS)
        .get(word)
        .map(|&n| i64::from(n))
}

fn exact_after_minutes(minutes: i64, ctx: &Ctx<'_>) -> TokenValue {
    let mut v = TokenValue::default();
    // Elapsed time (QDateTime::addSecs): across a change of the clocks the wall-clock time moves
    // by more or less than the minutes.
    if let Some(dt) = minutes
        .checked_mul(60)
        .and_then(|secs| ctx.now.add_seconds(secs))
    {
        v.exact = make_time(i64::from(dt.hour()), i64::from(dt.minute()))
            .map(|t| DateSpec::new(dt.date(), Some(t)));
    }
    v
}

/// A shift by a count of units: day-level units give a date, hours and minutes an exact
/// date-time.
fn offset_value(unit: Unit, n: i64, ctx: &Ctx<'_>) -> TokenValue {
    let date = |d: Option<Date>| TokenValue {
        date: d,
        ..TokenValue::default()
    };
    match unit {
        Unit::Day => date(add_days(ctx.today, n)),
        Unit::Week => date(n.checked_mul(7).and_then(|days| add_days(ctx.today, days))),
        Unit::Month => date(add_months(ctx.today, n)),
        Unit::Year => date(add_years(ctx.today, n)),
        Unit::Hour => exact_after_minutes(60 * n, ctx),
        Unit::Minute => exact_after_minutes(n, ctx),
        Unit::Quarter => exact_after_minutes(15 * n, ctx),
    }
}

/// The value of "za N <unit>" / "N <unit> temu". `count` may be missing only for the bare unit
/// words in `bare` ("za tydzień").
fn relative_value(
    count: Option<&str>,
    unit_word: &str,
    sign: i64,
    bare: BareUnits,
    ctx: &Ctx<'_>,
) -> Option<TokenValue> {
    let unit = units().get(unit_word)?;
    let n = match parse_count(count) {
        Some(n) => n,
        None if count.is_none() && bare.contains(unit_word) => 1,
        None => return None,
    };
    Some(offset_value(unit, sign * n, ctx))
}

/// The unit of a period's word: week, month, else year.
fn period_unit(word: &str) -> Unit {
    match word {
        "tydzien" | "tygodnia" | "tygodniu" | "week" | "woche" => Unit::Week,
        "miesiac" | "miesiaca" | "miesiacu" | "month" | "monat" | "monats" => Unit::Month,
        _ => Unit::Year,
    }
}

fn period_start(word: &str, ctx: &Ctx<'_>) -> Option<Date> {
    match period_unit(word) {
        Unit::Week => add_days(start_of_week(ctx.today, ctx.week_start)?, 7),
        Unit::Month => add_months(start_of_month(ctx.today), 1),
        _ => make_date(i64::from(ctx.today.year()) + 1, 1, 1),
    }
}

fn period_end(word: &str, next: bool, ctx: &Ctx<'_>) -> Option<Date> {
    match period_unit(word) {
        Unit::Week => add_days(
            end_of_week(ctx.today, ctx.week_start)?,
            if next { 7 } else { 0 },
        ),
        Unit::Month => Some(end_of_month(if next {
            add_months(start_of_month(ctx.today), 1)?
        } else {
            ctx.today
        })),
        _ => make_date(i64::from(ctx.today.year()) + i64::from(next), 12, 31),
    }
}

/// Hour + optional minutes + optional am/pm (empty = absent). None when out of range; "24" and
/// "24:00" are the midnight that ends the day.
fn time_spec(hour: &str, minute: &str, meridiem: &str) -> Option<TimeSpec> {
    let h: i64 = hour.parse().ok()?;
    let min = if minute.is_empty() { 0 } else { int(minute) };
    if min > 59 {
        return None;
    }
    let mut spec = TimeSpec {
        hour: Some(h),
        minute: Some(min),
        ..TimeSpec::default()
    };
    if !meridiem.is_empty() {
        if !(1..=12).contains(&h) {
            return None;
        }
        spec.meridiem = Some(if meridiem.starts_with('a') {
            Meridiem::Am
        } else {
            Meridiem::Pm
        });
    } else if h == 24 && min == 0 {
        // "o 24:00", "jutro 24:00", "24 Uhr": the midnight that ends the day, as "o północy"
        // (with a named day `night_after` moves it to the day after).
        spec.hour = Some(0);
        spec.midnight = true;
    } else if h > 23 {
        return None;
    }
    Some(spec)
}

/// How weak an hour is that stands without minutes or a unit: "o 9" needs a time-ish context;
/// "o 24" — more often an amount ("wzrosło o 24") — is midnight only as the whole phrase or next
/// to a day ("jutro o 24").
fn hour_weakness(bare: bool, spec: &TimeSpec) -> Weakness {
    match (bare, spec.midnight) {
        (false, _) => Weakness::None,
        (true, true) => Weakness::Alone,
        (true, false) => Weakness::Hour,
    }
}

// =============================================================================================
// Context checks against false positives
// =============================================================================================

/// "12.05 zł", "15 kg": units and currencies after a number make it a quantity, not a date. (The
/// C++'s anchored `\s*(?:zl|pln|…|[%$€£°])(?![\p{L}])`, by hand: any alternative after the
/// whitespace, not followed by a letter.)
fn followed_by_quantity(ctx: &Ctx<'_>, end: usize) -> bool {
    const WORDS: [&str; 24] = [
        "zl", "pln", "gr", "eur", "euro", "usd", "chf", "gbp", "kg", "dag", "g", "km", "m", "cm",
        "mm", "l", "ml", "szt", "sztuk", "osob", "osoby", "razy", "procent", "x",
    ];
    let rest = ctx.text()[end..].trim_start_matches(char::is_whitespace);
    let not_letter_after = |len: usize| !rest[len..].chars().next().is_some_and(is_letter);
    WORDS
        .iter()
        .any(|w| rest.starts_with(w) && not_letter_after(w.len()))
        || rest.chars().next().is_some_and(|c| {
            matches!(c, '%' | '$' | '€' | '£' | '°') && not_letter_after(c.len_utf8())
        })
}

/// "$ 15.10": a currency sign (then optional whitespace) right before `start`.
fn preceded_by_currency(ctx: &Ctx<'_>, start: usize) -> bool {
    ctx.text()[..start]
        .trim_end_matches(char::is_whitespace)
        .chars()
        .next_back()
        .is_some_and(|c| matches!(c, '$' | '€' | '£'))
}

/// Numeric dates must not be amounts ("12.05 zł", "$15.10").
fn numeric_date_ok(m: &Caps<'_>, ctx: &Ctx<'_>) -> bool {
    !followed_by_quantity(ctx, end(m)) && !preceded_by_currency(ctx, start(m))
}

/// "o 15 sie …": the folded text before `start` ends with the hour preposition "o"/"at" + space.
fn preceded_by_hour_preposition(ctx: &Ctx<'_>, start: usize) -> bool {
    let head = ctx.text()[..start].trim_end_matches(char::is_whitespace);
    if head.len() == start {
        return false;
    }
    let ends_with_word = |word: &str| {
        head.strip_suffix(word)
            .is_some_and(|before| !before.chars().next_back().is_some_and(is_letter_or_number))
    };
    ends_with_word("o") || ends_with_word("at")
}

/// Whitespace followed by a letter at `pos` ("o 15 sie spotkamy").
fn followed_by_word(ctx: &Ctx<'_>, pos: usize) -> bool {
    let rest = &ctx.text()[pos..];
    let trimmed = rest.trim_start_matches(char::is_whitespace);
    trimmed.len() < rest.len() && trimmed.chars().next().is_some_and(is_letter)
}

/// Whether the month word (group 2) of a "day + month" match is really another Polish word that
/// only looks like a month after folding: "się", "mają", or "sie" typed without diacritics after
/// an hour and before another word.
fn month_word_collides(m: &Caps<'_>, ctx: &Ctx<'_>) -> bool {
    let Some(g) = m.get(2) else { return false };
    let original = nfc(&to_lower(ctx.original_slice(g.start(), g.end()))).into_owned();
    if original == "się" || original == "mają" {
        return true;
    }
    if g.as_str() != "sie" || has(m, 3) {
        return false;
    }
    preceded_by_hour_preposition(ctx, start(m)) && followed_by_word(ctx, end(m))
}

/// The word before `pos` on its line of the folded text, where it starts, and whether a "."
/// closes it ("ul. 3 Maja": "ul", dotted).
fn word_before_dotted(text: &str, pos: usize) -> (&str, usize, bool) {
    let head = text[..pos].trim_end_matches([' ', '\t', '\u{a0}']);
    let (head, dotted) = match head.strip_suffix('.') {
        Some(word) => (word, true),
        None => (head, false),
    };
    let from = head
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_letter(c))
        .last()
        .map_or(head.len(), |(i, _)| i);
    (&head[from..], from, dotted)
}

/// A day and a month right after a word for a street or a square are its name, not a date (taken
/// out, the address would lose it): "ul. 3 Maja 12", "na placu 1 Maja", "rondo 11 Listopada";
/// in German the name's article stands between ("Straße des 17. Juni"). The short abbreviations
/// count only with their dot ("al.", "pl.", "os.": "Al", "PL" and "OS" are words too), a whole
/// word only without one (there the sentence ends: "Zamknięta ulica. 3 maja otwarcie").
fn after_street_word(ctx: &Ctx<'_>, start: usize) -> bool {
    let (word, at, dotted) = word_before_dotted(ctx.text(), start);
    match word {
        "ul" => true,
        "al" | "pl" | "os" => dotted,
        "ulica" | "ulicy" | "ulice" | "aleja" | "alei" | "aleje" | "plac" | "placu" | "placem"
        | "osiedle" | "osiedlu" | "osiedla" | "rondo" | "rondzie" | "ronda" | "rondem" => !dotted,
        "des" if !dotted => {
            let (street, _, abbreviated) = word_before_dotted(ctx.text(), at);
            match street {
                "str" => true,
                "straße" | "strasse" | "platz" | "allee" => !abbreviated,
                _ => false,
            }
        }
        _ => false,
    }
}

/// "12 May Street", "3 March Road": a house number and a street named after a month. The
/// street's word follows the month and is written with a capital (the "road" of "5 May road
/// trip" is not).
fn before_street_word(ctx: &Ctx<'_>, end: usize) -> bool {
    let rest = &ctx.text()[end..];
    let word = rest.trim_start_matches([' ', '\t', '\u{a0}']);
    if word.len() == rest.len() {
        return false;
    }
    let from = end + (rest.len() - word.len());
    let len: usize = word
        .chars()
        .take_while(|&c| is_letter(c))
        .map(char::len_utf8)
        .sum();
    matches!(
        &word[..len],
        "street" | "road" | "avenue" | "lane" | "boulevard" | "rd" | "ave" | "blvd"
    ) && ctx
        .original_slice(from, from + len)
        .starts_with(char::is_uppercase)
}

/// Whether a "day + month name" match is the name of a street: a day and a month with nothing
/// before the day in the phrase (a date's preposition — "plac od 1 maja zamknięty" — makes it a
/// date) and no year after the month.
fn names_a_street(m: &Caps<'_>, ctx: &Ctx<'_>) -> bool {
    if has(m, 3) || m.get(1).is_none_or(|day| day.start() != start(m)) {
        return false;
    }
    after_street_word(ctx, start(m)) || before_street_word(ctx, end(m))
}

/// The word right after `pos` on its line of the folded text ("" when none follows the blanks
/// there).
fn word_after(text: &str, pos: usize) -> &str {
    let word = text[pos..].trim_start_matches([' ', '\t', '\u{a0}']);
    let len: usize = word
        .chars()
        .take_while(|&c| is_letter(c))
        .map(char::len_utf8)
        .sum();
    &word[..len]
}

/// "koniec roku szkolnego", "do końca roku podatkowego", "koniec tygodnia roboczego": the period
/// is another one than the calendar's — a school, a tax or a working one —, so it does not end on
/// the day the phrase would give. ("Kalendarzowego" and any other word leave it a date.)
fn other_period_follows(ctx: &Ctx<'_>, end: usize) -> bool {
    matches!(
        word_after(ctx.text(), end),
        "szkolnego"
            | "akademickiego"
            | "podatkowego"
            | "obrotowego"
            | "budzetowego"
            | "rozliczeniowego"
            | "sprawozdawczego"
            | "finansowego"
            | "fiskalnego"
            | "liturgicznego"
            | "roboczego"
    )
}

/// "wersja 2.11", "rozdział 3.10", "chapter 3.10", "Kapitel 3.10", "pkt. 3.10": the number of a
/// version, a chapter or a point right after its word, not a day and a month.
fn after_numbering_word(ctx: &Ctx<'_>, start: usize) -> bool {
    matches!(
        word_before_dotted(ctx.text(), start).0,
        "wersja"
            | "wersji"
            | "wersje"
            | "version"
            | "ver"
            | "v"
            | "rozdzial"
            | "rozdzialu"
            | "rozdziale"
            | "rozdz"
            | "chapter"
            | "kapitel"
            | "punkt"
            | "punktu"
            | "punkcie"
            | "pkt"
            | "sekcja"
            | "sekcji"
            | "sekcje"
            | "section"
            | "abschnitt"
    )
}

/// Whether a "day.month" match numbers a version, a chapter or a point: the two numbers alone
/// (a date's preposition — "wersję do 15.11" — or a year makes it a date) after such a word.
fn numbers_a_thing(m: &Caps<'_>, ctx: &Ctx<'_>) -> bool {
    !has(m, 4)
        && m.get(1).is_some_and(|day| day.start() == start(m))
        && after_numbering_word(ctx, start(m))
}

// =============================================================================================
// Token builders (group numbers refer to the matchers' patterns)
// =============================================================================================

/// The word before `start` in the folded text ("" at its start).
fn word_before<'a>(ctx: &'a Ctx<'_>, start: usize) -> &'a str {
    let head = ctx.text()[..start].trim_end_matches(char::is_whitespace);
    let word_start = head
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_letter(c))
        .last()
        .map_or(head.len(), |(i, _)| i);
    &head[word_start..]
}

fn build_day_word(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    let word = cap_key(m, 2);
    let days = day_words().get(&word)?;
    if needs_preposition(&word) && !has(m, 1) {
        return None;
    }
    // German "Morgen" is the morning after an article or an adjective ("Guten Morgen").
    if word == "morgen" && !has(m, 1) && morning_noun_before(word_before(ctx, start(m))) {
        return None;
    }
    Some(date_token(add_days(ctx.today, days), Weakness::None))
}

fn build_weekday(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    let word = lookup_weekday(cap(m, 3), crate::vocabulary::ALL_LANGS)?;
    let mode = weekday_modes()
        .get(&cap_key(m, 2))
        .unwrap_or(WeekdayMode::Next);
    let weak = word.abbr && !has(m, 1) && !has(m, 2);
    let mut token = date_token(
        weekday_date(word.day, mode, ctx),
        if weak {
            Weakness::Alone
        } else {
            Weakness::None
        },
    );
    token.abbr = word.abbr;
    Some(token)
}

fn build_period_start_in(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    Some(date_token(
        period_start(&cap_key(m, 2), ctx),
        Weakness::None,
    ))
}

fn build_period_start_next(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    Some(date_token(
        period_start(&cap_key(m, 1), ctx),
        Weakness::None,
    ))
}

/// German "nächste(n/r/s)" (also typed "naechste…").
fn german_next(word: &str) -> bool {
    word.starts_with("nachst") || word.starts_with("naechst")
}

fn build_period_end(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    if other_period_follows(ctx, end(m)) {
        return None;
    }
    let which = cap(m, 1);
    let next = matches!(which, "przyszlego" | "nastepnego" | "next") || german_next(which);
    Some(date_token(
        period_end(&cap_key(m, 2), next, ctx),
        Weakness::None,
    ))
}

fn build_weekend(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    let which = cap(m, 2);
    let next = matches!(which, "przyszly" | "nastepny" | "next") || german_next(which);
    let dow = day_of_week(ctx.today);
    let date = if next {
        weekday_date(6, WeekdayMode::NextWeek, ctx)
    } else if dow == 6 || dow == 7 {
        Some(ctx.today)
    } else {
        weekday_date(6, WeekdayMode::Next, ctx)
    };
    let weak = !has(m, 1) && !has(m, 2);
    Some(date_token(
        date,
        if weak {
            Weakness::Alone
        } else {
            Weakness::None
        },
    ))
}

fn build_relative(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    let count = m.get(if has(m, 2) { 2 } else { 3 }).map(|g| g.as_str());
    relative_value(count, cap(m, 4), 1, BareUnits::after(&cap_key(m, 1)), ctx)
}

fn build_fraction(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    let unit = units().get(cap(m, 2))?;
    let frac = fraction_value(&cap_key(m, 1), unit)?;
    if frac.minutes > 0 {
        return Some(exact_after_minutes(frac.minutes, ctx));
    }
    Some(date_token(
        add_months(ctx.today, frac.months),
        Weakness::None,
    ))
}

fn build_ago(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    let count = m.get(if has(m, 1) { 1 } else { 2 }).map(|g| g.as_str());
    relative_value(count, cap(m, 3), -1, BareUnits::Accusative, ctx)
}

fn build_iso_date(m: &Caps<'_>, _: &Ctx<'_>) -> Option<TokenValue> {
    let date = make_date(int(cap(m, 1)), int(cap(m, 3)), int(cap(m, 4)))?;
    let mut v = date_token(Some(date), Weakness::None);
    if has(m, 5) {
        v.time = Some(TimeSpec {
            hour: Some(int(cap(m, 5))),
            minute: Some(int(cap(m, 6))),
            ..TimeSpec::default()
        });
    }
    Some(v)
}

fn build_day_month_numeric(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    if !numeric_date_ok(m, ctx) || numbers_a_thing(m, ctx) {
        return None;
    }
    let (a, b) = (cap(m, 1), cap(m, 3));
    let sep = cap(m, 2).chars().next()?;
    if !has(m, 4) {
        // Without a year require two-digit months ("15.10", not decimals like "12.5"), and for
        // slashes two-digit parts (not fractions like "1/2" or scores like "8/10").
        if sep == '.' && b.len() != 2 {
            return None;
        }
        if sep == '/' && (a.len() != 2 || b.len() != 2) {
            return None;
        }
    }
    let (mut day, mut month) = (int(a), int(b));
    // Slashes: "10/15" can only be month/day; ambiguous ones follow the locale.
    if sep == '/'
        && ((ctx.locale == UiLocale::English && day <= 12 && month <= 12)
            || (month > 12 && day <= 12))
    {
        std::mem::swap(&mut day, &mut month);
    }
    day_month_token(m, 4, month, day, ctx)
}

fn build_dash_date(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    if !numeric_date_ok(m, ctx) {
        return None;
    }
    optional_date_token(
        make_date(int(cap(m, 3)), int(cap(m, 2)), int(cap(m, 1))),
        Weakness::None,
    )
}

fn build_day_month_name(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    let word = lookup_month(cap(m, 2), crate::vocabulary::ALL_LANGS)?;
    if month_word_collides(m, ctx) || names_a_street(m, ctx) {
        return None;
    }
    let mut token = day_month_token(m, 3, i64::from(word.month), int(cap(m, 1)), ctx)?;
    // (With a year the pattern has taken the dot already: "15 paź. 2026".)
    token.abbr = word.abbr && !has(m, 3);
    Some(token)
}

fn build_month_day(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    let word = lookup_month(cap(m, 1), crate::vocabulary::ALL_LANGS)?;
    day_month_token(m, 3, i64::from(word.month), int(cap(m, 2)), ctx)
}

fn build_ordinal_day(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    let day = int(if has(m, 2) { cap(m, 2) } else { cap(m, 3) });
    // "the 2nd bug", "on the 3rd floor", "na 2-go piętrze" are ordinals, not dates.
    optional_date_token(next_month_day(day, ctx), Weakness::Ordinal)
}

fn build_at_hour(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    // "9h30": minutes after the "h" (never together with "9:30h15").
    let suffix = cap(m, 6);
    let h_minutes = if suffix.len() == 3 && suffix.starts_with('h') {
        &suffix[1..]
    } else {
        ""
    };
    if !h_minutes.is_empty() && has(m, 4) {
        return None;
    }
    let spec = time_spec(
        cap(m, 3),
        if has(m, 4) { cap(m, 4) } else { h_minutes },
        cap(m, 5),
    )?;
    // "podwyżka o 24.00 zł": an amount, as it was before 24:00 was read as midnight.
    if spec.midnight && followed_by_quantity(ctx, end(m)) {
        return None;
    }
    let bare = !has(m, 2) && !has(m, 4) && !has(m, 5) && !has(m, 6);
    Some(time_token(spec, hour_weakness(bare, &spec)))
}

fn build_hour_daypart(m: &Caps<'_>, _: &Ctx<'_>) -> Option<TokenValue> {
    // "10.10 rano" without "o" is a date (10 Oct) followed by "rano", not 10:10.
    if cap(m, 3) == "." && !has(m, 1) {
        return None;
    }
    let mut spec = time_spec(cap(m, 2), cap(m, 4), "")?;
    let part = dayparts().get(&cap_key(m, 5))?.spec.daypart?;
    // "13 rano" and "24 rano" are no times.
    if matches!(part, Daypart::Morning | Daypart::Forenoon)
        && (spec.midnight || spec.hour.unwrap_or(0) > 12)
    {
        return None;
    }
    spec.daypart = Some(part);
    Some(time_token(spec, Weakness::None))
}

/// Groups: 1 = hour, 2 = minutes, 3 = am/pm (the last two optional, or not in the pattern).
fn build_clock(m: &Caps<'_>, _: &Ctx<'_>) -> Option<TokenValue> {
    time_spec(cap(m, 1), cap(m, 2), cap(m, 3)).map(|spec| time_token(spec, Weakness::None))
}

fn build_daypart(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    let entry = dayparts().get(&cap_key(m, 1))?;
    let mut v = time_token(entry.spec, entry.weak);
    if entry.today {
        v.date = Some(ctx.today);
    }
    Some(v)
}

/// German "um 18", "um 18:30", "gegen 9 Uhr", "ab 8:30 Uhr": 1 = the preposition, 2 = hour, 3 =
/// minutes, 4 = "uhr". "um 9" alone needs a time-ish context, as "o 9".
fn build_german_hour(m: &Caps<'_>, _: &Ctx<'_>) -> Option<TokenValue> {
    let spec = time_spec(cap(m, 2), cap(m, 3), "")?;
    let bare = !has(m, 3) && !has(m, 4);
    Some(time_token(spec, hour_weakness(bare, &spec)))
}

/// German "halb 8" = 7:30 ("um halb 8"): 1 = the preposition, 2 = hour.
fn build_german_half(m: &Caps<'_>, _: &Ctx<'_>) -> Option<TokenValue> {
    let hour = int(cap(m, 2));
    if !(1..=24).contains(&hour) {
        return None;
    }
    let spec = TimeSpec {
        hour: Some(if hour == 1 { 12 } else { hour - 1 }),
        minute: Some(30),
        ..TimeSpec::default()
    };
    Some(time_token(
        spec,
        if has(m, 1) {
            Weakness::None
        } else {
            Weakness::Hour
        },
    ))
}

/// German "am 20.", "bis zum 3.": the next such day of the month (group 2).
fn build_german_day_of_month(m: &Caps<'_>, ctx: &Ctx<'_>) -> Option<TokenValue> {
    optional_date_token(next_month_day(int(cap(m, 2)), ctx), Weakness::None)
}

// =============================================================================================
// Matchers (patterns run on folded, lower-case text; order = priority on equal length)
// =============================================================================================

/// `QString::arg` for patterns: `%1` … `%9` replaced by `args` in one pass.
pub(crate) fn qarg(pattern: &str, args: &[&str]) -> String {
    let mut out =
        String::with_capacity(pattern.len() + args.iter().map(|a| a.len()).sum::<usize>());
    let mut chars = pattern.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if c == '%'
            && let Some(&(_, d)) = chars.peek()
            && let Some(n) = d.to_digit(10)
            && n >= 1
            && (n as usize) <= args.len()
        {
            out.push_str(args[n as usize - 1]);
            chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

/// The regex alternatives of the languages `langs` reads (raw pattern fragments).
fn languages_alt(langs: Langs, pl: &[&str], en: &[&str], de: &[&str]) -> String {
    let mut out: Vec<&str> = Vec::new();
    for (lang, list) in [(LANG_POLISH, pl), (LANG_ENGLISH, en), (LANG_GERMAN, de)] {
        if langs & lang != 0 {
            for w in list {
                if !out.contains(w) {
                    out.push(w);
                }
            }
        }
    }
    out.join("|")
}

/// The weekday names (not plurals) of `langs` as a regex alternation; German "so" only as "So."
/// (with its dot): "so um 18 Uhr" is "around 6 pm".
fn singular_weekday_alt(langs: Langs) -> String {
    let german = langs & LANG_GERMAN != 0;
    let words: Vec<&str> = weekday_words(langs)
        .iter()
        .filter(|(word, info)| !info.plural && !(german && word.as_str() == "so"))
        .map(|(word, _)| word.as_str())
        .collect();
    let alternation = regex_alternation(&words);
    if german {
        alternation + r"|so(?=\.)"
    } else {
        alternation
    }
}

fn build_matchers(langs: Langs) -> Vec<Matcher> {
    let polish = langs & LANG_POLISH != 0;
    let german = langs & LANG_GERMAN != 0;
    let alt = |pl: &[&str], en: &[&str], de: &[&str]| languages_alt(langs, pl, en, de);
    // Word start / end (Unicode-aware).
    let l = r"(?<![\p{L}\p{N}])";
    let r = r"(?![\p{L}\p{N}])";
    // The start of a number that is not part of a longer number like "1.2.3" or "12:15.10".
    let nl = r"(?<![\p{L}\p{N}])(?<![\p{N}][.,/:-])";
    // The end of a number that does not continue ("15.10.5" / "15.104").
    let nr = r"(?![\p{N}])(?![.,/:-]\p{N})";
    let meridiem = r"a\.m\.|p\.m\.|a\.m|p\.m|am|pm";
    // Prepositions that may precede a date and are included in the match.
    let date_prep = alt(
        &["na", "do", "od", "dnia", r"w\s+dniu"],
        &["on", "by", "until", "till"],
        &["am", "bis", r"bis\s+zum", "ab", "vom", "zum", "seit"],
    );
    let weekday_prep = alt(
        &["w", "we", "na", "do", "od"],
        &["on", "by", "until", "till", "for"],
        &["am", "an", "bis", "ab", "fur", "fuer", "zum", "seit"],
    );
    let day_prep = alt(
        &["na", "do", "od"],
        &["on", "by", "for", "until", "till"],
        &["bis", "ab", "fur", "fuer", "von", "seit"],
    );

    let weekday_alt = singular_weekday_alt(langs);
    let english_months: Vec<&str> = month_words(langs)
        .iter()
        .filter(|(_, info)| info.english)
        .map(|(w, _)| w.as_str())
        .collect();
    let mut numbers: Vec<&str> = number_words(langs).keys().map(String::as_str).collect();
    numbers.extend(["an", "a"]);
    let number_alt = regex_alternation(&numbers);
    let unit_alt = regex_alternation(&units().keys(langs));
    let month_alt = regex_alternation(
        &month_words(langs)
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
    let relative_prep = alt(
        &["za", r"w\s+ciagu"],
        &["in", "within"],
        &["in", r"innerhalb\s+von", "innerhalb", "binnen"],
    );
    let fraction_unit = alt(
        &["godziny", "godzine", "roku", "dnia"],
        &["hour", "year", "day"],
        &["stunde", "stunden", "jahr", "jahren", "tag", "tagen"],
    );

    let re = |p: String| unicode_regex(&p);
    let mut list = vec![
        // dziś / jutro / today / tomorrow / heute / morgen (+ "na", "do", "on", "bis", …)
        Matcher {
            re: re(qarg(
                r"%1(?:(%2)\s+)?(%3)%4",
                &[
                    l,
                    &day_prep,
                    &phrase_alternation(&day_words().keys(langs)),
                    r,
                ],
            )),
            build: build_day_word,
        },
        // Weekdays: "w piątek", "w przyszłą środę", "next friday", "pt", "am nächsten Freitag"
        Matcher {
            re: re(qarg(
                r"%1(?:(%2)\s+)?(?:(%3)\s+)?(%4)%5",
                &[
                    l,
                    &weekday_prep,
                    &phrase_alternation(&weekday_modes().keys(langs)),
                    &weekday_alt,
                    r,
                ],
            )),
            build: build_weekday,
        },
    ];
    if polish {
        // "w przyszłym tygodniu", "w następnym miesiącu", "w przyszłym roku"
        list.push(Matcher {
            re: re(qarg(
                r"%1(?:w|we)\s+(przyszlym|nastepnym|kolejnym)\s+(tygodniu|miesiacu|roku)%2",
                &[l, r],
            )),
            build: build_period_start_in,
        });
    }
    list.extend([
        // "przyszły tydzień", "do przyszłego tygodnia", "next week/month/year"
        Matcher {
            re: re(qarg(
                r"%1(?:(?:%2)\s+)?(?:%3)\s+(%4)%5",
                &[
                    l,
                    &alt(&["na", "do", "od"], &["by", "until"], &[]),
                    &alt(&["przyszly", "nastepny", "przyszlego", "nastepnego"], &["next"], &[]),
                    &alt(
                        &["tydzien", "tygodnia", "miesiac", "miesiaca", "rok", "roku"],
                        &["week", "month", "year"],
                        &[],
                    ),
                    r,
                ],
            )),
            build: build_period_start_next,
        },
        // "koniec miesiąca", "do końca tygodnia", "end of the month", "end of next week"
        Matcher {
            re: re(qarg(
                r"%1(?:(?:%2)\s+)?(?:the\s+)?(?:%3)\s+(?:(%4)\s+)?(%5)%6",
                &[
                    l,
                    &alt(&["na", "do", "w", "przed"], &["by", "at", "until", "till", "before"], &[]),
                    &alt(&["koniec", "konca", "koncu", "koncem"], &[r"end\s+of"], &[]),
                    &alt(&["tego", "biezacego", "przyszlego", "nastepnego"], &["the", "this", "next"], &[]),
                    &alt(&["tygodnia", "miesiaca", "roku"], &["week", "month", "year"], &[]),
                    r,
                ],
            )),
            build: build_period_end,
        },
        // Weekend: "w weekend", "na weekend", "this weekend", "w przyszły weekend"
        Matcher {
            re: re(qarg(
                r"%1(?:(%2)\s+)?(?:(%3)\s+)?(%4)%5",
                &[
                    l,
                    &alt(&["w", "we", "na"], &["on", "over", "at"], &[]),
                    &alt(&["ten", "przyszly", "nastepny", "najblizszy"], &["the", "this", "next"], &[]),
                    &alt(&["weekend", "weekendzie", "weekendu"], &["weekend"], &[]),
                    r,
                ],
            )),
            build: build_weekend,
        },
        // Relative: "za 2 dni", "za tydzień", "w ciągu godziny", "in 2 weeks", "in einer Woche"
        Matcher {
            re: re(qarg(
                r"%1(%2)\s+(?:([0-9]{1,4})\s*|(%3)\s+)?(%4)%5",
                &[l, &relative_prep, &number_alt, &unit_alt, r],
            )),
            build: build_relative,
        },
        // Fractions: "za pół godziny", "za półtorej godziny", "in half an hour"
        Matcher {
            re: re(qarg(
                r"%1(?:%2)\s+(%3)\s+(%4)%5",
                &[l, &relative_prep, &phrase_alternation(&fraction_words().keys(langs)), &fraction_unit, r],
            )),
            build: build_fraction,
        },
        // Ago: "2 dni temu", "tydzień temu", "3 weeks ago"
        Matcher {
            re: re(qarg(
                r"%1(?:([0-9]{1,4})\s*|(%2)\s+)?(%3)\s+(?:%4)%5",
                &[l, &number_alt, &unit_alt, &alt(&["temu"], &["ago"], &[]), r],
            )),
            build: build_ago,
        },
        // ISO: "2026-10-15", "2026/10/15", "2026-10-15T18:30"
        Matcher {
            re: re(qarg(
                r"%1(?:(?:%2)\s+)?([0-9]{4})([-/.])([0-9]{1,2})\2([0-9]{1,2})(?:t([0-9]{1,2}):([0-9]{2}))?%3",
                &[nl, &date_prep, nr],
            )),
            build: build_iso_date,
        },
        // Day.month[.year]: "15.10", "15.10.2026", "15/10", "15.10.26r.", "15.10."
        Matcher {
            re: re(qarg(
                r"%1(?:(?:%2)\s+)?([0-9]{1,2})([./])([0-9]{1,2})(?:\2([0-9]{4}|[0-9]{2})(?:\s?r\.?(?![\p{L}]))?)?%3",
                &[nl, &date_prep, nr],
            )),
            build: build_day_month_numeric,
        },
        // Day-month-year with dashes: "15-10-2026"
        Matcher {
            re: re(qarg(r"%1(?:(?:%2)\s+)?([0-9]{1,2})-([0-9]{1,2})-([0-9]{4})%3", &[nl, &date_prep, nr])),
            build: build_dash_date,
        },
        // Day + month name: "15 października", "15 paź 2026", "1st of October", "15. Oktober"
        Matcher {
            re: re(qarg(
                r"%1(?:(?:%2)\s+)?([0-9]{1,2})(?:\.|-go|-ego|-tego|st|nd|rd|th)?(?:\s+of)?\s*(%3)(?![\p{L}])(?:\.?,?\s+([0-9]{4})(?![\p{N}])(?:\s?r\.?(?![\p{L}]))?)?",
                &[l, &date_prep, &month_alt],
            )),
            build: build_day_month_name,
        },
        // English month first: "Oct 15", "October 15th, 2026", "on May 3"
        Matcher {
            re: re(qarg(
                r"%1(?:(?:on|by|until|till)\s+)?(%2)\.?\s+([0-9]{1,2})(?:st|nd|rd|th)?(?![\p{L}\p{N}])(?:,?\s+([0-9]{4})(?![\p{N}]))?",
                &[l, &regex_alternation(&english_months)],
            )),
            build: build_month_day,
        },
        // Day of month only: "the 15th", "on the 3rd", "15-go", "do 20-tego"
        Matcher {
            re: re(qarg(
                r"%1(?:(on|by|until|till|na|do|od|dnia)\s+)?(?:the\s+([0-9]{1,2})(?:st|nd|rd|th)|([0-9]{1,2})-(?:go|ego|tego))%2",
                &[l, r],
            )),
            build: build_ordinal_day,
        },
        // "o 9", "o 9:30", "o 18.30", "o godz. 9", "at 9", "at 6pm", "o 18h", "o 9h30"
        Matcher {
            re: re(qarg(
                r"%1(%2)\s+(?:(godz\.?|godzinie|godzina)\s*)?([0-9]{1,2})(?:[:.]([0-9]{2}))?(?![\p{N}])(?![:.]\p{N})(?:\s*(%3)(?![\p{L}]))?(?:\s*(h(?:[0-9]{2})?|godz\.?)(?![\p{L}\p{N}]))?(?![\p{L}])",
                &[l, &alt(&["o"], &["at"], &[]), meridiem],
            )),
            build: build_at_hour,
        },
        // Hour + time of day: "7 rano", "o 7 rano", "8 wieczorem", "6:30 rano", "7 in the morning"
        Matcher {
            re: re(qarg(
                r"%1(?:(o|at)\s+(?:(?:godz\.?|godzinie|godzina)\s*)?)?([0-9]{1,2})(?:([:.])([0-9]{2}))?(?![\p{N}])\s+(%2)%3",
                &[nl, &phrase_alternation(&hour_dayparts().keys(langs)), r],
            )),
            build: build_hour_daypart,
        },
    ]);
    if polish {
        // "godz. 18", "godzina 9:30"
        list.push(Matcher {
            re: re(qarg(
                r"%1(?:godz\.?|godzina|godzinie)\s*([0-9]{1,2})(?:[:.]([0-9]{2}))?(?![\p{N}])(?![:.]\p{N})",
                &[l],
            )),
            build: build_clock,
        });
    }
    list.extend([
        // "9:30", "18:30", "6:30pm"
        Matcher {
            re: re(qarg(
                r"%1([0-9]{1,2}):([0-9]{2})(?![\p{N}])(?!:\p{N})(?:\s*(%2)(?![\p{L}]))?",
                &[nl, meridiem],
            )),
            build: build_clock,
        },
        // "6pm", "6 pm", "6.30 p.m."
        Matcher {
            re: re(qarg(
                r"%1([0-9]{1,2})(?:[.]([0-9]{2}))?\s*(%2)(?![\p{L}])",
                &[nl, meridiem],
            )),
            build: build_clock,
        },
        // "6 o'clock"
        Matcher {
            re: re(qarg(r"%1([0-9]{1,2})\s*o['’]?clock%2", &[nl, r])),
            build: build_clock,
        },
        // Times of day: "rano", "wieczorem", "w południe", "in the evening", "noon", "tonight"
        Matcher {
            re: re(qarg(
                r"%1(%2)%3",
                &[l, &phrase_alternation(&dayparts().keys(langs)), r],
            )),
            build: build_daypart,
        },
    ]);
    if german {
        list.extend([
            // "nächste Woche", "nächsten Monat", "nächstes Jahr", "bis nächste Woche"
            Matcher {
                re: re(qarg(
                    r"%1(?:(?:bis|ab|in\s+der|im|zum|fur|fuer)\s+)?(?:nachste[nrs]?|naechste[nrs]?|kommende[nrs]?)\s+(woche|monat|jahr)%2",
                    &[l, r],
                )),
                build: build_period_start_next,
            },
            // "Ende des Monats", "Ende der Woche", "Ende nächster Woche", "bis Ende des Jahres"
            Matcher {
                re: re(qarg(
                    r"%1(?:(?:bis|zum|am|vor|gegen)\s+)?ende\s+(?:(?:des|der|dieses|dieser)\s+)?(?:(nachste[nrs]?|naechste[nrs]?)\s+)?(woche|monats|monat|jahres|jahr)%2",
                    &[l, r],
                )),
                build: build_period_end,
            },
            // "am Wochenende", "übers Wochenende", "nächstes Wochenende"
            Matcher {
                re: re(qarg(
                    r"%1(?:(am|an|uber|ubers|uebers|zum|fur|furs|fuer|fuers|dieses|diesem)\s+)?(?:(nachste[nrs]?|naechste[nrs]?|kommende[nrs]?)\s+)?(wochenende)%2",
                    &[l, r],
                )),
                build: build_weekend,
            },
            // "vor 3 Tagen", "vor einer Woche": build_ago's groups, the count never left out
            Matcher {
                re: re(qarg(r"%1vor\s+(?:([0-9]{1,4})\s*|(%2)\s+)(%3)%4", &[l, &number_alt, &unit_alt, r])),
                build: build_ago,
            },
            // "um 18", "um 18:30 Uhr", "gegen 9 Uhr", "ab 8:30"
            Matcher {
                re: re(qarg(
                    r"%1(um|gegen|ab)\s+([0-9]{1,2})(?:[:.]([0-9]{2}))?(?![\p{N}])(?![:.]\p{N})(?:\s*(uhr))?(?![\p{L}])",
                    &[l],
                )),
                build: build_german_hour,
            },
            // "18 Uhr", "18:30 Uhr", "18.30 Uhr"
            Matcher { re: re(qarg(r"%1([0-9]{1,2})(?:[:.]([0-9]{2}))?\s*uhr(?![\p{L}])", &[nl])), build: build_clock },
            // "um halb 8"
            Matcher {
                re: re(qarg(
                    r"%1(?:(um|gegen|ab)\s+)?halb\s+([0-9]{1,2})(?![\p{N}])(?:\s*uhr)?(?![\p{L}])",
                    &[l],
                )),
                build: build_german_half,
            },
            // "8 Uhr abends", "um 7 Uhr morgens", "7 morgens"
            Matcher {
                re: re(qarg(
                    r"%1(?:(um|gegen)\s+)?([0-9]{1,2})(?:([:.])([0-9]{2}))?(?![\p{N}])(?:\s*uhr)?\s+(%2)%3",
                    &[nl, &phrase_alternation(&hour_dayparts().keys(LANG_GERMAN)), r],
                )),
                build: build_hour_daypart,
            },
            // "15.10." with its closing dot (German), so a time after it joins: "15.10. um 9"
            Matcher {
                re: re(qarg(r"%1(?:(?:%2)\s+)?([0-9]{1,2})(\.)([0-9]{1,2})\.(?![\p{N}])", &[nl, &date_prep])),
                build: build_day_month_numeric,
            },
            // "am 20.", "bis zum 3."
            Matcher {
                re: re(qarg(r"%1(am|bis|ab|vom|zum|bis\s+zum)\s+([0-9]{1,2})\.(?![\p{N}])(?!\s*[0-9])", &[l])),
                build: build_german_day_of_month,
            },
        ]);
    }
    list
}

/// The matchers of the languages read for `locale` ([`parser_langs`]), in priority order (a
/// lower index wins between equally long candidates).
pub(crate) fn natural_matchers(locale: UiLocale) -> &'static [Matcher] {
    static GERMAN: OnceLock<Vec<Matcher>> = OnceLock::new();
    static OTHERS: OnceLock<Vec<Matcher>> = OnceLock::new();
    if parser_langs(locale) & LANG_GERMAN != 0 {
        GERMAN.get_or_init(|| build_matchers(parser_langs(UiLocale::German)))
    } else {
        OTHERS.get_or_init(|| build_matchers(parser_langs(UiLocale::Polish)))
    }
}
