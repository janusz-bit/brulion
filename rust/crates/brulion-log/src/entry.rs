//! One entry of the event log and its text form — the file `brulion.log`, the export, "copy
//! line" (`log/entry.h`). Times are instants (ms since the epoch) shown in the local time of the
//! zone the host passes.

use brulion_util::strings::{cut_length, utf16_len};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{Disambiguation, TimeZone};

/// How serious an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Level {
    Debug,
    #[default]
    Info,
    Warning,
    Error,
    Fatal,
}

impl Level {
    pub const ALL: [Level; 5] = [
        Level::Debug,
        Level::Info,
        Level::Warning,
        Level::Error,
        Level::Fatal,
    ];

    /// The level of a `QtMsgType` (`QtDebugMsg` 0, `QtWarningMsg` 1, `QtCriticalMsg` 2 → Error,
    /// `QtFatalMsg` 3, `QtInfoMsg` 4; anything else is Info).
    pub fn from_qt(msg_type: i32) -> Level {
        match msg_type {
            0 => Level::Debug,
            1 => Level::Warning,
            2 => Level::Error,
            3 => Level::Fatal,
            _ => Level::Info,
        }
    }

    /// `'D'` `'I'` `'W'` `'E'` `'F'`.
    pub fn letter(self) -> char {
        match self {
            Level::Debug => 'D',
            Level::Info => 'I',
            Level::Warning => 'W',
            Level::Error => 'E',
            Level::Fatal => 'F',
        }
    }

    pub fn from_letter(letter: char) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.letter() == letter)
    }

    /// `"debug"` `"info"` `"warning"` `"error"` `"fatal"`.
    pub fn name(self) -> &'static str {
        match self {
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warning => "warning",
            Level::Error => "error",
            Level::Fatal => "fatal",
        }
    }

    /// The name back, letter case aside (`"WARNING"` too).
    pub fn from_name(name: &str) -> Option<Level> {
        Level::ALL
            .into_iter()
            .find(|l| brulion_util::unicode::eq_ignore_case(name, l.name()))
    }
}

/// Longest message kept, in UTF-16 units (longer ones end with `"… [+N chars]"`).
pub const MAX_MESSAGE_CHARS: usize = 4000;

/// One entry of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 1, 2, 3 … in this process; 0 = read from a file (an earlier session).
    pub seq: u64,
    /// ms since the epoch (an instant; shown in local time).
    pub time: i64,
    pub level: Level,
    /// `"brulion.sync"`, `"qt.network.ssl"`, `"qml"`, `"default"`.
    pub category: String,
    /// Redacted, at most [`MAX_MESSAGE_CHARS`], may contain '\n'.
    pub message: String,
    /// Identical consecutive messages collapsed into this entry.
    pub repeat: i32,
    /// Time of the last repeat (repeat > 1).
    pub last_time: i64,
}

impl Default for Entry {
    fn default() -> Self {
        Entry {
            seq: 0,
            time: 0,
            level: Level::Info,
            category: String::new(),
            message: String::new(),
            repeat: 1,
            last_time: 0,
        }
    }
}

/// `message` cut to [`MAX_MESSAGE_CHARS`] UTF-16 units (`"… [+N chars]"` appended, N in UTF-16
/// units), never inside a surrogate pair.
pub fn truncate_message(message: &str) -> String {
    let size = utf16_len(message);
    if size <= MAX_MESSAGE_CHARS {
        return message.to_owned();
    }
    let cut = cut_length(message, MAX_MESSAGE_CHARS);
    let kept = &message[..cut];
    format!("{kept}… [+{} chars]", size - utf16_len(kept))
}

/// The local-time stamp of the log lines: `"2026-10-18 14:03:22.517"` (`QDateTime::toString`
/// with `"yyyy-MM-dd HH:mm:ss.zzz"`): years before 1 as Qt writes them (no year 0: "-0001"),
/// years after 9999 with a sign ("+10000"); the zone's rule recurs in the years beyond
/// jiff's instants (about ±9999 years) as in Qt.
pub fn format_time(msecs_since_epoch: i64, zone: &TimeZone) -> String {
    let offset_ms = i64::from(zone.to_offset(clamped(msecs_since_epoch)).seconds()) * 1000;
    let local = msecs_since_epoch.saturating_add(offset_ms);
    let (days, ms_of_day) = (local.div_euclid(86_400_000), local.rem_euclid(86_400_000));
    let (year, month, day) = civil_from_days(days);
    // QDate counts no year 0: the year before 1 is -1.
    let year = if year <= 0 { year - 1 } else { year };
    let year_text = if year < 0 {
        format!("-{:04}", year.unsigned_abs())
    } else if year > 9999 {
        format!("+{year}")
    } else {
        format!("{year:04}")
    };
    format!(
        "{year_text}-{month:02}-{day:02} {:02}:{:02}:{:02}.{:03}",
        ms_of_day / 3_600_000,
        ms_of_day / 60_000 % 60,
        ms_of_day / 1000 % 60,
        ms_of_day % 1000
    )
}

/// An instant jiff holds with the same offset in `zone` as `ms`: `ms` itself, or — beyond the
/// last instant — `ms` moved back by whole 400-year cycles (the calendar and a zone's recurring
/// rule repeat in them, as Qt applies that rule to any year); before the first instant, the
/// first (the zone's oldest offset, as Qt's).
fn clamped(ms: i64) -> Timestamp {
    const CYCLE_MS: i64 = 146_097 * 86_400_000;
    if let Ok(ts) = Timestamp::from_millisecond(ms) {
        return ts;
    }
    if ms < 0 {
        return Timestamp::MIN;
    }
    let max = Timestamp::MAX.as_millisecond();
    let cycles = (ms - max).div_euclid(CYCLE_MS) + 1;
    Timestamp::from_millisecond(ms - cycles * CYCLE_MS).unwrap_or(Timestamp::MAX)
}

/// The proleptic Gregorian date (year 0 = 1 BCE) `days` after 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The stamp back (`QDateTime::fromString(text, "yyyy-MM-dd HH:mm:ss.zzz")` in local time): a
/// time in a gap of the zone (spring forward) moves on by the gap, one in a fold (autumn) is the
/// first.
pub fn parse_time(text: &str, zone: &TimeZone) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() != TIME_LENGTH {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<i32> {
        let digits = &b[from..to];
        digits
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| digits.iter().fold(0, |n, d| n * 10 + i32::from(d - b'0')))
    };
    let sep = |at: usize, c: u8| b[at] == c;
    if !(sep(4, b'-')
        && sep(7, b'-')
        && sep(10, b' ')
        && sep(13, b':')
        && sep(16, b':')
        && sep(19, b'.'))
    {
        return None;
    }
    let (year, month, day) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (hour, minute, second, ms) = (num(11, 13)?, num(14, 16)?, num(17, 19)?, num(20, 23)?);
    if year == 0 {
        return None; // QDate has no year 0
    }
    let date = Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    let time = Time::new(
        i8::try_from(hour).ok()?,
        i8::try_from(minute).ok()?,
        i8::try_from(second).ok()?,
        ms * 1_000_000,
    )
    .ok()?;
    let local = DateTime::from_parts(date, time);
    if let Ok(zoned) = zone
        .to_ambiguous_zoned_datetime(local)
        .disambiguate(Disambiguation::Compatible)
    {
        return Some(zoned.timestamp().as_millisecond());
    }
    // The last day jiff's instants reach (their range keeps room for any offset).
    let days = i64::from(date.since(Date::constant(1970, 1, 1)).ok()?.get_days());
    let local_ms = days * 86_400_000
        + i64::from(hour) * 3_600_000
        + i64::from(minute) * 60_000
        + i64::from(second) * 1000
        + i64::from(ms);
    let offset = i64::from(zone.to_offset(clamped(local_ms)).seconds()) * 1000;
    Some(local_ms - offset)
}

const TIME_LENGTH: usize = 23; // "2026-10-18 14:03:22.517"

/// `"<time>\t<L>\t<category>\t"`, the start of every line of an entry.
fn line_prefix(entry: &Entry, time: i64, zone: &TimeZone) -> String {
    let category = if entry.category.is_empty() {
        "default"
    } else {
        &entry.category
    };
    format!(
        "{}\t{}\t{category}\t",
        format_time(time, zone),
        entry.level.letter()
    )
}

/// One entry as file / export text, local time:
/// `"2026-10-18 14:03:22.517\tW\tbrulion.sync\t#42 PUT Dziennik/2026-10-18.md failed: HTTP 423"`.
/// Continuation lines of a multi-line message start with "\t" (CRLF and CR count as line
/// breaks); a collapsed repeat adds a line
/// `"2026-10-18 14:05:01.002\tW\tbrulion.sync\t(previous message repeated 36 more times)"`.
/// No trailing newline.
pub fn format_line(entry: &Entry, zone: &TimeZone) -> String {
    let message = entry
        .message
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\n\t");
    let mut line = line_prefix(entry, entry.time, zone) + &message;
    if entry.repeat > 1 {
        line.push('\n');
        line += &format_repeat_line(entry, zone);
    }
    line
}

/// The repeat note of an entry with repeat > 1 ("" otherwise).
pub fn format_repeat_line(entry: &Entry, zone: &TimeZone) -> String {
    if entry.repeat <= 1 {
        return String::new();
    }
    let time = if entry.last_time != 0 {
        entry.last_time
    } else {
        entry.time
    };
    format!(
        "{}(previous message repeated {} more times)",
        line_prefix(entry, time, zone),
        i64::from(entry.repeat) - 1
    )
}

/// `"(previous message repeated 36 more times)"` → 36 (`QString::toInt`: ASCII white space around
/// and a sign allowed; positive only).
fn repeat_count(message: &str) -> Option<i32> {
    let n = message
        .strip_prefix("(previous message repeated ")?
        .strip_suffix(" more times)")?;
    brulion_qt::string_to_i32(n).filter(|&n| n > 0)
}

/// File text back into entries (seq 0). Never fails: a line that does not start with a
/// timestamp continues the previous entry (or becomes an entry of category "log"). Accepts CRLF,
/// a byte order mark, truncated last lines; repeat notes become `repeat` of the entry before
/// them (same category and level).
pub fn parse_lines(text: &str, zone: &TimeZone) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let continue_last = |out: &mut Vec<Entry>, line: &str| match out.last_mut() {
        None => out.push(Entry {
            category: "log".to_owned(),
            message: line.to_owned(),
            ..Entry::default()
        }),
        Some(last) => {
            last.message.push('\n');
            last.message.push_str(line);
        }
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('\t') {
            continue_last(&mut out, rest);
            continue;
        }
        // "<time>\t<L>\t<category>\t<message>"
        let mut tabs = line.match_indices('\t').map(|(i, _)| i);
        let (t1, t2, t3) = (tabs.next(), tabs.next(), tabs.next());
        let time = t1
            .filter(|&t| t > 0)
            .and_then(|t| parse_time(&line[..t], zone));
        let level = match (t1, t2) {
            (Some(t1), Some(t2)) if t2 == t1 + 2 => {
                Level::from_letter(char::from(line.as_bytes()[t1 + 1]))
            }
            _ => None,
        };
        let (Some(time), Some(level), Some(t2), Some(t3)) = (time, level, t2, t3) else {
            continue_last(&mut out, line);
            continue;
        };
        let entry = Entry {
            time,
            level,
            category: line[t2 + 1..t3].to_owned(),
            message: line[t3 + 1..].to_owned(),
            ..Entry::default()
        };
        if let Some(n) = repeat_count(&entry.message)
            && let Some(last) = out.last_mut()
            && last.category == entry.category
            && last.level == entry.level
        {
            last.repeat = last.repeat.wrapping_add(n);
            last.last_time = entry.time;
            continue;
        }
        out.push(entry);
    }
    out
}
