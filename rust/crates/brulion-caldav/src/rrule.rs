//! Recurrence rules of iCalendar (RFC 5545 §3.3.10) in full: every FREQ, INTERVAL, COUNT, UNTIL,
//! BYSECOND … BYSETPOS and WKST, expanded in the series' own wall-clock time — what calendars of
//! other programs send (subscriptions, CalDAV). Brulion's own rules (docs/SYNTAX.md §7) are the
//! subset `brulion_dates::RecurrenceRule` holds; `brulion_io::ical::parse_rrule` maps between the
//! two (`rrule.h`, `rrule.cpp`).

use brulion_dates::{add_days, days_to};
use brulion_qt::string_to_i32;
use brulion_util::unicode::to_upper;
use jiff::civil::{Date, Time};

const WEEKDAY_CODES: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
const MAX_YEAR: i64 = 9999;

/// Seconds since midnight of a time (sub-seconds ignored).
pub(crate) fn secs_of_day(time: Time) -> i64 {
    i64::from(time.hour()) * 3600 + i64::from(time.minute()) * 60 + i64::from(time.second())
}

/// The time of `secs` since midnight (0 … 86399).
pub(crate) fn time_of_secs(secs: i64) -> Time {
    let secs = secs.rem_euclid(86_400);
    Time::new(
        (secs / 3600) as i8,
        (secs / 60 % 60) as i8,
        (secs % 60) as i8,
        0,
    )
    .expect("seconds of a day make a time")
}

/// A date and a wall-clock time without a zone (the series' own clock). All-day values have
/// 00:00. Ordered by date, then time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NaiveDateTime {
    pub date: Date,
    pub time: Time,
}

impl NaiveDateTime {
    pub fn new(date: Date, time: Time) -> Self {
        NaiveDateTime { date, time }
    }

    /// The date at 00:00.
    pub fn midnight(date: Date) -> Self {
        NaiveDateTime {
            date,
            time: Time::midnight(),
        }
    }

    /// `seconds` later (or earlier), across midnights; `None` beyond the years jiff holds.
    pub fn add_secs(&self, seconds: i64) -> Option<NaiveDateTime> {
        let total = secs_of_day(self.time).checked_add(seconds)?;
        let days = total.div_euclid(86_400);
        let date = add_days(self.date, days)?;
        Some(NaiveDateTime {
            date,
            time: time_of_secs(total),
        })
    }

    /// Seconds from `self` to `other`.
    pub fn secs_to(&self, other: &NaiveDateTime) -> i64 {
        days_to(self.date, other.date) * 86_400 + secs_of_day(other.time) - secs_of_day(self.time)
    }
}

/// Milliseconds since 1970-01-01 00:00 of a wall-clock time read as UTC.
pub(crate) fn naive_utc_ms(t: &NaiveDateTime) -> i64 {
    let days = days_from_civil(
        i64::from(t.date.year()),
        i64::from(t.date.month()),
        i64::from(t.date.day()),
    );
    (days * 86_400 + secs_of_day(t.time)) * 1000 + i64::from(t.time.subsec_nanosecond() / 1_000_000)
}

/// The wall-clock time of milliseconds since the epoch read as UTC (clamped to jiff's years).
pub(crate) fn naive_from_utc_ms(ms: i64) -> NaiveDateTime {
    let days = ms.div_euclid(86_400_000);
    let secs = ms.rem_euclid(86_400_000) / 1000;
    let date = date_of_days(days).unwrap_or(if days < 0 { Date::MIN } else { Date::MAX });
    NaiveDateTime {
        date,
        time: time_of_secs(secs),
    }
}

/// How often a rule repeats; ordered from the finest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Freq {
    Secondly,
    Minutely,
    Hourly,
    #[default]
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

const FREQ_NAMES: [&str; 7] = [
    "SECONDLY", "MINUTELY", "HOURLY", "DAILY", "WEEKLY", "MONTHLY", "YEARLY",
];

/// A BYDAY entry: weekday 1 (Monday) … 7 (Sunday), `ordinal` 0 = every one, else the n-th
/// (negative: from the end) of the month or the year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WeekdayNum {
    pub ordinal: i32,
    pub weekday: i32,
}

/// UNTIL as written: a date (all-day series), a UTC time or a local one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Until {
    pub date: Date,
    pub time: Option<Time>,
    pub utc: bool,
}

/// A full RRULE.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RRule {
    pub freq: Freq,
    pub interval: i32,
    pub count: Option<i32>,
    pub until: Option<Until>,
    pub by_second: Vec<i32>,
    pub by_minute: Vec<i32>,
    pub by_hour: Vec<i32>,
    pub by_day: Vec<WeekdayNum>,
    pub by_month_day: Vec<i32>,
    pub by_year_day: Vec<i32>,
    pub by_week_no: Vec<i32>,
    pub by_month: Vec<i32>,
    pub by_set_pos: Vec<i32>,
    /// WKST, 1 = Monday.
    pub week_start: i32,
}

impl Default for RRule {
    fn default() -> Self {
        RRule {
            freq: Freq::Daily,
            interval: 1,
            count: None,
            until: None,
            by_second: Vec::new(),
            by_minute: Vec::new(),
            by_hour: Vec::new(),
            by_day: Vec::new(),
            by_month_day: Vec::new(),
            by_year_day: Vec::new(),
            by_week_no: Vec::new(),
            by_month: Vec::new(),
            by_set_pos: Vec::new(),
            week_start: 1,
        }
    }
}

fn weekday_from_code(code: &str) -> Option<i32> {
    WEEKDAY_CODES
        .iter()
        .position(|c| brulion_qt::eq_ignoring_case(code, c))
        .map(|d| d as i32 + 1)
}

/// A list of integers within [min, max] (0 refused when `no_zero`); duplicates dropped.
fn parse_int_list(value: &str, min: i32, max: i32, no_zero: bool, out: &mut Vec<i32>) -> bool {
    for part in value.split(',').filter(|p| !p.is_empty()) {
        let Some(n) = string_to_i32(part.trim()) else {
            return false;
        };
        if !(min..=max).contains(&n) || (no_zero && n == 0) {
            return false;
        }
        if !out.contains(&n) {
            out.push(n);
        }
    }
    !out.is_empty()
}

fn join_ints(values: &[i32]) -> String {
    values
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Parses the UNTIL value (upper-cased): `Err` for a malformed one.
fn parse_until(value: &str) -> Option<Until> {
    let mut digits: Vec<char> = value.chars().filter(|&c| c != '-' && c != ':').collect();
    let mut utc = digits.last() == Some(&'Z');
    if utc {
        digits.pop();
    }
    let head: String = digits.iter().take(8).collect();
    let date = yyyymmdd(&head)?;
    let mut time = None;
    if digits.len() > 8 {
        if digits[8] != 'T' || digits.len() < 13 {
            return None;
        }
        let part = |from: usize| -> i32 {
            let s: String = digits.iter().skip(from).take(2).collect();
            string_to_i32(&s).unwrap_or(0)
        };
        let (h, m) = (part(9), part(11));
        let s = if digits.len() >= 15 {
            part(13).min(59)
        } else {
            0
        };
        let t = Time::new(
            i8::try_from(h).ok()?,
            i8::try_from(m).ok()?,
            i8::try_from(s).ok()?,
            0,
        )
        .ok()?;
        time = Some(t);
    } else {
        utc = false;
    }
    Some(Until { date, time, utc })
}

/// `QDate::fromString(text, "yyyyMMdd")`: eight digits making a date of year 1 or later.
fn yyyymmdd(text: &str) -> Option<Date> {
    let b = text.as_bytes();
    if b.len() != 8 || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let year: i16 = text[..4].parse().ok()?;
    if year < 1 {
        return None;
    }
    Date::new(year, text[4..6].parse().ok()?, text[6..].parse().ok()?).ok()
}

/// Parse an RRULE value ("FREQ=MONTHLY;BYDAY=-1FR;COUNT=10"). Names are case-insensitive, unknown
/// parts are ignored (X-…), values out of their ranges or a rule without FREQ give `Err` (the
/// reason in English, for logs).
pub fn parse_rrule(value: &str) -> Result<RRule, String> {
    let mut rule = RRule::default();
    let mut have_freq = false;
    for raw_part in value.trim().split(';').filter(|p| !p.is_empty()) {
        let part = raw_part.trim();
        let eq = match part.find('=') {
            Some(eq) if eq > 0 => eq,
            _ => return Err(format!("malformed part {part}")),
        };
        let key = to_upper(part[..eq].trim());
        let v = to_upper(part[eq + 1..].trim());
        match key.as_str() {
            "FREQ" => {
                let Some(at) = FREQ_NAMES.iter().position(|n| *n == v) else {
                    return Err(format!("unknown FREQ {v}"));
                };
                rule.freq = [
                    Freq::Secondly,
                    Freq::Minutely,
                    Freq::Hourly,
                    Freq::Daily,
                    Freq::Weekly,
                    Freq::Monthly,
                    Freq::Yearly,
                ][at];
                have_freq = true;
            }
            "INTERVAL" => match string_to_i32(&v) {
                Some(n) if (1..=1_000_000).contains(&n) => rule.interval = n,
                _ => return Err("bad INTERVAL".to_owned()),
            },
            "COUNT" => match string_to_i32(&v) {
                Some(n) if n >= 1 => rule.count = Some(n),
                _ => return Err("bad COUNT".to_owned()),
            },
            "UNTIL" => match parse_until(&v) {
                Some(until) => rule.until = Some(until),
                None => return Err("bad UNTIL".to_owned()),
            },
            "BYSECOND" => {
                if !parse_int_list(&v, 0, 60, false, &mut rule.by_second) {
                    return Err("bad BYSECOND".to_owned());
                }
            }
            "BYMINUTE" => {
                if !parse_int_list(&v, 0, 59, false, &mut rule.by_minute) {
                    return Err("bad BYMINUTE".to_owned());
                }
            }
            "BYHOUR" => {
                if !parse_int_list(&v, 0, 23, false, &mut rule.by_hour) {
                    return Err("bad BYHOUR".to_owned());
                }
            }
            "BYDAY" => {
                for item in v.split(',').filter(|p| !p.is_empty()) {
                    let t = item.trim();
                    let chars: Vec<char> = t.chars().collect();
                    if chars.len() < 2 {
                        return Err("bad BYDAY".to_owned());
                    }
                    let split = chars.len() - 2;
                    let code: String = chars[split..].iter().collect();
                    let Some(day) = weekday_from_code(&code) else {
                        return Err("bad BYDAY".to_owned());
                    };
                    let mut ordinal = 0;
                    if split > 0 {
                        let head: String = chars[..split].iter().collect();
                        match string_to_i32(&head) {
                            Some(n) if n != 0 && (-53..=53).contains(&n) => ordinal = n,
                            _ => return Err("bad BYDAY".to_owned()),
                        }
                    }
                    let wd = WeekdayNum {
                        ordinal,
                        weekday: day,
                    };
                    if !rule.by_day.contains(&wd) {
                        rule.by_day.push(wd);
                    }
                }
                if rule.by_day.is_empty() {
                    return Err("bad BYDAY".to_owned());
                }
            }
            "BYMONTHDAY" => {
                if !parse_int_list(&v, -31, 31, true, &mut rule.by_month_day) {
                    return Err("bad BYMONTHDAY".to_owned());
                }
            }
            "BYYEARDAY" => {
                if !parse_int_list(&v, -366, 366, true, &mut rule.by_year_day) {
                    return Err("bad BYYEARDAY".to_owned());
                }
            }
            "BYWEEKNO" => {
                if !parse_int_list(&v, -53, 53, true, &mut rule.by_week_no) {
                    return Err("bad BYWEEKNO".to_owned());
                }
            }
            "BYMONTH" => {
                if !parse_int_list(&v, 1, 12, false, &mut rule.by_month) {
                    return Err("bad BYMONTH".to_owned());
                }
            }
            "BYSETPOS" => {
                if !parse_int_list(&v, -366, 366, true, &mut rule.by_set_pos) {
                    return Err("bad BYSETPOS".to_owned());
                }
            }
            "WKST" => match weekday_from_code(&v) {
                Some(day) => rule.week_start = day,
                None => return Err("bad WKST".to_owned()),
            },
            // Anything else (X-NAME, RSCALE, SKIP): ignored.
            _ => {}
        }
    }
    if !have_freq {
        return Err("no FREQ".to_owned());
    }
    Ok(rule)
}

/// The rule as an RRULE value, parts in RFC 5545's order (FREQ first).
pub fn format_rrule(rule: &RRule) -> String {
    let mut parts = vec![format!("FREQ={}", FREQ_NAMES[rule.freq as usize])];
    if let Some(until) = &rule.until {
        let mut text = format!(
            "{:04}{:02}{:02}",
            until.date.year(),
            until.date.month(),
            until.date.day()
        );
        if let Some(time) = until.time {
            text.push_str(&format!(
                "T{:02}{:02}{:02}",
                time.hour(),
                time.minute(),
                time.second()
            ));
            if until.utc {
                text.push('Z');
            }
        }
        parts.push(format!("UNTIL={text}"));
    }
    if let Some(count) = rule.count {
        parts.push(format!("COUNT={count}"));
    }
    if rule.interval > 1 {
        parts.push(format!("INTERVAL={}", rule.interval));
    }
    for (name, list) in [
        ("BYSECOND", &rule.by_second),
        ("BYMINUTE", &rule.by_minute),
        ("BYHOUR", &rule.by_hour),
    ] {
        if !list.is_empty() {
            parts.push(format!("{name}={}", join_ints(list)));
        }
    }
    if !rule.by_day.is_empty() {
        let days: Vec<String> = rule
            .by_day
            .iter()
            .map(|wd| {
                let ordinal = if wd.ordinal != 0 {
                    wd.ordinal.to_string()
                } else {
                    String::new()
                };
                format!("{ordinal}{}", WEEKDAY_CODES[(wd.weekday - 1) as usize])
            })
            .collect();
        parts.push(format!("BYDAY={}", days.join(",")));
    }
    for (name, list) in [
        ("BYMONTHDAY", &rule.by_month_day),
        ("BYYEARDAY", &rule.by_year_day),
        ("BYWEEKNO", &rule.by_week_no),
        ("BYMONTH", &rule.by_month),
        ("BYSETPOS", &rule.by_set_pos),
    ] {
        if !list.is_empty() {
            parts.push(format!("{name}={}", join_ints(list)));
        }
    }
    if rule.week_start != 1 {
        parts.push(format!(
            "WKST={}",
            WEEKDAY_CODES[(rule.week_start - 1) as usize]
        ));
    }
    parts.join(";")
}

/// Bounds of one expansion: a hostile rule ("FREQ=SECONDLY" over a century, a rule no date ever
/// matches) ends within them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpandLimits {
    /// Results per call.
    pub max_occurrences: usize,
    /// Periods (years, months, … of the FREQ) looked at.
    pub max_periods: usize,
    /// Dates and times tried.
    pub max_candidates: usize,
}

impl Default for ExpandLimits {
    fn default() -> Self {
        ExpandLimits {
            max_occurrences: 2000,
            max_periods: 100_000,
            max_candidates: 400_000,
        }
    }
}

/// Days since 1970-01-01 of a civil date of any year (proleptic Gregorian).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Days since 1970-01-01 of a date.
pub(crate) fn epoch_days(date: Date) -> i64 {
    days_from_civil(
        i64::from(date.year()),
        i64::from(date.month()),
        i64::from(date.day()),
    )
}

/// 1 = Monday … 7 = Sunday of a day number.
fn weekday_of_days(days: i64) -> i64 {
    (days + 3).rem_euclid(7) + 1
}

/// The date of a day number (days since 1970-01-01); `None` outside jiff's years.
fn date_of_days(days: i64) -> Option<Date> {
    add_days(Date::new(1970, 1, 1).expect("a date"), days)
}

/// The first day (a day number) of the week holding `date`, weeks starting on `week_start`.
fn week_start_of(date: Date, week_start: i64) -> Option<Date> {
    let dow = i64::from(date.weekday().to_monday_one_offset());
    add_days(date, -((dow - week_start + 7) % 7))
}

/// The first day (a day number) of week 1 of `year` (RFC 5545: the first week with at least four
/// days of the year, weeks starting on `week_start`).
fn first_week_start(year: i64, week_start: i64) -> i64 {
    let jan1 = days_from_civil(year, 1, 1);
    let offset = (weekday_of_days(jan1) - week_start + 7) % 7;
    let start = jan1 - offset;
    if 7 - offset >= 4 { start } else { start + 7 }
}

struct Expander {
    r: RRule,
    dtstart: NaiveDateTime,
    date_only: bool,
}

fn contains(list: &[i32], n: i32) -> bool {
    list.contains(&n)
}

impl Expander {
    fn day_matches(&self, day: Date) -> bool {
        let r = &self.r;
        if !r.by_month.is_empty() && !contains(&r.by_month, i32::from(day.month())) {
            return false;
        }
        if !r.by_year_day.is_empty() {
            let pos = i32::from(day.day_of_year());
            let neg = pos - i32::from(day.days_in_year()) - 1;
            if !contains(&r.by_year_day, pos) && !contains(&r.by_year_day, neg) {
                return false;
            }
        }
        if !r.by_month_day.is_empty() {
            let pos = i32::from(day.day());
            let neg = pos - i32::from(day.days_in_month()) - 1;
            if !contains(&r.by_month_day, pos) && !contains(&r.by_month_day, neg) {
                return false;
            }
        }
        if !r.by_day.is_empty() {
            let ordinals =
                r.freq == Freq::Monthly || (r.freq == Freq::Yearly && r.by_week_no.is_empty());
            let in_month = r.freq == Freq::Monthly || !r.by_month.is_empty();
            let weekday = i32::from(day.weekday().to_monday_one_offset());
            let mut any = false;
            for wd in &r.by_day {
                if wd.weekday != weekday {
                    continue;
                }
                if wd.ordinal == 0 || !ordinals {
                    any = true;
                    break;
                }
                let index = if in_month {
                    i32::from(day.day())
                } else {
                    i32::from(day.day_of_year())
                };
                let length = if in_month {
                    i32::from(day.days_in_month())
                } else {
                    i32::from(day.days_in_year())
                };
                let nth = (index - 1) / 7 + 1;
                let from_end = -((length - index) / 7 + 1);
                if wd.ordinal == nth || wd.ordinal == from_end {
                    any = true;
                    break;
                }
            }
            if !any {
                return false;
            }
        }
        true
    }

    /// The days of the period starting at `start` (its first day), before the filters.
    fn period_days(&self, start: &NaiveDateTime) -> Vec<Date> {
        let r = &self.r;
        let mut days = Vec::new();
        match r.freq {
            Freq::Yearly => {
                let year = i64::from(start.date.year());
                if !r.by_week_no.is_empty() {
                    let week_start = i64::from(r.week_start);
                    let first = first_week_start(year, week_start);
                    let weeks = (first_week_start(year + 1, week_start) - first) / 7;
                    let mut numbers: Vec<i64> = Vec::new();
                    for &n in &r.by_week_no {
                        let n = i64::from(n);
                        let w = if n > 0 { n } else { weeks + n + 1 };
                        if (1..=weeks).contains(&w) && !numbers.contains(&w) {
                            numbers.push(w);
                        }
                    }
                    numbers.sort_unstable();
                    for w in numbers {
                        for d in 0..7 {
                            if let Some(date) = date_of_days(first + 7 * (w - 1) + d) {
                                days.push(date);
                            }
                        }
                    }
                } else if let Ok(jan1) = Date::new(start.date.year(), 1, 1) {
                    let count = i64::from(jan1.days_in_year());
                    days.reserve(count as usize);
                    for d in 0..count {
                        if let Some(date) = add_days(jan1, d) {
                            days.push(date);
                        }
                    }
                }
            }
            Freq::Monthly => {
                if let Ok(first) = Date::new(start.date.year(), start.date.month(), 1) {
                    for d in 0..i64::from(first.days_in_month()) {
                        if let Some(date) = add_days(first, d) {
                            days.push(date);
                        }
                    }
                }
            }
            Freq::Weekly => {
                for d in 0..7 {
                    if let Some(date) = add_days(start.date, d) {
                        days.push(date);
                    }
                }
            }
            _ => days.push(start.date),
        }
        days
    }

    /// The times of a day of the period starting at `start`.
    fn period_times(&self, start: &NaiveDateTime) -> Vec<Time> {
        if self.date_only {
            return vec![Time::midnight()];
        }
        let r = &self.r;
        let pick = |by: &[i32], own: i32, period_level: bool| -> Vec<i32> {
            if period_level {
                if by.is_empty() || by.contains(&own) {
                    vec![own]
                } else {
                    Vec::new()
                }
            } else if by.is_empty() {
                vec![own]
            } else {
                by.to_vec()
            }
        };
        let mut hours = pick(
            &r.by_hour,
            i32::from(start.time.hour()),
            r.freq <= Freq::Hourly,
        );
        let mut minutes = pick(
            &r.by_minute,
            i32::from(start.time.minute()),
            r.freq <= Freq::Minutely,
        );
        let mut seconds = pick(
            &r.by_second,
            i32::from(start.time.second()),
            r.freq <= Freq::Secondly,
        );
        hours.sort_unstable();
        minutes.sort_unstable();
        seconds.sort_unstable();
        let mut out = Vec::new();
        for &h in &hours {
            for &m in &minutes {
                for &s in &seconds {
                    if let Ok(t) = Time::new(h as i8, m as i8, s.min(59) as i8, 0) {
                        out.push(t);
                    }
                }
            }
        }
        out
    }

    /// The start of period `n` (0 = the one holding DTSTART); `None` beyond year 9999.
    fn period_start(&self, n: i64) -> Option<NaiveDateTime> {
        let r = &self.r;
        let step = n * i64::from(r.interval);
        let start = &self.dtstart;
        match r.freq {
            Freq::Yearly => {
                let year = i64::from(start.date.year()) + step;
                if year > MAX_YEAR {
                    return None;
                }
                Date::new(year as i16, 1, 1)
                    .ok()
                    .map(NaiveDateTime::midnight)
            }
            Freq::Monthly => {
                let months =
                    i64::from(start.date.year()) * 12 + i64::from(start.date.month() - 1) + step;
                if months / 12 > MAX_YEAR {
                    return None;
                }
                Date::new((months / 12) as i16, (months % 12) as i8 + 1, 1)
                    .ok()
                    .map(NaiveDateTime::midnight)
            }
            Freq::Weekly => {
                let days = step * 7;
                if days > 3_700_000 {
                    return None;
                }
                let d = add_days(week_start_of(start.date, i64::from(r.week_start))?, days)?;
                (i64::from(d.year()) <= MAX_YEAR).then(|| NaiveDateTime::midnight(d))
            }
            Freq::Daily => {
                if step > 3_700_000 {
                    return None;
                }
                let d = add_days(start.date, step)?;
                (i64::from(d.year()) <= MAX_YEAR).then(|| NaiveDateTime::midnight(d))
            }
            Freq::Hourly | Freq::Minutely | Freq::Secondly => {
                let unit: i64 = match r.freq {
                    Freq::Hourly => 3600,
                    Freq::Minutely => 60,
                    _ => 1,
                };
                if step > 3_700_000i64 * 86_400 / unit {
                    return None;
                }
                let mut base = *start;
                if r.freq == Freq::Hourly {
                    base.time = Time::new(base.time.hour(), 0, 0, 0).ok()?;
                } else if r.freq == Freq::Minutely {
                    base.time = Time::new(base.time.hour(), base.time.minute(), 0, 0).ok()?;
                }
                let s = base.add_secs(step * unit)?;
                (i64::from(s.date.year()) <= MAX_YEAR).then_some(s)
            }
        }
    }

    /// The first period worth looking at for a window starting at `from` (no COUNT).
    fn first_period(&self, from: &NaiveDateTime) -> i64 {
        let r = &self.r;
        let start = &self.dtstart;
        if *from <= *start {
            return 0;
        }
        let units = match r.freq {
            Freq::Yearly => i64::from(from.date.year()) - i64::from(start.date.year()),
            Freq::Monthly => {
                (i64::from(from.date.year()) * 12 + i64::from(from.date.month()))
                    - (i64::from(start.date.year()) * 12 + i64::from(start.date.month()))
            }
            Freq::Weekly => week_start_of(start.date, i64::from(r.week_start))
                .map_or(0, |ws| days_to(ws, from.date) / 7),
            Freq::Daily => days_to(start.date, from.date),
            Freq::Hourly => start.secs_to(from) / 3600,
            Freq::Minutely => start.secs_to(from) / 60,
            Freq::Secondly => start.secs_to(from),
        };
        // One period back: weeks of BYWEEKNO and a long period may reach into the window.
        (units / i64::from(r.interval) - 1).max(0)
    }
}

/// Collects the occurrences of a window (COUNT, UNTIL and the result limit applied).
struct Collector {
    from: NaiveDateTime,
    to: NaiveDateTime,
    until: Option<NaiveDateTime>,
    count: Option<i32>,
    max: usize,
    out: Vec<NaiveDateTime>,
    emitted: i32,
    truncated: bool,
}

impl Collector {
    fn beyond_until(&self, t: &NaiveDateTime) -> bool {
        self.until.as_ref().is_some_and(|u| t > u)
    }

    /// `false`: stop.
    fn take(&mut self, t: NaiveDateTime) -> bool {
        if self.beyond_until(&t) {
            return false;
        }
        self.emitted += 1;
        if t >= self.from && t < self.to {
            if self.out.len() >= self.max {
                self.truncated = true;
                return false;
            }
            self.out.push(t);
        }
        if self.count.is_some_and(|count| self.emitted >= count) {
            return false;
        }
        t < self.to
    }
}

/// The occurrences of a series starting at `dtstart` (its first occurrence, whether or not it
/// matches the rule — RFC 5545: DTSTART always counts) whose start lies in [from, to), in the
/// series' wall clock, sorted. `until` is UNTIL in the same wall clock (the caller converts a UTC
/// one); `date_only`: an all-day series (times are ignored, BYHOUR… too). COUNT counts from
/// `dtstart` whatever the window. Rules without COUNT skip the periods before the window, so the
/// cost follows the window, not the series' age. The second result is set when a limit ended the
/// expansion before the window did.
pub fn expand_rrule(
    rule: &RRule,
    dtstart: &NaiveDateTime,
    date_only: bool,
    from: &NaiveDateTime,
    to: &NaiveDateTime,
    until: Option<&NaiveDateTime>,
    limits: &ExpandLimits,
) -> (Vec<NaiveDateTime>, bool) {
    if from >= to {
        return (Vec::new(), false);
    }
    let mut ex = Expander {
        r: rule.clone(),
        dtstart: *dtstart,
        date_only,
    };
    let r = &mut ex.r;
    r.interval = r.interval.max(1);
    if date_only {
        ex.dtstart.time = Time::midnight();
        r.by_hour.clear();
        r.by_minute.clear();
        r.by_second.clear();
        if r.freq < Freq::Daily {
            r.freq = Freq::Daily; // an hourly all-day series: one a day at most
        }
    }
    // RFC 5545: what the rule leaves open comes from DTSTART.
    if r.by_week_no.is_empty()
        && r.by_year_day.is_empty()
        && r.by_month_day.is_empty()
        && r.by_day.is_empty()
    {
        let d = ex.dtstart.date;
        match r.freq {
            Freq::Yearly => {
                if r.by_month.is_empty() {
                    r.by_month = vec![i32::from(d.month())];
                }
                r.by_month_day = vec![i32::from(d.day())];
            }
            Freq::Monthly => r.by_month_day = vec![i32::from(d.day())],
            Freq::Weekly => {
                r.by_day = vec![WeekdayNum {
                    ordinal: 0,
                    weekday: i32::from(d.weekday().to_monday_one_offset()),
                }];
            }
            _ => {}
        }
    }
    if !date_only {
        let t = ex.dtstart.time;
        if r.by_hour.is_empty() && r.freq > Freq::Hourly {
            r.by_hour = vec![i32::from(t.hour())];
        }
        if r.by_minute.is_empty() && r.freq > Freq::Minutely {
            r.by_minute = vec![i32::from(t.minute())];
        }
        if r.by_second.is_empty() && r.freq > Freq::Secondly {
            r.by_second = vec![i32::from(t.second())];
        }
    }

    let start = ex.dtstart;
    let mut c = Collector {
        from: *from,
        to: *to,
        until: until.copied(),
        count: ex.r.count,
        max: limits.max_occurrences,
        out: Vec::new(),
        emitted: 0,
        truncated: false,
    };
    // DTSTART is always the first occurrence.
    if !c.take(start) {
        return (c.out, c.truncated);
    }

    let mut period = if ex.r.count.is_some() {
        0
    } else {
        ex.first_period(from)
    };
    let mut periods = 0usize;
    let mut candidates = 0usize;
    loop {
        periods += 1;
        if periods > limits.max_periods {
            c.truncated = true;
            break;
        }
        let Some(pstart) = ex.period_start(period) else {
            break;
        };
        period += 1;
        // Every candidate of a period lies after its first day (less a week: BYWEEKNO).
        let Some(before) = add_days(pstart.date, -7) else {
            break;
        };
        let before = NaiveDateTime::midnight(before);
        if before >= *to || c.beyond_until(&before) {
            break;
        }
        let times = ex.period_times(&pstart);
        if times.is_empty() {
            continue;
        }
        let mut set: Vec<NaiveDateTime> = Vec::new();
        for day in ex.period_days(&pstart) {
            candidates += 1;
            if candidates > limits.max_candidates {
                break;
            }
            if !ex.day_matches(day) {
                continue;
            }
            for &t in &times {
                set.push(NaiveDateTime { date: day, time: t });
            }
        }
        if candidates > limits.max_candidates {
            c.truncated = true;
            break;
        }
        if set.is_empty() {
            continue;
        }
        set.sort_unstable();
        if !ex.r.by_set_pos.is_empty() {
            let n = set.len() as i64;
            let mut picked: Vec<NaiveDateTime> = Vec::new();
            for &pos in &ex.r.by_set_pos {
                let pos = i64::from(pos);
                let i = if pos > 0 { pos - 1 } else { n + pos };
                if (0..n).contains(&i) && !picked.contains(&set[i as usize]) {
                    picked.push(set[i as usize]);
                }
            }
            picked.sort_unstable();
            set = picked;
        }
        let mut stop = false;
        for t in set {
            if t <= start {
                continue; // before the series, or DTSTART itself (counted already)
            }
            if !c.take(t) {
                stop = true;
                break;
            }
        }
        if stop {
            break;
        }
    }
    (c.out, c.truncated)
}
