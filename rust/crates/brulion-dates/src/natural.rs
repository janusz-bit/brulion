//! Natural-language dates (`dates/natural.h`, docs/SYNTAX.md §8): "jutro o 18", "w przyszły
//! piątek", "za 3 godziny", "15 października", "next friday 6pm", "nächsten Freitag um 9".
//!
//! How it works: the input is folded (lower case, no diacritics — users may type "srode" for
//! "środę") keeping a map back to the original. Regex matchers (`natural_matchers.rs`) run on the
//! folded text and produce candidate tokens: a date, a time, a time-of-day word or an exact
//! relative date-time. Overlaps are resolved longest first (protected spans such as URLs are
//! occupied from the start), adjacent compatible tokens ("jutro" + "o 18") are merged into groups,
//! weak tokens ("o 9", "pt", "the 2nd") are kept only in a clear context, and each valid group is
//! resolved to a [`DateSpec`].

use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, ZonedDateTime};

use brulion_text::{FoldedText, fold_key_with_map};
use brulion_util::unicode::{is_letter, is_punct, nfc, to_lower};

use crate::calendar::{DateSpec, add_days, is_supported_date, make_time, sanitize_week_start};
use crate::names::UiLocale;
use crate::natural_matchers::natural_matchers;
use crate::protect::protected_mask;

/// A recognised date phrase: the resolved date (and time, if the phrase had one) and the byte
/// range of the phrase in the original, unfolded text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NaturalDate {
    pub spec: DateSpec,
    pub start: usize,
    pub length: usize,
}

impl NaturalDate {
    pub fn end(&self) -> usize {
        self.start + self.length
    }

    pub fn range(&self) -> std::ops::Range<usize> {
        self.start..self.end()
    }
}

/// The moment natural-language dates are read relative to (the C++'s `QDateTime`): a wall-clock
/// date and time and the zone it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    pub datetime: DateTime,
    pub time_zone: TimeZone,
}

impl Now {
    pub fn new(datetime: DateTime, time_zone: TimeZone) -> Self {
        Now {
            datetime,
            time_zone,
        }
    }

    /// A wall-clock moment without a zone: its clocks never change (UTC's rules).
    pub fn floating(datetime: DateTime) -> Self {
        Now::new(datetime, TimeZone::UTC)
    }

    pub fn date(&self) -> Date {
        self.datetime.date()
    }

    /// The wall-clock date and time `secs` seconds of elapsed time later (`QDateTime::addSecs`):
    /// across a change of the clocks the wall clock moves by more or less. Civil arithmetic where
    /// the zone cannot hold the moment (jiff's instants end some hours before 10000-01-01).
    pub fn add_seconds(&self, secs: i64) -> Option<DateTime> {
        let elapsed = SignedDuration::from_secs(secs);
        self.time_zone
            .to_zoned_datetime(self.datetime)
            .and_then(|z| z.checked_add(elapsed))
            .map(|z| z.datetime())
            .or_else(|_| self.datetime.checked_add(elapsed))
            .ok()
    }
}

impl From<&ZonedDateTime> for Now {
    fn from(z: &ZonedDateTime) -> Self {
        Now::new(z.datetime(), z.time_zone().clone())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Daypart {
    Morning,
    Forenoon,
    Afternoon,
    Evening,
    Night,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Meridiem {
    Am,
    Pm,
}

/// Why a token is ambiguous: Alone = accepted only as the whole input ("pt", "evening"); Hour =
/// a bare "o 9" that needs a time-ish context; Ordinal = a day-of-month ordinal that is no date
/// when a noun follows ("the 2nd bug").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Weakness {
    #[default]
    None,
    Alone,
    Hour,
    Ordinal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct TimeSpec {
    pub hour: Option<i64>,
    pub minute: Option<i64>,
    pub meridiem: Option<Meridiem>,
    pub daypart: Option<Daypart>,
    /// A midnight word: with a named day it means the end of that day.
    pub midnight: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct TokenValue {
    pub date: Option<Date>,
    pub time: Option<TimeSpec>,
    /// The exact date-time of "za 3 godziny"; never merged.
    pub exact: Option<DateSpec>,
    pub weak: Weakness,
    /// The phrase ends with an abbreviation ("pon", "paź", "Fri"): a dot right after it is its
    /// own ("w pon. o 9").
    pub abbr: bool,
}

/// The parsing context: the folded input with its offset map and the reference date and time.
pub(crate) struct Ctx<'a> {
    pub folded: FoldedText,
    pub original: &'a str,
    pub now: &'a Now,
    pub today: Date,
    /// Now without seconds.
    pub now_minute: Time,
    pub week_start: Weekday,
    pub locale: UiLocale,
    /// The first folded byte that is not whitespace or punctuation.
    pub first_content: usize,
    /// Just after the last such byte.
    pub content_end: usize,
}

impl Ctx<'_> {
    pub fn text(&self) -> &str {
        &self.folded.text
    }

    /// The original text of a folded range.
    pub fn original_slice(&self, start: usize, end: usize) -> &str {
        &self.original[self.folded.to_original(start)..self.folded.to_original(end)]
    }
}

/// A candidate token: a matcher's value and its span in the folded text.
#[derive(Debug, Clone, Copy)]
struct Token {
    value: TokenValue,
    start: usize,
    end: usize,
    prio: usize,
}

// =============================================================================================
// Times
// =============================================================================================

fn daypart_time(part: Daypart) -> Time {
    let hour = match part {
        Daypart::Morning => 8,
        Daypart::Forenoon => 10,
        Daypart::Afternoon => 15,
        Daypart::Evening => 19,
        Daypart::Night => 22,
    };
    Time::constant(hour, 0, 0, 0)
}

/// The final wall-clock time of a spec, applying am/pm and time-of-day words.
fn resolve_time(spec: &TimeSpec) -> Option<Time> {
    if spec.midnight {
        return Some(Time::midnight());
    }
    let Some(mut h) = spec.hour else {
        return spec.daypart.map(daypart_time);
    };
    let min = spec.minute.unwrap_or(0);
    if spec.meridiem == Some(Meridiem::Pm) && h < 12 {
        h += 12;
    } else if spec.meridiem == Some(Meridiem::Am) && h == 12 {
        h = 0;
    } else if let (None, Some(part)) = (spec.meridiem, spec.daypart) {
        // Hour 0 is unambiguous (24-hour clock): "tonight at 0:00" must not become noon.
        if matches!(part, Daypart::Afternoon | Daypart::Evening) && (1..12).contains(&h) {
            h += 12;
        } else if part == Daypart::Evening && h == 12 {
            h = 0; // "tonight at 12" = midnight
        } else if part == Daypart::Night {
            h = if h == 12 {
                0
            } else if (6..12).contains(&h) {
                h + 12
            } else {
                h
            };
        }
    }
    if !(0..=23).contains(&h) || !(0..=59).contains(&min) {
        return None;
    }
    make_time(h, min)
}

// =============================================================================================
// The context of weak tokens
// =============================================================================================

/// Words after a bare "o 9" / "at 9" that make it read as a time.
const HOUR_FOLLOWERS: &[&str] = &[
    "w",
    "we",
    "na",
    "do",
    "z",
    "ze",
    "i",
    "a",
    "oraz",
    "lub",
    "albo",
    "u",
    "przy",
    "pod",
    "nad",
    "przed",
    "po",
    "dla",
    "przez",
    "ale",
    "bo",
    "zeby",
    "gdy",
    "jak",
    "jesli",
    "czy",
    "wiec",
    "tez",
    "juz",
    "trzeba",
    "musze",
    "sie",
    "mam",
    "mamy",
    "bede",
    "bedzie",
    "bedziemy",
    "ide",
    "idziemy",
    "wyjazd",
    "wyjscie",
    "spotkanie",
    "in",
    "on",
    "at",
    "with",
    "for",
    "to",
    "and",
    "or",
    "but",
    "until",
    "by",
    "then",
    "sharp",
    "und",
    "oder",
    "am",
    "im",
    "mit",
    "zum",
    "zur",
    "bei",
    "fur",
    "fuer",
    "bis",
    "treffen",
    "termin",
    "anrufen",
    "abholen",
    "dann",
    "aber",
];

fn is_hour_follower(word: &str) -> bool {
    HOUR_FOLLOWERS.contains(&word)
}

/// Words after a day-of-month ordinal that keep it a date: the hour followers without English
/// prepositions that often introduce a noun phrase ("the 2nd in line"), plus a few period words.
fn is_ordinal_follower(word: &str) -> bool {
    if matches!(word, "in" | "on" | "with" | "for" | "to" | "sharp") {
        return false;
    }
    is_hour_follower(word)
        || matches!(
            word,
            "of" | "next"
                | "this"
                | "every"
                | "please"
                | "kazdego"
                | "tego"
                | "przyszlego"
                | "nastepnego"
                | "biezacego"
                | "miesiaca"
        )
}

// =============================================================================================
// Tokenising and grouping
// =============================================================================================

/// Something usable and within the supported years (not "za 9999 lat").
fn has_valid_value(v: &TokenValue) -> bool {
    if v.date.is_some_and(|d| !is_supported_date(d))
        || v.exact.is_some_and(|e| !is_supported_date(e.date))
    {
        return false;
    }
    v.date.is_some() || v.time.is_some() || v.exact.is_some()
}

/// A "." at `pos` that ends an abbreviation: whitespace or the end of the text follows it.
fn abbreviation_dot_at(s: &str, pos: usize) -> bool {
    s[pos..]
        .strip_prefix('.')
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

/// Every match of every matcher whose value is valid, in matcher order (`prio`).
fn candidate_tokens(ctx: &Ctx<'_>) -> Vec<Token> {
    let mut all = Vec::new();
    for (prio, matcher) in natural_matchers(ctx.locale).iter().enumerate() {
        for m in matcher.re.captures_iter(ctx.text()) {
            // (A matcher that gives up — fancy-regex's backtracking limit, which linear patterns
            // never reach — finds nothing more.)
            let Ok(m) = m else { break };
            let Some(whole) = m.get(0) else { continue };
            if whole.start() == whole.end() {
                continue;
            }
            // A builder failing on a token of a date the calendar cannot hold yields nothing.
            let value = (matcher.build)(&m, ctx);
            if let Some(value) = value.filter(has_valid_value) {
                // "w pon. o 9", "15 paź. o 10": the dot of an abbreviation is part of the
                // phrase, so a time after it still joins it and no stray dot stays in the text.
                let end = if value.abbr && abbreviation_dot_at(ctx.text(), whole.end()) {
                    whole.end() + 1
                } else {
                    whole.end()
                };
                all.push(Token {
                    value,
                    start: whole.start(),
                    end,
                    prio,
                });
            }
        }
    }
    all
}

/// All candidate tokens; overlaps resolved longest first, then leftmost, then matcher order.
/// Protected spans (URLs, links, code, tags, date tokens) are occupied from the start.
fn collect_tokens(ctx: &Ctx<'_>) -> Vec<Token> {
    let mut all = candidate_tokens(ctx);
    all.sort_by(|a, b| {
        (b.end - b.start)
            .cmp(&(a.end - a.start))
            .then(a.start.cmp(&b.start))
            .then(a.prio.cmp(&b.prio))
    });
    let mut taken = protected_mask(ctx.text());
    let mut picked = Vec::new();
    for t in all {
        if taken[t.start..t.end].iter().any(|&b| b) {
            continue;
        }
        taken[t.start..t.end].fill(true);
        picked.push(t);
    }
    picked.sort_by_key(|t| t.start);
    picked
}

#[derive(Debug, Clone, Copy)]
struct Group {
    start: usize,
    end: usize,
    token_count: usize,
    /// Of the first token (only relevant for single tokens).
    weak: Weakness,
    date: Option<Date>,
    time: TimeSpec,
    has_time: bool,
    exact: Option<DateSpec>,
}

fn new_group(t: &Token) -> Group {
    Group {
        start: t.start,
        end: t.end,
        token_count: 1,
        weak: t.value.weak,
        date: t.value.date,
        time: t.value.time.unwrap_or_default(),
        has_time: t.value.time.is_some(),
        exact: t.value.exact,
    }
}

/// What may separate merged tokens: whitespace with at most one ",", ":" or dash ("jutro: 18:00",
/// "15.10 – 18:30").
fn is_merge_gap(gap: &str) -> bool {
    let rest = gap.trim_start_matches(char::is_whitespace);
    let rest = rest.strip_prefix([',', ':', '–', '—', '-']).unwrap_or(rest);
    rest.trim_start_matches(char::is_whitespace).is_empty()
}

fn can_merge(g: &Group, t: &Token, ctx: &Ctx<'_>) -> bool {
    if g.exact.is_some() || t.value.exact.is_some() {
        return false;
    }
    if g.end > t.start || !is_merge_gap(&ctx.text()[g.end..t.start]) {
        return false;
    }
    if let (Some(a), Some(b)) = (t.value.date, g.date)
        && a != b
    {
        return false;
    }
    if let Some(tt) = &t.value.time {
        if tt.hour.is_some() && g.time.hour.is_some() {
            return false;
        }
        if tt.daypart.is_some() && g.time.daypart.is_some() {
            return false;
        }
    }
    // It must contribute something (two plain dates for the same day are merged too).
    t.value.time.is_some() || t.value.date.is_some()
}

fn merge(g: &mut Group, t: &Token) {
    g.end = t.end;
    g.token_count += 1;
    if g.date.is_none() {
        g.date = t.value.date;
    }
    if let Some(tt) = &t.value.time {
        g.has_time = true;
        g.time.hour = g.time.hour.or(tt.hour);
        g.time.minute = g.time.minute.or(tt.minute);
        g.time.meridiem = g.time.meridiem.or(tt.meridiem);
        g.time.daypart = g.time.daypart.or(tt.daypart);
        g.time.midnight = g.time.midnight || tt.midnight;
    }
}

fn group_tokens(tokens: &[Token], ctx: &Ctx<'_>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for t in tokens {
        match groups.last_mut() {
            Some(last) if can_merge(last, t, ctx) => merge(last, t),
            _ => groups.push(new_group(t)),
        }
    }
    groups
}

/// The end of the text or punctuation right after a bare hour ("o 9.", "o 9)").
fn punctuation_or_end_after(s: &str, pos: usize) -> bool {
    match s[pos..]
        .trim_start_matches(char::is_whitespace)
        .chars()
        .next()
    {
        None => true,
        Some(c) => ",.;:!?)]}\"'”’»–—-".contains(c),
    }
}

/// Whether a single weak token is acceptable in its context (constant work per token).
fn weak_token_ok(g: &Group, ctx: &Ctx<'_>) -> bool {
    // The whole input apart from punctuation and whitespace ("pt", "  sob. ").
    if ctx.first_content >= g.start && ctx.content_end <= g.end {
        return true;
    }
    if g.weak == Weakness::Alone {
        return false;
    }
    let s = ctx.text();
    if punctuation_or_end_after(s, g.end) {
        return true;
    }
    let after = &s[g.end..];
    let word_start = g.end + (after.len() - after.trim_start_matches(char::is_whitespace).len());
    if word_start == g.end {
        return false;
    }
    let word_len: usize = s[word_start..]
        .chars()
        .take_while(|&c| is_letter(c))
        .map(char::len_utf8)
        .sum();
    if word_len == 0 {
        return false;
    }
    let word = &s[word_start..word_start + word_len];
    let follows = if g.weak == Weakness::Ordinal {
        is_ordinal_follower(word)
    } else {
        is_hour_follower(word)
    };
    if follows {
        return true;
    }
    // A Polish infinitive verb ("o 18 zadzwonić") — checked on the original text (ć vs c).
    nfc(&to_lower(
        ctx.original_slice(word_start, word_start + word_len),
    ))
    .ends_with('ć')
}

fn group_valid(g: &Group, ctx: &Ctx<'_>) -> bool {
    g.token_count > 1 || g.weak == Weakness::None || weak_token_ok(g, ctx)
}

/// Midnight words and small hours (00:00–05:59) said with "w nocy"/"at night"/"tonight"/
/// "wieczorem" belong to the night after a named day.
fn night_after(spec: &TimeSpec, time: Time) -> bool {
    spec.midnight
        || (matches!(spec.daypart, Some(Daypart::Night | Daypart::Evening))
            && time < Time::constant(6, 0, 0, 0))
}

fn finalize(g: &Group, ctx: &Ctx<'_>) -> Option<DateSpec> {
    if g.exact.is_some() {
        return g.exact;
    }
    let time = if g.has_time {
        Some(resolve_time(&g.time)?)
    } else {
        None
    };
    let date = match g.date {
        None => {
            let t = time?;
            if t > ctx.now_minute {
                ctx.today
            } else {
                add_days(ctx.today, 1)?
            }
        }
        // "dziś o północy", "jutro o 2 w nocy": the night that follows the named day.
        Some(d) => match time {
            Some(t) if night_after(&g.time, t) => add_days(d, 1)?,
            _ => d,
        },
    };
    is_supported_date(date).then_some(DateSpec::new(date, time))
}

fn is_non_content(c: char) -> bool {
    c.is_whitespace() || is_punct(c)
}

fn make_context<'a>(
    input: &'a str,
    now: &'a Now,
    week_start: Weekday,
    locale: UiLocale,
) -> Ctx<'a> {
    let folded = fold_key_with_map(input);
    let s = folded.text.as_str();
    let first_content = s.len() - s.trim_start_matches(is_non_content).len();
    let content_end = first_content + s[first_content..].trim_end_matches(is_non_content).len();
    let today = now.date();
    Ctx {
        today,
        now_minute: Time::constant(now.datetime.hour(), now.datetime.minute(), 0, 0),
        now,
        original: input,
        week_start: sanitize_week_start(i64::from(week_start.to_monday_one_offset())),
        locale,
        first_content,
        content_end,
        folded,
    }
}

// =============================================================================================
// Stripping
// =============================================================================================

fn is_strip_separator(c: char) -> bool {
    c.is_whitespace() || matches!(c, ',' | ';' | ':' | '–' | '—' | '-')
}

/// The closing counterpart of an opening bracket or quote.
fn closing_bracket(open: char) -> Option<char> {
    Some(match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '„' | '“' => '”',
        '"' => '"',
        '\'' => '\'',
        '«' => '»',
        '‘' => '’',
        _ => return None,
    })
}

/// Drops a leading run of sentence punctuation and the whitespace after it.
fn drop_leading_sentence_punctuation(s: &str) -> &str {
    let rest = s.trim_start_matches(['.', '!', '?', '…']);
    if rest.len() == s.len() {
        s
    } else {
        rest.trim_start_matches(char::is_whitespace)
    }
}

/// Every run of two or more whitespace characters replaced by one space.
fn collapse_whitespace_runs(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() && chars.peek().is_some_and(|n| n.is_whitespace()) {
            while chars.peek().is_some_and(|n| n.is_whitespace()) {
                chars.next();
            }
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

// =============================================================================================
// The public API
// =============================================================================================

/// All date and time phrases in `text`, left to right (for highlighting while typing). The same
/// rules as [`parse_natural_date`].
pub fn find_natural_dates(
    input: &str,
    now: &Now,
    week_start: Weekday,
    locale: UiLocale,
) -> Vec<NaturalDate> {
    if input.is_empty() || !is_supported_date(now.date()) {
        return Vec::new();
    }
    let ctx = make_context(input, now, week_start, locale);
    let groups = group_tokens(&collect_tokens(&ctx), &ctx);
    groups
        .iter()
        .filter(|g| group_valid(g, &ctx))
        .filter_map(|g| {
            let spec = finalize(g, &ctx)?;
            let (a, b) = (
                ctx.folded.to_original(g.start),
                ctx.folded.to_original(g.end),
            );
            Some(NaturalDate {
                spec,
                start: a,
                length: b - a,
            })
        })
        .collect()
}

/// The first date or time phrase anywhere in `text`, resolved relative to `now`: "Zadzwoń do mamy
/// jutro o 18" → 2026-10-15 18:00 over "jutro o 18".
///
/// `now`'s date is "today" and its wall-clock time decides whether a bare time ("o 9") is today
/// or tomorrow. Relative times ("za 3 godziny", "in 30 minutes") add elapsed time in `now`'s
/// zone ([`Now::add_seconds`], as `QDateTime::addSecs`); everything else is calendar arithmetic
/// on the local date. Seconds are dropped.
///
/// Understood (case- and diacritic-insensitive): day words (dziś, jutro, pojutrze, wczoraj, "do
/// jutra"; today, tomorrow; heute, morgen, übermorgen), weekdays with modifiers ("w przyszły
/// piątek", "next friday", "nächsten Freitag"), offsets ("za 2 dni", "in 2 weeks", "vor 3
/// Tagen"), periods ("w przyszłym tygodniu", "end of next month", "am Wochenende"), explicit
/// dates ("15 października", "15.10.2026", "2026-10-15", "Oct 15", "the 15th", "15-go"), times
/// ("o 9:30", "6pm", "um halb 8", "rano", "noon") and their combinations ("jutro o 7:30",
/// "15.10.2026 18:30"). Nothing inside words, URLs, e-mail addresses, links, code, tags,
/// canonical tokens, 🔁 rules or property lines; weak tokens ("o 9", "pt", "the 2nd") only in a
/// clear context. See docs/SYNTAX.md §8.
///
/// `week_start` decides "next week"; `locale` the order of "10/11" (English: October 11) and the
/// languages read ([`crate::vocabulary::parser_langs`]). None when nothing is found or the result
/// would lie outside years 1–9999.
pub fn parse_natural_date(
    input: &str,
    now: &Now,
    week_start: Weekday,
    locale: UiLocale,
) -> Option<NaturalDate> {
    find_natural_dates(input, now, week_start, locale)
        .into_iter()
        .next()
}

/// `text` without a recognised phrase, whitespace and dangling separators tidied: "Zadzwoń do
/// mamy jutro o 18" → "Zadzwoń do mamy", "Zadzwoń, jutro o 18, do mamy" → "Zadzwoń do mamy",
/// "Zadzwoń jutro." → "Zadzwoń.". Brackets or quotes that only wrapped the phrase go too:
/// "Kupić mleko (jutro)" → "Kupić mleko".
pub fn strip_natural_date(input: &str, found: &NaturalDate) -> String {
    let floor = |mut i: usize| {
        i = i.min(input.len());
        while !input.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let start = floor(found.start);
    let end = floor(found.end().max(start));
    let back = |i: usize| input[..i].trim_end_matches(is_strip_separator).len();
    let forward = |i: usize| input.len() - input[i..].trim_start_matches(is_strip_separator).len();
    let mut cut = back(start);
    let mut resume = forward(end);
    if cut > 0
        && resume < input.len()
        && let Some(open) = input[..cut].chars().next_back()
        && let Some(close) = closing_bracket(open)
        && input[resume..].starts_with(close)
    {
        cut = back(cut - open.len_utf8());
        resume = forward(resume + close.len_utf8());
    }
    let before = &input[..cut];
    let after = &input[resume..];
    if before.is_empty() {
        return drop_leading_sentence_punctuation(after).trim().to_string();
    }
    if after.is_empty() {
        return before.trim().to_string();
    }
    // No space before closing punctuation or after an opening bracket ("Kupić (2 l)").
    let glueless = after.starts_with(['.', '!', '?', '…', ')', ']', '}', '”', '»', '’'])
        || before.ends_with(['(', '[', '{', '„', '“', '«', '‘']);
    let joined = format!("{before}{}{after}", if glueless { "" } else { " " });
    collapse_whitespace_runs(&joined).trim().to_string()
}
