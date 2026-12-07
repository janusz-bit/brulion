//! Date & recurrence helpers for the UI (`src/app/ui/dateshelper.{h,cpp}`): natural-language
//! parsing, human/short/long formatting, recurrence rules and next occurrences, localised names,
//! 42-cell month grids, date/time arithmetic, and lenient 24-hour time normalisation.
//!
//! No Qt, no `QTimer`, no direct system-clock reads (R7): the host supplies `now` (via
//! [`DatesHelper::set_now`] or [`DatesHelper::with_clock`]) or pins a fixed timestamp via
//! [`DatesHelper::set_fixed_now`]. Byte offsets in [`NaturalDateResult`] follow R5.

use std::cmp::Ordering;
use std::fmt;

use brulion_dates::{
    Date, DateSpec, Freq, NameForm, Now, RecurrenceRule, Time, TimeZone, UiLocale, add_days,
    add_months, canonical_recurrence, clock_time, compare_optional_date_specs, day_of_week,
    days_to, format_date_with_weekday, format_human, format_recurrence, iso_date, long_date,
    make_date, make_time, month_name, next_occurrence, normalize_rule, parse_date_spec,
    parse_iso_date, parse_natural_date, parse_recurrence, qt_locale_name, relative_day_word,
    sanitize_week_start, start_of_week, ui_language, ui_locale_or, weekday_name,
};
use jiff::civil::DateTime;

/// Events emitted by [`DatesHelper`] when its properties change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatesEvent {
    LocaleChanged,
    WeekStartChanged,
    TodayChanged,
}

/// Result of [`DatesHelper::parse_natural`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NaturalDateResult {
    pub date: String,
    pub time: String,
    pub has_time: bool,
    pub spec: String,
    pub display: String,
    pub human: String,
    pub relative: bool,
    pub relative_word: String,
    pub matched: String,
    /// UTF-8 byte start offset in the input text (R5).
    pub start: usize,
    /// UTF-8 byte length in the input text (R5).
    pub length: usize,
}

/// Serializable/UI form of a recurrence rule (`formatRule` / `makeRule`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleSpec {
    /// `"day"` | `"week"` | `"month"` | `"year"`.
    pub freq: String,
    pub interval: i64,
    /// 1 = Monday … 7 = Sunday.
    pub weekdays: Vec<i64>,
    /// Day of month (`0` = none).
    pub month_day: i64,
    pub last_day_of_month: bool,
    pub weekdays_only: bool,
    pub when_done: bool,
}

impl Default for RuleSpec {
    fn default() -> Self {
        Self {
            freq: String::new(),
            interval: 1,
            weekdays: Vec::new(),
            month_day: 0,
            last_day_of_month: false,
            weekdays_only: false,
            when_done: false,
        }
    }
}

/// Result of [`DatesHelper::parse_rule`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRuleResult {
    pub rule: RuleSpec,
    pub canonical: String,
    pub label: String,
}

/// One cell of a 42-cell month grid ([`DatesHelper::month_grid`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthCell {
    pub date: String,
    pub day: i32,
    pub in_month: bool,
    pub is_today: bool,
    pub is_weekend: bool,
    /// 1 = Monday … 7 = Sunday.
    pub day_of_week: i32,
}

/// Result of [`DatesHelper::split_spec`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpecParts {
    pub ok: bool,
    pub date: String,
    pub time: String,
}

fn freq_name(f: Freq) -> &'static str {
    match f {
        Freq::Day => "day",
        Freq::Week => "week",
        Freq::Month => "month",
        Freq::Year => "year",
    }
}

fn parse_freq(name: &str) -> Option<Freq> {
    match name {
        "day" => Some(Freq::Day),
        "week" => Some(Freq::Week),
        "month" => Some(Freq::Month),
        "year" => Some(Freq::Year),
        _ => None,
    }
}

fn rule_from_spec(spec: &RuleSpec) -> Option<RecurrenceRule> {
    let freq = parse_freq(&spec.freq)?;
    let rule = RecurrenceRule {
        freq,
        interval: spec.interval,
        weekdays: spec.weekdays.clone(),
        month_day: (spec.month_day > 0).then_some(spec.month_day),
        last_day_of_month: spec.last_day_of_month,
        weekdays_only: spec.weekdays_only,
        when_done: spec.when_done,
    };
    Some(normalize_rule(&rule))
}

fn rule_to_spec(rule: &RecurrenceRule) -> RuleSpec {
    RuleSpec {
        freq: freq_name(rule.freq).to_string(),
        interval: rule.interval,
        weekdays: rule.weekdays.clone(),
        month_day: rule.month_day.unwrap_or(0),
        last_day_of_month: rule.last_day_of_month,
        weekdays_only: rule.weekdays_only,
        when_done: rule.when_done,
    }
}

fn format_date_time(dt: DateTime) -> String {
    format!(
        "{} {:02}:{:02}",
        iso_date(dt.date()),
        dt.hour(),
        dt.minute()
    )
}

fn spec_to_datetime(spec: &DateSpec) -> DateTime {
    spec.date
        .to_datetime(spec.time.unwrap_or_else(|| Time::constant(0, 0, 0, 0)))
}

fn parse_date_trimmed(text: &str) -> Option<Date> {
    parse_iso_date(text.trim())
}

/// Milliseconds until the next local midnight + 1 s, clamped to `1 s ..= 1 h`
/// (`DatesHelper::scheduleMidnight()`).
pub fn midnight_delay_ms(now: DateTime) -> u64 {
    let secs =
        i64::from(now.hour()) * 3600 + i64::from(now.minute()) * 60 + i64::from(now.second());
    let ms = secs * 1000 + i64::from(now.subsec_nanosecond() / 1_000_000);
    let until = 86_401_000 - ms;
    until.clamp(1_000, 3_600_000) as u64
}

/// Lenient 24-hour time normalisation: `"9"` → `"09:00"`, `"9:30"` → `"09:30"`,
/// `"18.30"` → `"18:30"`, `"930"` → `"09:30"`, `"1845"` → `"18:45"`, `""` when invalid.
pub fn normalize_time(text: &str) -> String {
    let t = text.trim();
    if t.is_empty() || !t.is_ascii() {
        return String::new();
    }
    let parse_u = |s: &str| -> Option<i64> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<i64>().ok()
    };
    let (h, m) = if let Some((left, right)) = t.split_once([':', '.']) {
        if !(1..=2).contains(&left.len()) || right.len() != 2 {
            return String::new();
        }
        match (parse_u(left), parse_u(right)) {
            (Some(h), Some(m)) => (h, m),
            _ => return String::new(),
        }
    } else {
        match t.len() {
            1 | 2 => match parse_u(t) {
                Some(h) => (h, 0),
                None => return String::new(),
            },
            3 => match (parse_u(&t[..1]), parse_u(&t[1..])) {
                (Some(h), Some(m)) => (h, m),
                _ => return String::new(),
            },
            4 => match (parse_u(&t[..2]), parse_u(&t[2..])) {
                (Some(h), Some(m)) => (h, m),
                _ => return String::new(),
            },
            _ => return String::new(),
        }
    };
    make_time(h, m).map_or_else(String::new, clock_time)
}

/// UI date, recurrence, and calendar helper (`src/app/ui/dateshelper.{h,cpp}`).
pub struct DatesHelper {
    locale: String,
    week_start: i32,
    fixed_now: Option<DateTime>,
    now: Now,
    clock: Option<Box<dyn Fn() -> Now>>,
    events: Vec<DatesEvent>,
}

impl fmt::Debug for DatesHelper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DatesHelper")
            .field("locale", &self.locale)
            .field("week_start", &self.week_start)
            .field("fixed_now", &self.fixed_now)
            .field("now", &self.now)
            .field("has_clock", &self.clock.is_some())
            .finish()
    }
}

impl Default for DatesHelper {
    fn default() -> Self {
        Self::new()
    }
}

impl DatesHelper {
    /// New helper with default `"en"` locale, Monday week start (`1`), and UTC midnight 2026-01-01
    /// fallback clock (call [`Self::set_now`], [`Self::with_clock`], or [`Self::set_fixed_now`]).
    pub fn new() -> Self {
        Self {
            locale: "en".to_string(),
            week_start: 1,
            fixed_now: None,
            now: Now::floating(Date::constant(2026, 1, 1).to_datetime(Time::constant(0, 0, 0, 0))),
            clock: None,
            events: Vec::new(),
        }
    }

    /// Construct with a host-supplied clock closure (R7).
    pub fn with_clock(clock: impl Fn() -> Now + 'static) -> Self {
        let mut this = Self::new();
        this.now = clock();
        this.clock = Some(Box::new(clock));
        this
    }

    pub fn take_events(&mut self) -> Vec<DatesEvent> {
        std::mem::take(&mut self.events)
    }

    /// Set the current host wall-clock moment (used when `fixed_now` is empty and no clock
    /// closure is installed).
    pub fn set_now(&mut self, now: Now) {
        let old_day = self.current_now().date();
        self.now = now;
        if self.fixed_now.is_none() && self.current_now().date() != old_day {
            self.events.push(DatesEvent::TodayChanged);
        }
    }

    /// Called by the host when its midnight timer fires.
    pub fn fire_midnight(&mut self) {
        self.events.push(DatesEvent::TodayChanged);
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    pub fn qt_locale(&self) -> &'static str {
        qt_locale_name(ui_locale_or(&self.locale))
    }

    pub fn set_locale(&mut self, locale: &str) {
        let normalized = ui_language(locale);
        if normalized == self.locale {
            return;
        }
        self.locale = normalized.to_string();
        self.events.push(DatesEvent::LocaleChanged);
    }

    pub fn week_start(&self) -> i32 {
        self.week_start
    }

    pub fn set_week_start(&mut self, week_start: i32) {
        let day = i32::from(sanitize_week_start(i64::from(week_start)).to_monday_one_offset());
        if day == self.week_start {
            return;
        }
        self.week_start = day;
        self.events.push(DatesEvent::WeekStartChanged);
    }

    pub fn today(&self) -> String {
        iso_date(self.current_now().date())
    }

    pub fn fixed_now(&self) -> String {
        self.fixed_now.map_or_else(String::new, format_date_time)
    }

    pub fn set_fixed_now(&mut self, now: &str) {
        let parsed = parse_date_spec(now).map(|s| spec_to_datetime(&s));
        if parsed == self.fixed_now {
            return;
        }
        self.fixed_now = parsed;
        self.events.push(DatesEvent::TodayChanged);
    }

    pub fn now(&self) -> String {
        format_date_time(self.current_now().datetime)
    }

    fn current_now(&self) -> Now {
        let base = match &self.clock {
            Some(c) => c(),
            None => self.now.clone(),
        };
        match self.fixed_now {
            Some(dt) => Now::new(dt, base.time_zone),
            None => base,
        }
    }

    fn locale_of(&self, locale: &str) -> UiLocale {
        ui_locale_or(if locale.is_empty() {
            &self.locale
        } else {
            locale
        })
    }

    /// First date/time phrase in `text`.
    pub fn parse_natural(&self, text: &str) -> Option<NaturalDateResult> {
        let now = self.current_now();
        let locale = self.locale_of("");
        let ws = sanitize_week_start(i64::from(self.week_start));
        let found = parse_natural_date(text, &now, ws, locale)?;
        let spec = found.spec;
        let spec_text = spec.to_string();
        let days = days_to(now.date(), spec.date);
        let relative_word = relative_day_word(days, locale);
        Some(NaturalDateResult {
            date: iso_date(spec.date),
            time: spec.time.map_or_else(String::new, clock_time),
            has_time: spec.has_time(),
            display: self.format_short(&spec_text),
            human: format_human(&spec, locale, Some(now.date())),
            spec: spec_text,
            relative: !relative_word.is_empty(),
            relative_word: relative_word.to_string(),
            matched: text[found.start..found.end()].to_string(),
            start: found.start,
            length: found.length,
        })
    }

    /// `"today 09:00"`, `"Fri, Oct 17"`, `"Oct 17, 2027"` (Polish `"dziś 09:00"`, `"pt 17 paź"`).
    pub fn format_human(&self, spec: &str) -> String {
        let Some(parsed) = parse_date_spec(spec) else {
            return String::new();
        };
        format_human(&parsed, self.locale_of(""), Some(self.current_now().date()))
    }

    /// Always with weekday, no relative words: `"czw, 15 paź 09:00"` / `"Thu, Oct 15 09:00"`.
    pub fn format_short(&self, spec: &str) -> String {
        let Some(parsed) = parse_date_spec(spec) else {
            return String::new();
        };
        let mut out = format_date_with_weekday(
            parsed.date,
            self.locale_of(""),
            i32::from(self.current_now().date().year()),
        );
        if let Some(t) = parsed.time {
            out.push(' ');
            out.push_str(&clock_time(t));
        }
        out
    }

    /// Full sentence form: `"czwartek, 15 października 2026"` / `"Thursday, October 15, 2026"`.
    pub fn format_long(&self, date: &str) -> String {
        let Some(d) = parse_date_trimmed(date) else {
            return String::new();
        };
        long_date(d, self.locale_of(""))
    }

    /// `"październik 2026"` / `"October 2026"` (nominative month, for calendar headers).
    pub fn month_title(&self, year: i32, month: i32) -> String {
        if !(1..=12).contains(&month) {
            return String::new();
        }
        format!(
            "{} {year}",
            month_name(i64::from(month), self.locale_of(""), NameForm::Nominative)
        )
    }

    /// Rule object → text in `locale` (`""` = current locale). Empty when invalid.
    pub fn format_rule(&self, rule: &RuleSpec, locale: &str) -> String {
        let Some(parsed) = rule_from_spec(rule) else {
            return String::new();
        };
        format_recurrence(&parsed, self.locale_of(locale))
    }

    /// Any supported phrasing → label in the current UI locale.
    pub fn rule_label(&self, text: &str) -> String {
        parse_recurrence(text)
            .map_or_else(String::new, |r| format_recurrence(&r, self.locale_of("")))
    }

    /// Any supported phrasing → canonical English.
    pub fn canonical_rule(&self, text: &str) -> String {
        canonical_recurrence(text)
    }

    /// Parse rule text into its structured fields plus canonical English and UI label.
    pub fn parse_rule(&self, text: &str) -> Option<ParsedRuleResult> {
        let parsed = parse_recurrence(text)?;
        Some(ParsedRuleResult {
            rule: rule_to_spec(&parsed),
            canonical: format_recurrence(&parsed, UiLocale::English),
            label: format_recurrence(&parsed, self.locale_of("")),
        })
    }

    /// Next `count` (clamped to `0..=50`) occurrences of a rule parsed from text, strictly after
    /// `from_spec`.
    pub fn next_occurrences_text(
        &self,
        rule_text: &str,
        from_spec: &str,
        count: usize,
    ) -> Vec<String> {
        let Some(parsed) = parse_recurrence(rule_text) else {
            return Vec::new();
        };
        self.next_occurrences_parsed(&parsed, from_spec, count)
    }

    /// Next `count` (clamped to `0..=50`) occurrences of a [`RuleSpec`], strictly after
    /// `from_spec`.
    pub fn next_occurrences_rule(
        &self,
        rule: &RuleSpec,
        from_spec: &str,
        count: usize,
    ) -> Vec<String> {
        let Some(parsed) = rule_from_spec(rule) else {
            return Vec::new();
        };
        self.next_occurrences_parsed(&parsed, from_spec, count)
    }

    fn next_occurrences_parsed(
        &self,
        rule: &RecurrenceRule,
        from_spec: &str,
        count: usize,
    ) -> Vec<String> {
        let Some(mut cursor) = parse_date_spec(from_spec) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for _ in 0..count.min(50) {
            let Some(next) = next_occurrence(rule, &cursor, None) else {
                break;
            };
            out.push(next.to_string());
            cursor = next;
        }
        out
    }

    /// Weekday names, index 0 = Monday. `form`: `"short"`, `"narrow"`, `"full"`.
    pub fn weekday_names(&self, form: &str, locale: &str) -> Vec<String> {
        let loc = self.locale_of(locale);
        let narrow = form == "narrow";
        let name_form = if narrow || form == "full" {
            NameForm::Nominative
        } else {
            NameForm::Short
        };
        (1..=7)
            .map(|d| {
                let name = weekday_name(d, loc, name_form);
                if narrow {
                    name.chars()
                        .next()
                        .map_or_else(String::new, |c| c.to_uppercase().to_string())
                } else {
                    name.to_string()
                }
            })
            .collect()
    }

    /// Month names, index 0 = January. `form`: `"full"` (nominative), `"genitive"`, `"short"`.
    pub fn month_names(&self, form: &str, locale: &str) -> Vec<String> {
        let loc = self.locale_of(locale);
        let name_form = match form {
            "short" => NameForm::Short,
            "genitive" => NameForm::Genitive,
            _ => NameForm::Nominative,
        };
        (1..=12)
            .map(|m| month_name(m, loc, name_form).to_string())
            .collect()
    }

    /// 42 cells (6 weeks) for a month view starting on `week_start` (`0` = the helper's property).
    pub fn month_grid(&self, year: i32, month: i32, week_start: i32) -> Vec<MonthCell> {
        let Some(first) = make_date(i64::from(year), i64::from(month), 1) else {
            return Vec::new();
        };
        let start_day = if week_start > 0 {
            sanitize_week_start(i64::from(week_start))
        } else {
            sanitize_week_start(i64::from(self.week_start))
        };
        let Some(mut d) = start_of_week(first, start_day) else {
            return Vec::new();
        };
        let today = self.current_now().date();
        let mut cells = Vec::with_capacity(42);
        for _ in 0..42 {
            let dow = day_of_week(d);
            cells.push(MonthCell {
                date: iso_date(d),
                day: i32::from(d.day()),
                in_month: i32::from(d.month()) == month,
                is_today: d == today,
                is_weekend: dow >= 6,
                day_of_week: dow,
            });
            let Some(next) = add_days(d, 1) else {
                break;
            };
            d = next;
        }
        cells
    }

    pub fn add_days(&self, date: &str, days: i64) -> String {
        parse_date_trimmed(date)
            .and_then(|d| add_days(d, days))
            .map_or_else(String::new, iso_date)
    }

    pub fn add_months(&self, date: &str, months: i64) -> String {
        parse_date_trimmed(date)
            .and_then(|d| add_months(d, months))
            .map_or_else(String::new, iso_date)
    }

    pub fn add_minutes(&self, spec: &str, minutes: i64) -> String {
        let Some(parsed) = parse_date_spec(spec) else {
            return String::new();
        };
        let base = Now::new(spec_to_datetime(&parsed), self.current_now().time_zone);
        base.add_seconds(minutes.saturating_mul(60))
            .map_or_else(String::new, format_date_time)
    }

    /// 1 = Monday … 7 = Sunday; `0` when invalid.
    pub fn day_of_week(&self, date: &str) -> i32 {
        parse_date_trimmed(date).map_or(0, day_of_week)
    }

    /// ISO week number (1–53); `0` when invalid.
    pub fn iso_week(&self, date: &str) -> i32 {
        parse_date_trimmed(date).map_or(0, |d| i32::from(d.iso_week_date().week()))
    }

    pub fn start_of_week(&self, date: &str) -> String {
        let ws = sanitize_week_start(i64::from(self.week_start));
        parse_date_trimmed(date)
            .and_then(|d| start_of_week(d, ws))
            .map_or_else(String::new, iso_date)
    }

    pub fn is_valid_date(&self, date: &str) -> bool {
        parse_date_trimmed(date).is_some()
    }

    pub fn normalize_time(&self, text: &str) -> String {
        normalize_time(text)
    }

    pub fn split_spec(&self, spec: &str) -> SpecParts {
        match parse_date_spec(spec) {
            Some(parsed) => SpecParts {
                ok: true,
                date: iso_date(parsed.date),
                time: parsed.time.map_or_else(String::new, clock_time),
            },
            None => SpecParts::default(),
        }
    }

    /// Chronological compare of two specs (`-1`, `0`, `1`).
    pub fn compare(&self, a: &str, b: &str) -> i32 {
        let pa = parse_date_spec(a);
        let pb = parse_date_spec(b);
        match compare_optional_date_specs(pa.as_ref(), pb.as_ref()) {
            Ordering::Less => -1,
            Ordering::Equal => 0,
            Ordering::Greater => 1,
        }
    }

    pub fn spec_date(&self, spec: &str) -> String {
        parse_date_spec(spec).map_or_else(String::new, |p| iso_date(p.date))
    }

    pub fn spec_time(&self, spec: &str) -> String {
        parse_date_spec(spec)
            .and_then(|p| p.time)
            .map_or_else(String::new, clock_time)
    }

    /// `"none"`, `"daily"`, `"weekdays"`, `"weekly"`, `"monthly"`, `"yearly"`, or `"custom"`.
    pub fn repeat_kind(&self, text: &str) -> &'static str {
        if text.is_empty() {
            return "none";
        }
        let Some(r) = parse_recurrence(text) else {
            return "none";
        };
        if r.interval == 1 && !r.when_done && r.month_day.unwrap_or(0) == 0 && !r.last_day_of_month
        {
            match r.freq {
                Freq::Day => return if r.weekdays_only { "weekdays" } else { "daily" },
                Freq::Week if !r.weekdays_only => return "weekly",
                Freq::Month => return "monthly",
                Freq::Year => return "yearly",
                _ => {}
            }
        }
        "custom"
    }

    pub fn rule_freq(&self, text: &str) -> &'static str {
        parse_recurrence(text).map_or("", |r| freq_name(r.freq))
    }

    pub fn rule_interval(&self, text: &str) -> i64 {
        parse_recurrence(text).map_or(0, |r| r.interval)
    }

    pub fn rule_weekdays(&self, text: &str) -> Vec<i64> {
        parse_recurrence(text).map_or_else(Vec::new, |r| r.weekdays)
    }

    pub fn make_rule(
        &self,
        freq: &str,
        interval: i64,
        weekdays: Vec<i64>,
        weekdays_only: bool,
    ) -> RuleSpec {
        RuleSpec {
            freq: freq.to_string(),
            interval,
            weekdays,
            month_day: 0,
            last_day_of_month: false,
            weekdays_only,
            when_done: false,
        }
    }

    /// `weekday_names(form, locale)` rotated to start at `week_start` (1 = Monday … 7 = Sunday).
    pub fn weekday_names_from(&self, week_start: i32, form: &str, locale: &str) -> Vec<String> {
        let mut names = self.weekday_names(form, locale);
        let first = ((week_start.rem_euclid(7) + 6) % 7) as usize;
        names.rotate_left(first);
        names
    }

    /// `days` with `day` added, or removed when present (unless it is the only one), ascending.
    pub fn toggled_weekday(&self, days: &[i64], day: i64) -> Vec<i64> {
        let mut out = days.to_vec();
        if let Some(pos) = out.iter().position(|&d| d == day) {
            if out.len() > 1 {
                out.remove(pos);
            }
        } else {
            out.push(day);
        }
        out.sort_unstable();
        out
    }

    /// Construct a [`Now`] in `zone` for convenience.
    pub fn floating_now(date: Date, time: Time) -> Now {
        Now::new(date.to_datetime(time), TimeZone::UTC)
    }
}
