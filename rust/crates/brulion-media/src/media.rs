//! Which files play, the time a link or an embed starts at (W3C Media Fragments' `#t=`), the
//! player's times as text and the names of voice notes (C++ `media/media.h`).

use brulion_util::paths;
use jiff::civil::DateTime;

/// The kind of player a file gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    None,
    /// `is_audio_path`: a player bar.
    Audio,
    /// `is_video_path`: a picture with the bar under it (sound alone shows as audio).
    Video,
}

/// The kind of player a file gets, by its name (any folder, any case).
pub fn kind_of(path: &str) -> Kind {
    if paths::is_video_path(path) {
        Kind::Video
    } else if paths::is_audio_path(path) {
        Kind::Audio
    } else {
        Kind::None
    }
}

/// A span of time of a recording in milliseconds; `None`: open (from the start / to the end).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeRange {
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

impl TimeRange {
    pub fn is_valid(&self) -> bool {
        self.start_ms.is_some() || self.end_ms.is_some()
    }
}

const MAX_FRAGMENT_MS: i64 = 24 * 60 * 60 * 1000;

/// The longest voice note the recorder makes before it stops by itself (3 hours: a lecture).
pub const MAX_RECORDING_MS: i64 = 3 * 60 * 60 * 1000;

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// "83", "83.5", ".5" as seconds (ASCII digits only).
fn plain_seconds(s: &str) -> Option<f64> {
    let (whole, fraction) = match s.find('.') {
        Some(dot) => (&s[..dot], Some(&s[dot + 1..])),
        None => (s, None),
    };
    if (whole.is_empty() && fraction.is_none_or(str::is_empty))
        || (!whole.is_empty() && !all_digits(whole))
        || fraction.is_some_and(|f| !all_digits(f))
        || whole.len() > 9
    {
        return None;
    }
    let mut seconds = if whole.is_empty() {
        0.0
    } else {
        whole.parse::<i64>().ok()? as f64
    };
    let mut scale = 0.1;
    for b in fraction.unwrap_or("").bytes().take(6) {
        seconds += scale * f64::from(b - b'0');
        scale /= 10.0;
    }
    Some(seconds)
}

/// One time of a `t=` value: `Some(None)` for an empty one (an open start or end), `Some(ms)`,
/// or `None` for one that is no time.
fn npt_time(s: &str) -> Option<Option<i64>> {
    let s = s.trim();
    if s.is_empty() {
        return Some(None);
    }
    let mut seconds = 0.0;
    if s.contains(':') {
        // [hh:]mm:ss[.fraction] — minutes and seconds below 60.
        let fields: Vec<&str> = s.split(':').collect();
        if fields.len() > 3 {
            return None;
        }
        let last = fields[fields.len() - 1];
        let sec = plain_seconds(last)?;
        if last.starts_with('.') || sec >= 60.0 {
            return None;
        }
        seconds = sec;
        for (i, f) in fields[..fields.len() - 1].iter().enumerate() {
            if !all_digits(f) || f.len() > 6 {
                return None;
            }
            let v: i64 = f.parse().ok()?;
            let minutes = i + 2 == fields.len();
            if minutes && fields.len() == 3 && v >= 60 {
                return None;
            }
            seconds += v as f64 * if minutes { 60.0 } else { 3600.0 };
        }
    } else if s.ends_with(['s', 'S', 'm', 'M', 'h', 'H']) {
        // 1h2m3s, 90s, 5m: each unit at most once, in that order.
        let bytes = s.as_bytes();
        let mut at = 0;
        let mut last_unit: i32 = -1;
        while at < bytes.len() {
            let mut end = at;
            while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
                end += 1;
            }
            if end == at || end >= bytes.len() {
                return None;
            }
            let unit = match bytes[end].to_ascii_lowercase() {
                b'h' => 0,
                b'm' => 1,
                b's' => 2,
                _ => -1,
            };
            if unit <= last_unit {
                return None;
            }
            let number = &s[at..end];
            let v = plain_seconds(number)?;
            if unit < 2 && number.contains('.') {
                return None;
            }
            seconds += v * match unit {
                0 => 3600.0,
                1 => 60.0,
                _ => 1.0,
            };
            last_unit = unit;
            at = end + 1;
        }
    } else {
        seconds = plain_seconds(s)?;
    }
    // std::llround: half away from zero.
    let ms = (seconds * 1000.0).round() as i64;
    if ms > MAX_FRAGMENT_MS {
        return None;
    }
    Some(Some(ms))
}

/// The temporal fragment of a link or an embed (`![[wykład.mp3#t=1:23]]`, `[[film.mp4#t=83]]`,
/// `![](a.ogg#t=10,20)`): `fragment` is the text after '#', '&'-separated key=value pairs, the
/// key `t` (any case) in W3C Media Fragments URI 1.0's normal play time — seconds ("83",
/// "83.5"), "mm:ss" or "hh:mm:ss" with optional fractions, an optional "npt:" prefix, a start
/// and/or an end ("10,20", ",20") — and, as YouTube and Obsidian plugins write it, "1h2m3s" /
/// "90s". Other keys are ignored; the last valid `t=` counts. Invalid or missing: an invalid
/// range (an end before the start, SMPTE or clock time, a minute or second field of 60 or more
/// after a colon, more than 24 h).
pub fn parse_time_fragment(fragment: &str) -> TimeRange {
    let mut found = TimeRange::default();
    for pair in fragment.split('&') {
        let Some(eq) = pair.find('=') else { continue };
        if !brulion_qt::eq_ignoring_case(pair[..eq].trim(), "t") {
            continue;
        }
        // (A Markdown link may write ',' and ':' percent-encoded.)
        let decoded = brulion_qt::from_utf8(&brulion_qt::from_percent_encoding(
            pair[eq + 1..].trim().as_bytes(),
        ));
        let mut value = decoded.trim();
        if brulion_qt::starts_with_ignoring_case(value, "npt:") {
            let cut = value.char_indices().nth(4).map_or(value.len(), |(i, _)| i);
            value = &value[cut..];
        }
        let parts: Vec<&str> = value.split(',').collect();
        if parts.len() > 2 {
            continue;
        }
        let Some(start) = npt_time(parts[0]) else {
            continue;
        };
        let end = if parts.len() == 2 {
            npt_time(parts[1])
        } else {
            Some(None)
        };
        let Some(end) = end else { continue };
        match (start, end) {
            (None, None) => continue,
            (Some(s), Some(e)) if e <= s => continue,
            _ => {}
        }
        found = TimeRange {
            start_ms: start,
            end_ms: end,
        };
    }
    found
}

/// Seconds as a fragment writes them: whole, or with its milliseconds (trailing zeros dropped).
fn seconds(ms: i64) -> String {
    if ms % 1000 == 0 {
        return (ms / 1000).to_string();
    }
    let text = brulion_qt::number_f(ms as f64 / 1000.0, 3);
    text.trim_end_matches('0').to_owned()
}

/// The fragment for a time range: "t=83", "t=83.5", "t=10,20", "t=,20" — seconds, what every
/// player and browser reads. "" for an invalid range.
pub fn time_fragment(range: &TimeRange) -> String {
    if !range.is_valid() {
        return String::new();
    }
    // (A negative time counts as open, as the C++'s -1 does.)
    let start = range.start_ms.filter(|&s| s >= 0);
    let end = range.end_ms.filter(|&e| e >= 0);
    if start.is_none() && end.is_none() {
        return String::new();
    }
    if let (Some(s), Some(e)) = (start, end)
        && e <= s
    {
        return String::new();
    }
    let mut out = String::from("t=");
    if let Some(s) = start {
        out += &seconds(s);
    }
    if let Some(e) = end {
        out.push(',');
        out += &seconds(e);
    }
    out
}

/// A position as the player shows it: "0:07", "1:23", "12:05", "1:02:03" — hours when the longer
/// of `ms` and `total_ms` is an hour or more (so "0:59:58 / 1:00:00" line up). Negative: "0:00".
/// `total_ms` -1: unknown.
pub fn format_time(ms: i64, total_ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if ms.max(total_ms) >= 3600 * 1000 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A voice note's file name: "<prefix> yyyy-MM-dd HH.mm.<extension>" (as drawings are named;
/// `prefix` is the app's translated "Recording" — "Nagranie 2026-11-20 18.30.m4a"). The
/// extension without its dot, lower-cased; the prefix's characters a file name cannot hold
/// dropped (`sanitize_file_name`). A free name ("… 2.m4a") is the attachment store's job.
pub fn recording_name(prefix: &str, when: DateTime, extension: &str) -> String {
    let lower = brulion_util::unicode::to_lower(extension.trim());
    let ext = lower.trim_start_matches('.');
    let year = i32::from(when.year());
    let year = if year < 0 {
        format!("-{:04}", -year)
    } else {
        format!("{year:04}")
    };
    let stem = paths::sanitize_file_name(&format!(
        "{} {year}-{:02}-{:02} {:02}.{:02}",
        prefix.trim(),
        when.month(),
        when.day(),
        when.hour(),
        when.minute()
    ));
    if ext.is_empty() {
        stem
    } else {
        format!("{stem}.{ext}")
    }
}
