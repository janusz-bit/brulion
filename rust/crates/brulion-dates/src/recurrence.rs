//! Recurrence rules (`dates/recurrence.h`, docs/SYNTAX.md §7): parsing (canonical English /
//! Obsidian Tasks, Polish and German), formatting, Logseq repeaters and occurrences.

use std::sync::OnceLock;

use fancy_regex::Regex;
use jiff::civil::Date;

use brulion_text::{fold_key, regex_alternation, unicode_regex};

use crate::calendar::{
    DateSpec, MAX_SUPPORTED_YEAR, MIN_SUPPORTED_YEAR, add_days, add_months, day_of_week, days_to,
    is_supported_date, make_date,
};
use crate::names::{
    NameForm, UiLocale, english_ordinal, polish_plural, polish_weekday_name, weekday_name,
};
use crate::vocabulary::{ALL_LANGS, collapse_spaces, lookup_weekday, number_words, ordinal_words};

/// The largest accepted interval. Bigger values are rejected by the parsers and clamped by
/// [`normalize_rule`]; they could only produce dates beyond year 9999.
pub const MAX_RECURRENCE_INTERVAL: i64 = 99_999;

/// How often a rule repeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Freq {
    #[default]
    Day,
    Week,
    Month,
    Year,
}

/// A recurrence rule ("every 2 weeks on Monday, Friday when done").
///
/// * `weekdays` — Week only: days of the week (1 = Monday … 7 = Sunday), unique, ascending.
/// * `month_day` — Month only: the day of month (clamped to the month's length); without it (and
///   without `last_day_of_month`) the series' first date's day is used.
/// * `last_day_of_month` — Month only: "every month on the last" (wins over `month_day`).
/// * Yearly rules repeat on the base date's month and day (Feb 29 → Feb 28 in common years).
/// * `weekdays_only` — business days: with Day every `interval`-th Monday–Friday ("every
///   weekday"); with Week and no `weekdays`, Monday–Friday of every `interval`-th week.
/// * `when_done` — the next occurrence is computed from the completion date.
///
/// Multi-week intervals count Monday-based (ISO) weeks, like Obsidian Tasks / rrule.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RecurrenceRule {
    pub freq: Freq,
    pub interval: i64,
    pub weekdays: Vec<i64>,
    pub month_day: Option<i64>,
    pub last_day_of_month: bool,
    pub weekdays_only: bool,
    pub when_done: bool,
}

impl Default for RecurrenceRule {
    fn default() -> Self {
        RecurrenceRule {
            freq: Freq::Day,
            interval: 1,
            weekdays: Vec::new(),
            month_day: None,
            last_day_of_month: false,
            weekdays_only: false,
            when_done: false,
        }
    }
}

impl RecurrenceRule {
    pub fn new(freq: Freq, interval: i64) -> Self {
        RecurrenceRule {
            freq,
            interval,
            ..RecurrenceRule::default()
        }
    }
}

/// The month-day spec meaning "the last day of the month".
const LAST_DAY: i64 = 0;
/// A safety cap on the steps of [`occurrences_between`] (results are capped separately).
const MAX_STEPS: usize = 200_000;
const WORKDAYS: [i64; 5] = [1, 2, 3, 4, 5];

fn anchored(pattern: &str) -> Regex {
    unicode_regex(&format!("^(?:{pattern})\\z"))
}

/// The unit letters of Logseq repeaters ("+1w").
const REPEATER_UNITS: [(char, Freq); 4] = [
    ('d', Freq::Day),
    ('w', Freq::Week),
    ('m', Freq::Month),
    ('y', Freq::Year),
];

// =============================================================================================
// Parsing
// =============================================================================================

fn is_rule_separator(c: char) -> bool {
    matches!(c, ' ' | ',' | ';')
}

fn trim_end_separators(s: &str) -> &str {
    s.trim_end_matches(is_rule_separator)
}

/// Drops leading whitespace and 🔁/🔂 marks.
fn strip_leading_repeat_marks(s: &str) -> &str {
    s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{1F501}' || c == '\u{1F502}')
}

/// Splits "<body> when done" (folded, whitespace collapsed) into the body and the flag.
fn split_when_done(s: &str) -> (&str, bool) {
    const SUFFIXES: [&str; 8] = [
        "when done",
        "po wykonaniu",
        "po ukonczeniu",
        "od wykonania",
        "od ukonczenia",
        "nach erledigung",
        "nach abschluss",
        "ab erledigung",
    ];
    for suffix in SUFFIXES {
        let Some(body) = s.strip_suffix(suffix) else {
            continue;
        };
        if !body.is_empty() && !body.ends_with(is_rule_separator) {
            return (s, false);
        }
        return (trim_end_separators(body), true);
    }
    (s, false)
}

fn unit_word(word: &str) -> Option<Freq> {
    Some(match word {
        "day" | "days" | "dzien" | "dni" | "dnia" | "tag" | "tage" | "tagen" => Freq::Day,
        "week" | "weeks" | "tydzien" | "tygodnie" | "tygodni" | "tygodnia" | "woche" | "wochen" => {
            Freq::Week
        }
        "month" | "months" | "miesiac" | "miesiace" | "miesiecy" | "miesiaca" | "monat"
        | "monate" | "monaten" => Freq::Month,
        "year" | "years" | "rok" | "roku" | "lata" | "lat" | "jahr" | "jahre" | "jahren" => {
            Freq::Year
        }
        _ => return None,
    })
}

/// Single-word rules ("daily", "codziennie", "kwartalnie", "monatlich"): frequency and interval.
fn adverb(word: &str) -> Option<(Freq, i64)> {
    Some(match word {
        "daily" | "codziennie" | "dziennie" | "taglich" | "taeglich" => (Freq::Day, 1),
        "weekly" | "cotygodniowo" | "tygodniowo" | "wochentlich" | "woechentlich" => {
            (Freq::Week, 1)
        }
        "fortnightly" | "biweekly" | "zweiwochentlich" | "zweiwoechentlich" | "vierzehntagig" => {
            (Freq::Week, 2)
        }
        "monthly" | "comiesiecznie" | "miesiecznie" | "monatlich" => (Freq::Month, 1),
        "quarterly" | "kwartalnie" | "cokwartalnie" | "vierteljahrlich" | "vierteljaehrlich"
        | "quartalsweise" => (Freq::Month, 3),
        "semiannually" | "polrocznie" | "copolrocznie" | "halbjahrlich" | "halbjaehrlich" => {
            (Freq::Month, 6)
        }
        "yearly" | "annually" | "corocznie" | "rocznie" | "jahrlich" | "jaehrlich" => {
            (Freq::Year, 1)
        }
        _ => return None,
    })
}

/// The interval word: digits (optionally with an English ordinal suffix, "2nd"), number words
/// ("dwa", "two") or ordinals ("drugi", "second", "other"). Absent = 1. None when unknown or
/// above [`MAX_RECURRENCE_INTERVAL`].
fn parse_count(word: Option<&str>) -> Option<i64> {
    let Some(word) = word else { return Some(1) };
    let digits = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|s| word.strip_suffix(s))
        .unwrap_or(word);
    if !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) {
        return digits
            .parse::<i64>()
            .ok()
            .filter(|&n| n <= MAX_RECURRENCE_INTERVAL);
    }
    // Number and ordinal words are all far below the limit.
    number_words(ALL_LANGS)
        .get(word)
        .or_else(|| ordinal_words(ALL_LANGS).get(word))
        .map(|&n| i64::from(n))
}

/// Whether a list may be a single bare abbreviation ("pt", "do"): a weekday list of its own, yes;
/// the tail of a rule ("co tydzień do mamy"), no — there it needs a preposition, its dot or a
/// second day.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LoneAbbreviation {
    Weekday,
    Word,
}

/// One item of a weekday list ("pt", "on monday", "Do."): its day, `marked` when a preposition
/// or a dot came with it, `abbr` when it is an abbreviation.
struct WeekdayItem {
    day: i64,
    marked: bool,
    abbr: bool,
}

fn item_prep() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| unicode_regex(r"^(?:on|w|we|the|am|an)\s+"))
}

fn weekday_item(raw: &str) -> Option<WeekdayItem> {
    let item = raw.trim();
    let length = item.len();
    let item = match item_prep().find(item) {
        Ok(Some(m)) => &item[m.end()..],
        _ => item,
    };
    let item = item.strip_suffix('.').unwrap_or(item);
    let word = lookup_weekday(item, ALL_LANGS)?;
    Some(WeekdayItem {
        day: i64::from(word.day),
        marked: item.len() != length,
        abbr: word.abbr,
    })
}

/// Splits `s` at every match of `re` (`QString::split(QRegularExpression)`, empty parts kept).
fn split_by<'a>(s: &'a str, re: &Regex) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut last = 0;
    for m in re.find_iter(s) {
        let Ok(m) = m else { break };
        parts.push(&s[last..m.start()]);
        last = m.end();
    }
    parts.push(&s[last..]);
    parts
}

fn weekday_list_folded(folded: &str, lone: LoneAbbreviation) -> Vec<i64> {
    static LEADING_PREP: OnceLock<Regex> = OnceLock::new();
    static SEPARATORS: OnceLock<Regex> = OnceLock::new();
    let leading_prep = LEADING_PREP.get_or_init(|| unicode_regex("^(?:on|w|we|am|an) "));
    let separators = SEPARATORS
        .get_or_init(|| unicode_regex(r"\s*(?:,|&|\+|/)\s*|\s+(?:i|oraz|and|lub|or|und|oder)\s+"));

    // Collapse whitespace first so the separator pattern never rescans long runs.
    let collapsed = collapse_spaces(folded);
    let s = collapsed.trim();
    let before = s.len();
    let s = match leading_prep.find(s) {
        Ok(Some(m)) => &s[m.end()..],
        _ => s,
    };
    if s.is_empty() {
        return Vec::new();
    }
    let items = split_by(s, separators);
    // One item with no preposition before the list: a bare abbreviation is a word there (lone).
    let alone_as_word = lone == LoneAbbreviation::Word && items.len() == 1 && s.len() == before;
    let mut days = Vec::with_capacity(items.len());
    for raw in items {
        match weekday_item(raw) {
            Some(item) if !(alone_as_word && item.abbr && !item.marked) => days.push(item.day),
            _ => return Vec::new(),
        }
    }
    days.sort_unstable();
    days.dedup();
    days
}

/// The "on the 15th" / "15." / "ostatniego" tail of a monthly rule: the day of month, or
/// [`LAST_DAY`].
fn parse_month_day_tail(tail: &str) -> Option<i64> {
    static LAST: OnceLock<Regex> = OnceLock::new();
    static DAY: OnceLock<Regex> = OnceLock::new();
    let last = LAST.get_or_init(|| {
        anchored(
            r"(?:(?:on|w|am)\s+)?(?:the\s+)?(?:ostatni(?:ego|m)?|last|letzten)(?:\s+(?:day|dnia|dzien|dniu|tag))?(?:\s+(?:of the month|miesiaca|des monats))?",
        )
    });
    let day = DAY.get_or_init(|| {
        anchored(
            r"(?:(?:on|am)\s+)?(?:the\s+)?(?:(?:dnia|w dniu)\s+)?([0-9]{1,2})(?:st|nd|rd|th|\.|-go|-ego|-tego)?(?:\s+(?:dnia|day))?(?:\s+(?:of the month|miesiaca|des monats))?",
        )
    });
    let t = tail.trim();
    if last.is_match(t).unwrap_or(false) {
        return Some(LAST_DAY);
    }
    let m = day.captures(t).ok()??;
    let n: i64 = m.get(1)?.as_str().parse().ok()?;
    (1..=31).contains(&n).then_some(n)
}

/// A rule from a base frequency and an optional tail (a weekday list or a month day).
fn with_tail(freq: Freq, interval: i64, raw_tail: &str) -> Option<RecurrenceRule> {
    if interval < 1 {
        return None;
    }
    let mut tail = raw_tail.trim();
    if let Some(rest) = tail.strip_prefix(',') {
        tail = rest.trim();
    }
    let mut rule = RecurrenceRule::new(freq, interval);
    if tail.is_empty() {
        return Some(rule);
    }
    match freq {
        Freq::Week => {
            rule.weekdays = weekday_list_folded(tail, LoneAbbreviation::Word);
            (!rule.weekdays.is_empty()).then_some(rule)
        }
        Freq::Month => {
            let day = parse_month_day_tail(tail)?;
            if day == LAST_DAY {
                rule.last_day_of_month = true;
            } else {
                rule.month_day = Some(day);
            }
            Some(rule)
        }
        _ => None,
    }
}

/// The interval group: digits ("2", "2nd") or a number or ordinal word (never a unit word).
fn count_pattern() -> String {
    let mut words: Vec<&str> = number_words(ALL_LANGS).keys().map(String::as_str).collect();
    words.extend(ordinal_words(ALL_LANGS).keys().map(String::as_str));
    format!("([0-9]+(?:st|nd|rd|th)?|{})", regex_alternation(&words))
}

fn parse_workdays(s: &str) -> Option<RecurrenceRule> {
    static FIXED: OnceLock<Vec<Regex>> = OnceLock::new();
    static INTERVAL: OnceLock<Regex> = OnceLock::new();
    let fixed = FIXED.get_or_init(|| {
        [
            "every (?:weekday|business day|working day|workday)",
            "(?:on )?weekdays",
            "(?:w )?dni (?:robocze|powszednie)",
            "(?:co|kazdego) dni(?:a|e)? (?:robocz(?:y|ego|e)|powszedni(?:ego|e)?)",
            "co dzien (?:roboczy|powszedni)",
            "(?:od )?poniedzialku do piatku",
            "(?:from )?monday (?:to|through|-) friday",
            "(?:an )?werktag(?:s|en)",
            "jeden werktag",
            "(?:von )?montag bis freitag",
        ]
        .iter()
        .map(|p| anchored(p))
        .collect()
    });
    let interval = INTERVAL.get_or_init(|| {
        anchored(&format!(
            "(?:every|co|alle) {} (?:weekdays|business days|working days|dni robocze|dni roboczych|werktage)",
            count_pattern()
        ))
    });
    let mut rule = RecurrenceRule {
        weekdays_only: true,
        ..RecurrenceRule::new(Freq::Day, 1)
    };
    if fixed.iter().any(|re| re.is_match(s).unwrap_or(false)) {
        return Some(rule);
    }
    let m = interval.captures(s).ok()??;
    let n = parse_count(m.get(1).map(|g| g.as_str()))?;
    if n < 1 {
        return None;
    }
    rule.interval = n;
    Some(rule)
}

/// The units of "every N <unit>" in every language.
const UNIT_PATTERN: &str = "(days?|weeks?|months?|years?|dzien|dni|dnia|tydzien|tygodnie|tygodni|tygodnia|miesiac|miesiace|miesiecy|miesiaca|rok|roku|lata|lat|tage?n?|wochen?|monate?n?|jahre?n?)";

// The readers of a rule body, tried in order (parse_body): each reads one shape or gives nothing.

/// "every 2 weeks on …", "co 3 dni", "co drugi tydzien w piatek", "kazdy miesiac 15.", "alle 2
/// wochen am …", "jede zweite woche", "jeden monat am 15."
fn read_unit_rule(s: &str) -> Option<RecurrenceRule> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        anchored(&format!(
            "(?:every|co|kazd(?:y|a|e|ego)|each|jede[nrs]?|alle)(?: {})? {}(?![a-z])(.*)",
            count_pattern(),
            UNIT_PATTERN
        ))
    });
    let m = re.captures(s).ok()??;
    let freq = unit_word(m.get(2)?.as_str())?;
    let n = parse_count(m.get(1).map(|g| g.as_str()))?;
    with_tail(freq, n, m.get(3).map_or("", |g| g.as_str()))
}

/// "every quarter", "co 2 kwartaly", "co kwartal 15.", "jedes quartal" → months × 3.
fn read_quarter_rule(s: &str) -> Option<RecurrenceRule> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        anchored(&format!(
            "(?:every|co|kazd(?:y|ego)|each|jede[ns]?|alle)(?: {})? (?:quarters?|kwartal(?:y|ow|u)?|quartale?n?)(?![a-z])(.*)",
            count_pattern()
        ))
    });
    let m = re.captures(s).ok()??;
    let n = parse_count(m.get(1).map(|g| g.as_str()))?;
    if 3 * n > MAX_RECURRENCE_INTERVAL {
        return None;
    }
    with_tail(Freq::Month, 3 * n, m.get(2).map_or("", |g| g.as_str()))
}

/// "every half year", "co pol roku", "jedes halbe jahr" (+ a month-day tail) → every 6 months.
fn read_half_year_rule(s: &str) -> Option<RecurrenceRule> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        anchored(
            "(?:every|co|each|jedes|alle) (?:half(?: a)?[ -]year|pol roku|halbe jahr)(?![a-z])(.*)",
        )
    });
    let m = re.captures(s).ok()??;
    with_tail(Freq::Month, 6, m.get(1).map_or("", |g| g.as_str()))
}

/// "kazdego dnia", "kazdego miesiaca 15."
fn read_each_rule(s: &str) -> Option<RecurrenceRule> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| anchored("kazdego (dnia|tygodnia|miesiaca|roku)(?![a-z])(.*)"));
    let m = re.captures(s).ok()??;
    let freq = unit_word(m.get(1)?.as_str())?;
    with_tail(freq, 1, m.get(2).map_or("", |g| g.as_str()))
}

/// "weekly", "codziennie", "monatlich am 15."
fn read_adverb_rule(s: &str) -> Option<RecurrenceRule> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| anchored("([a-z]+)(?![a-z])(.*)"));
    let m = re.captures(s).ok()??;
    let (freq, interval) = adverb(m.get(1)?.as_str())?;
    with_tail(freq, interval, m.get(2).map_or("", |g| g.as_str()))
}

/// "every monday and friday", "co poniedzialek", "w kazdy piatek", "w poniedzialki i czwartki",
/// "mondays"; after 🔁 a bare weekday list ("pn, pt") reads as weekly on those days too.
fn read_weekday_rule(s: &str) -> Option<RecurrenceRule> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        anchored(
            r"(?:(?:every|each|co|(?:w |we )?kazd(?:y|a|e|ego)|w|we|on|jede[nr]?|am|an)\s+)?(.+)",
        )
    });
    let m = re.captures(s).ok()??;
    let weekdays = weekday_list_folded(m.get(1)?.as_str(), LoneAbbreviation::Weekday);
    (!weekdays.is_empty()).then(|| RecurrenceRule {
        weekdays,
        ..RecurrenceRule::new(Freq::Week, 1)
    })
}

/// The rule body (folded, whitespace collapsed, without the "when done" suffix): the first reader
/// that reads it.
fn parse_body(s: &str) -> Option<RecurrenceRule> {
    let readers: [fn(&str) -> Option<RecurrenceRule>; 7] = [
        parse_workdays,
        read_unit_rule,
        read_quarter_rule,
        read_half_year_rule,
        read_each_rule,
        read_adverb_rule,
        read_weekday_rule,
    ];
    readers.iter().find_map(|read| read(s))
}

// =============================================================================================
// Formatting
// =============================================================================================

fn effective_weekdays(r: &RecurrenceRule) -> Vec<i64> {
    if !r.weekdays.is_empty() {
        return r.weekdays.clone();
    }
    if r.weekdays_only {
        WORKDAYS.to_vec()
    } else {
        Vec::new()
    }
}

/// A language whose rules read "every N <unit> [on …]" word for word (English, German); `%1` is
/// the interval.
struct RuleWords {
    names: UiLocale,
    weekday: &'static str,
    n_weekdays: &'static str,
    day: &'static str,
    n_days: &'static str,
    week: &'static str,
    /// "every week" before its days ("jede Woche am …").
    week_on: &'static str,
    n_weeks: &'static str,
    /// Before the weekdays.
    on: &'static str,
    month: &'static str,
    n_months: &'static str,
    on_last_day: &'static str,
    on_month_day: fn(i64) -> String,
    year: &'static str,
    n_years: &'static str,
}

const ENGLISH_RULE_WORDS: RuleWords = RuleWords {
    names: UiLocale::English,
    weekday: "every weekday",
    n_weekdays: "every %1 weekdays",
    day: "every day",
    n_days: "every %1 days",
    week: "every week",
    week_on: "every week",
    n_weeks: "every %1 weeks",
    on: " on ",
    month: "every month",
    n_months: "every %1 months",
    on_last_day: " on the last",
    on_month_day: |day| format!(" on the {}", english_ordinal(day)),
    year: "every year",
    n_years: "every %1 years",
};

const GERMAN_RULE_WORDS: RuleWords = RuleWords {
    names: UiLocale::German,
    weekday: "werktags",
    n_weekdays: "alle %1 Werktage",
    day: "täglich",
    n_days: "alle %1 Tage",
    week: "wöchentlich",
    week_on: "jede Woche",
    n_weeks: "alle %1 Wochen",
    on: " am ",
    month: "monatlich",
    n_months: "alle %1 Monate",
    on_last_day: " am letzten Tag",
    on_month_day: |day| format!(" am {day}."),
    year: "jährlich",
    n_years: "alle %1 Jahre",
};

/// `one` for an interval of 1, else `many` with the interval.
fn every(r: &RecurrenceRule, one: &str, many: &str) -> String {
    if r.interval == 1 {
        one.to_string()
    } else {
        many.replace("%1", &r.interval.to_string())
    }
}

fn weekly_with(w: &RuleWords, r: &RecurrenceRule) -> String {
    let days = effective_weekdays(r);
    if days.is_empty() {
        return every(r, w.week, w.n_weeks);
    }
    let names: Vec<&str> = days
        .iter()
        .map(|&d| weekday_name(d, w.names, NameForm::Nominative))
        .collect();
    every(r, w.week_on, w.n_weeks) + w.on + &names.join(", ")
}

fn monthly_with(w: &RuleWords, r: &RecurrenceRule) -> String {
    let base = every(r, w.month, w.n_months);
    if r.last_day_of_month {
        return base + w.on_last_day;
    }
    match r.month_day {
        Some(day) => base + &(w.on_month_day)(day),
        None => base,
    }
}

fn format_with(w: &RuleWords, r: &RecurrenceRule) -> String {
    match r.freq {
        Freq::Day if r.weekdays_only => every(r, w.weekday, w.n_weekdays),
        Freq::Day => every(r, w.day, w.n_days),
        Freq::Week => weekly_with(w, r),
        Freq::Month => monthly_with(w, r),
        Freq::Year => every(r, w.year, w.n_years),
    }
}

fn format_polish(r: &RecurrenceRule) -> String {
    let n = r.interval;
    match r.freq {
        Freq::Day if r.weekdays_only => {
            if n == 1 {
                "w dni robocze".into()
            } else {
                format!("co {n} dni robocze")
            }
        }
        Freq::Day => {
            if n == 1 {
                "codziennie".into()
            } else {
                format!("co {n} dni")
            }
        }
        Freq::Week => {
            let base = if n == 1 {
                "co tydzień".to_string()
            } else {
                format!(
                    "co {n} {}",
                    polish_plural(n, "tydzień", "tygodnie", "tygodni")
                )
            };
            let days = effective_weekdays(r);
            if days.is_empty() {
                return base;
            }
            let names: Vec<&str> = days
                .iter()
                .map(|&d| polish_weekday_name(d, NameForm::Accusative))
                .collect();
            let prep = if days[0] == 2 { "we" } else { "w" };
            format!("{base} {prep} {}", names.join(", "))
        }
        Freq::Month => {
            let base = if n == 1 {
                "co miesiąc".to_string()
            } else {
                format!(
                    "co {n} {}",
                    polish_plural(n, "miesiąc", "miesiące", "miesięcy")
                )
            };
            if r.last_day_of_month {
                return base + " ostatniego";
            }
            match r.month_day {
                Some(day) => format!("{base} {day}."),
                None => base,
            }
        }
        Freq::Year => {
            if n == 1 {
                "co rok".into()
            } else {
                format!("co {n} {}", polish_plural(n, "rok", "lata", "lat"))
            }
        }
    }
}

// =============================================================================================
// Occurrences
// =============================================================================================

/// The day of month and the month taken from the series' first date.
#[derive(Clone, Copy)]
struct SeriesContext {
    /// The day of month to aim for when the rule has no month day.
    day: i64,
    /// The month of yearly rules.
    month: i64,
}

fn context_of(date: Date) -> SeriesContext {
    SeriesContext {
        day: i64::from(date.day()),
        month: i64::from(date.month()),
    }
}

fn month_day_spec(r: &RecurrenceRule, ctx: SeriesContext) -> i64 {
    if r.last_day_of_month {
        LAST_DAY
    } else {
        r.month_day.unwrap_or(ctx.day)
    }
}

/// The day of a month-day spec in a month (clamped; LAST_DAY = the last day), or None outside the
/// supported years.
fn day_in(year: i64, month: i64, spec: i64) -> Option<Date> {
    if year < i64::from(MIN_SUPPORTED_YEAR) || year > i64::from(MAX_SUPPORTED_YEAR) {
        return None;
    }
    let dim = i64::from(make_date(year, month, 1)?.days_in_month());
    make_date(
        year,
        month,
        if spec == LAST_DAY { dim } else { spec.min(dim) },
    )
}

/// `n` business days (Mon–Fri) forward from `date`.
fn add_business_days(date: Date, n: i64) -> Option<Date> {
    // Whole weeks first (5 business days = 7 calendar days), then the rest day by day.
    let weeks = (n - 1) / 5;
    let mut day = add_days(date, weeks * 7)?;
    let mut dow = i64::from(day_of_week(date));
    let mut left = n - weeks * 5;
    while left > 0 {
        day = add_days(day, 1)?;
        dow = dow % 7 + 1;
        if dow <= 5 {
            left -= 1;
        }
    }
    Some(day)
}

/// The next date of the series strictly after `date`.
fn step(r: &RecurrenceRule, date: Date, ctx: SeriesContext) -> Option<Date> {
    let n = r.interval;
    match r.freq {
        Freq::Day if r.weekdays_only => add_business_days(date, n),
        Freq::Day => add_days(date, n),
        Freq::Week => {
            let days = effective_weekdays(r);
            if days.is_empty() {
                return add_days(date, 7 * n);
            }
            let dow = i64::from(day_of_week(date));
            if let Some(&later) = days.iter().find(|&&d| d > dow) {
                return add_days(date, later - dow);
            }
            let next_week_monday = add_days(date, 1 - dow + 7 * n)?;
            add_days(next_week_monday, days[0] - 1)
        }
        Freq::Month => {
            let spec = month_day_spec(r, ctx);
            let here = day_in(i64::from(date.year()), i64::from(date.month()), spec)?;
            if here > date {
                return Some(here);
            }
            let target = add_months(date.first_of_month(), n)?;
            day_in(i64::from(target.year()), i64::from(target.month()), spec)
        }
        Freq::Year => {
            let here = day_in(i64::from(date.year()), ctx.month, ctx.day)?;
            if here > date {
                return Some(here);
            }
            day_in(i64::from(date.year()) + n, ctx.month, ctx.day)
        }
    }
}

/// [`step`], or None when the next date is outside the supported years.
fn safe_step(r: &RecurrenceRule, date: Date, ctx: SeriesContext) -> Option<Date> {
    step(r, date, ctx).filter(|&d| is_supported_date(d))
}

/// Business-day series: after the first step every occurrence is a weekday, and 5 steps of n
/// business days are exactly n calendar weeks, so whole blocks of 7·n days can be skipped.
fn fast_forward_business_days(
    r: &RecurrenceRule,
    anchor: Date,
    from: Date,
    ctx: SeriesContext,
) -> Option<Date> {
    let first = safe_step(r, anchor, ctx)?;
    if first >= from {
        return None;
    }
    let period = 7 * r.interval;
    let k = days_to(first, from) / period - 1;
    if k >= 1 {
        add_days(first, k * period)
    } else {
        None
    }
}

/// A jump close to `from` for long series, so old anchors do not iterate for years: a series
/// position (not necessarily an occurrence) strictly before `from`, or None to start at the
/// anchor. Only whole periods are skipped, which keeps the series identical.
fn fast_forward(r: &RecurrenceRule, anchor: Date, from: Date, ctx: SeriesContext) -> Option<Date> {
    if r.freq == Freq::Day && r.weekdays_only {
        return fast_forward_business_days(r, anchor, from, ctx);
    }
    if matches!(r.freq, Freq::Day | Freq::Week) {
        let period = if r.freq == Freq::Day {
            r.interval
        } else {
            7 * r.interval
        };
        let k = days_to(anchor, from) / period - 1;
        return if k >= 1 {
            add_days(anchor, k * period)
        } else {
            None
        };
    }
    let period_months = if r.freq == Freq::Month {
        r.interval
    } else {
        12 * r.interval
    };
    let diff_months = (i64::from(from.year()) - i64::from(anchor.year())) * 12
        + (i64::from(from.month()) - i64::from(anchor.month()));
    let k = diff_months / period_months - 1;
    if k < 1 {
        return None;
    }
    if r.freq == Freq::Month {
        let target = add_months(anchor.first_of_month(), k * period_months)?;
        return day_in(
            i64::from(target.year()),
            i64::from(target.month()),
            month_day_spec(r, ctx),
        );
    }
    day_in(
        i64::from(anchor.year()) + k * r.interval,
        ctx.month,
        ctx.day,
    )
}

// =============================================================================================
// The public API
// =============================================================================================

/// A rule cleaned (one built by the UI or read from JSON): the interval clamped to 1 …
/// [`MAX_RECURRENCE_INTERVAL`], weekdays filtered to 1–7, deduplicated and sorted (Week only),
/// `month_day` kept only for Month and 1–31, `last_day_of_month` only for Month,
/// `weekdays_only` only for Day or for Week without weekdays.
pub fn normalize_rule(rule: &RecurrenceRule) -> RecurrenceRule {
    let mut out = RecurrenceRule::new(rule.freq, rule.interval.clamp(1, MAX_RECURRENCE_INTERVAL));
    if rule.freq == Freq::Week {
        for &d in &rule.weekdays {
            if (1..=7).contains(&d) && !out.weekdays.contains(&d) {
                out.weekdays.push(d);
            }
        }
        out.weekdays.sort_unstable();
    }
    if rule.freq == Freq::Month {
        if rule.last_day_of_month {
            out.last_day_of_month = true;
        } else if let Some(day) = rule.month_day.filter(|d| (1..=31).contains(d)) {
            out.month_day = Some(day);
        }
    }
    out.weekdays_only = rule.weekdays_only
        && (rule.freq == Freq::Day || (rule.freq == Freq::Week && out.weekdays.is_empty()));
    out.when_done = rule.when_done;
    out
}

/// A rule written in canonical English (Obsidian Tasks: "every 2 weeks on Monday, Friday",
/// "every month on the last", "every weekday when done"), Polish ("co tydzień w poniedziałek,
/// piątek", "co miesiąc 15.", "w dni robocze po wykonaniu") or German ("jede Woche am Montag,
/// Freitag", "monatlich am 15.", "werktags nach Erledigung"), plus common variants ("daily",
/// "every other week", "co drugi dzień", "w każdy piątek", "co kwartał", "every mon, fri", "alle
/// zwei Wochen", "jeden Montag", "montags", "vierteljährlich"). Case-insensitive, diacritics
/// optional, a leading 🔁 ignored. None for unsupported or malformed text ("every month on the
/// 2nd Tuesday").
pub fn parse_recurrence(input: &str) -> Option<RecurrenceRule> {
    // Folding also drops the emoji variation selector (U+FE0F is a combining mark).
    let folded = collapse_spaces(strip_leading_repeat_marks(&fold_key(input)));
    // Trailing separators are tolerated ("every week on Monday, Friday,").
    let (body, when_done) = split_when_done(trim_end_separators(&folded).trim());
    if body.is_empty() {
        return None;
    }
    let mut rule = parse_body(body)?;
    rule.when_done = when_done;
    Some(normalize_rule(&rule))
}

/// A rule formatted. English gives the canonical Obsidian-Tasks-compatible text written into
/// files ("every week on Monday, Friday when done"); Polish and German the UI forms ("co tydzień
/// w poniedziałek, piątek po wykonaniu", "jede Woche am Montag, Freitag nach Erledigung"). All
/// round-trip through [`parse_recurrence`]. The rule is normalised first.
pub fn format_recurrence(rule: &RecurrenceRule, locale: UiLocale) -> String {
    let r = normalize_rule(rule);
    match locale {
        UiLocale::Polish => format_polish(&r) + if r.when_done { " po wykonaniu" } else { "" },
        UiLocale::German => {
            format_with(&GERMAN_RULE_WORDS, &r) + if r.when_done { " nach Erledigung" } else { "" }
        }
        UiLocale::English => {
            format_with(&ENGLISH_RULE_WORDS, &r) + if r.when_done { " when done" } else { "" }
        }
    }
}

/// Any supported phrasing as the canonical English text; "" when invalid.
pub fn canonical_recurrence(input: &str) -> String {
    parse_recurrence(input)
        .map(|r| format_recurrence(&r, UiLocale::English))
        .unwrap_or_default()
}

/// A weekday list ("poniedziałek i piątek", "w środę, sobotę", "pn, pt", "mondays and fridays")
/// as unique days 1–7 in ascending order; empty when any item is not a weekday.
pub fn parse_weekday_list(input: &str) -> Vec<i64> {
    weekday_list_folded(&fold_key(input), LoneAbbreviation::Weekday)
}

/// A Logseq/org-mode repeater as a rule: "+1w" (shift from the original date), "++2d"
/// (catch-up, treated like "+"), ".+1m" (from the completion date → `when_done`). Hour repeaters
/// ("+3h") and malformed input give None.
pub fn repeater_to_rule(repeater: &str) -> Option<RecurrenceRule> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| anchored(r"(\.\+|\+\+|\+)([0-9]+)([A-Za-z])"));
    let m = re.captures(repeater.trim()).ok()??;
    let interval: i64 = m.get(2)?.as_str().parse().ok()?;
    let letter = m.get(3)?.as_str().chars().next()?.to_ascii_lowercase();
    let (_, freq) = REPEATER_UNITS.iter().find(|(l, _)| *l == letter)?;
    if !(1..=MAX_RECURRENCE_INTERVAL).contains(&interval) {
        return None;
    }
    Some(RecurrenceRule {
        when_done: m.get(1)?.as_str() == ".+",
        ..RecurrenceRule::new(*freq, interval)
    })
}

/// The inverse of [`repeater_to_rule`] for rules Logseq can express (no weekdays, month day or
/// business days): {Week, 1} → "+1w", with `when_done` → ".+1w". "" when not expressible.
pub fn rule_to_repeater(rule: &RecurrenceRule) -> String {
    let r = normalize_rule(rule);
    if !r.weekdays.is_empty() || r.month_day.is_some() || r.last_day_of_month || r.weekdays_only {
        return String::new();
    }
    let letter = REPEATER_UNITS
        .iter()
        .find(|(_, f)| *f == r.freq)
        .map_or('d', |(l, _)| *l);
    format!(
        "{}{}{letter}",
        if r.when_done { ".+" } else { "+" },
        r.interval
    )
}

/// The next occurrence strictly after `from` — or, for `when_done` rules with a `completed_on`
/// date, strictly after the completion date. The time of `from` is kept. Monthly rules clamp to
/// the month's length (Jan 31 + 1 month → Feb 28/29); without a month day the base date's day is
/// used. None when the next date would lie beyond year 9999 (or `from` outside 1–9999).
///
/// Without the series' first date the base date is taken as the anchor, so a clamped date drifts:
/// Feb 28 (from Jan 31) → Mar 28, and Feb 28 (from a Feb 29) stays on Feb 28. When the anchor is
/// known, [`next_occurrence_in_series`] gives the dates [`occurrences_between`] shows.
pub fn next_occurrence(
    rule: &RecurrenceRule,
    from: &DateSpec,
    completed_on: Option<Date>,
) -> Option<DateSpec> {
    next_in(rule, None, from, completed_on)
}

/// [`next_occurrence`] for a series that started at `anchor`: the day of month (monthly rules
/// without a month day) and the month and day (yearly rules) come from `anchor`, not from `from`,
/// exactly as in [`occurrences_between`]. So Jan 31 monthly goes Feb 28 → Mar 31, and 2028-02-29
/// yearly goes 2029-02-28 → … → 2032-02-29; iterating this from `anchor` yields the calendar's
/// dates. `completed_on` still replaces `from` for `when_done` rules. None when `anchor` lies
/// outside 1–9999 or as in [`next_occurrence`].
pub fn next_occurrence_in_series(
    rule: &RecurrenceRule,
    anchor: Date,
    from: &DateSpec,
    completed_on: Option<Date>,
) -> Option<DateSpec> {
    if !is_supported_date(anchor) {
        return None;
    }
    next_in(rule, Some(anchor), from, completed_on)
}

fn next_in(
    rule: &RecurrenceRule,
    anchor: Option<Date>,
    from: &DateSpec,
    completed_on: Option<Date>,
) -> Option<DateSpec> {
    if !is_supported_date(from.date) {
        return None;
    }
    let r = normalize_rule(rule);
    let base = match completed_on {
        Some(done) if r.when_done && is_supported_date(done) => done,
        _ => from.date,
    };
    let ctx = context_of(anchor.unwrap_or(base));
    safe_step(&r, base, ctx).map(|next| DateSpec::new(next, from.time))
}

/// All occurrences of a series starting at `anchor` that fall within `from ..= to` (compared by
/// date), each with the anchor's time. The anchor itself is the first occurrence (even when it
/// does not match the rule's weekdays, like a task's original due date). Later occurrences
/// remember the anchor's day of month (Jan 31 monthly → Feb 28, Mar 31, …). `when_done` is
/// ignored. At most `max` results; old anchors are fast-forwarded, so the cost depends on the
/// range, not on the anchor's age.
pub fn occurrences_between(
    rule: &RecurrenceRule,
    anchor: &DateSpec,
    from: Date,
    to: Date,
    max: usize,
) -> Vec<DateSpec> {
    let mut out = Vec::new();
    if !is_supported_date(anchor.date) || from > to || anchor.date > to || max == 0 {
        return out;
    }
    let r = normalize_rule(rule);
    let ctx = context_of(anchor.date);
    let mut cur = anchor.date;
    if anchor.date >= from {
        out.push(*anchor);
    } else if let Some(ahead) = fast_forward(&r, anchor.date, from, ctx) {
        cur = ahead;
    }
    for _ in 0..MAX_STEPS {
        if out.len() >= max {
            break;
        }
        let Some(next) = safe_step(&r, cur, ctx) else {
            break;
        };
        if next > to || next <= cur {
            break;
        }
        if next >= from {
            out.push(DateSpec::new(next, anchor.time));
        }
        cur = next;
    }
    out
}

/// The default `max` of the C++'s `occurrencesBetween`.
pub const DEFAULT_MAX_OCCURRENCES: usize = 500;
