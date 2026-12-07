//! The exported event log (`src/app/diag/logexport.h/.cpp`): its header (what it contains and
//! what it never contains), the suggested file name and the clipboard cap. Pure functions;
//! translated texts via `brulion-tr`.

use brulion_tr::tr;
use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

/// Default byte cap of [`cap_for_clipboard`] (Android's clipboard takes about 1 MB per
/// transaction; 256 KiB leaves ample headroom).
pub const DEFAULT_CLIPBOARD_CAP_BYTES: usize = 256 * 1024;

/// Ends the header of an export (`LogController::copy`, `Logger::export_text`).
const HEADER_END: &str = "\n----\n";

/// A local wall-clock timestamp together with its UTC offset in seconds (positive east of UTC,
/// matching `QDateTime::offsetFromUtc()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub date_time: DateTime,
    pub utc_offset_seconds: i32,
}

impl LocalTime {
    /// Constructs a [`LocalTime`] from a civil wall-clock time and its UTC offset in seconds.
    pub const fn new(date_time: DateTime, utc_offset_seconds: i32) -> Self {
        Self {
            date_time,
            utc_offset_seconds,
        }
    }

    /// Converts an instant in milliseconds since the Unix epoch into local wall-clock time in
    /// `zone`.
    pub fn from_timestamp_ms(ms: i64, zone: &TimeZone) -> Self {
        let ts = Timestamp::from_millisecond(ms).unwrap_or(Timestamp::UNIX_EPOCH);
        let offset = zone.to_offset(ts);
        let date_time = zone.to_datetime(ts);
        Self {
            date_time,
            utc_offset_seconds: offset.seconds(),
        }
    }
}

impl Default for LocalTime {
    fn default() -> Self {
        Self {
            date_time: DateTime::from_parts(Date::constant(1970, 1, 1), Time::constant(0, 0, 0, 0)),
            utc_offset_seconds: 0,
        }
    }
}

/// What the export header says about this app and device (`brulion::diag::ExportInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExportInfo {
    /// Application version, e.g. `"0.2.1"`.
    pub version: String,
    /// Platform device description, e.g. `"Android 15, arm64"`.
    pub device: String,
    /// Qt version (or empty on a Qt-free host), e.g. `"6.11.2"`.
    pub qt_version: String,
    /// Local creation time with its UTC offset.
    pub created: LocalTime,
    /// Whether detailed logging is enabled.
    pub detailed: bool,
    /// One line per recent sync run (`WorkspaceSync::historyLines()`).
    pub recent_syncs: Vec<String>,
}

/// Formats a UTC offset in seconds as `"UTC+02:00"` or `"UTC-05:00"`.
pub fn format_utc_offset(seconds: i32) -> String {
    let minutes = seconds.unsigned_abs() / 60;
    format!(
        "UTC{}{:02}:{:02}",
        if seconds < 0 { '-' } else { '+' },
        minutes / 60,
        minutes % 60,
    )
}

/// The lines that start every export (translated in context `brulion::diag::LogExport`):
///
/// ```text
/// Brulion — event log
/// Version 0.2.1 · Android 15, arm64 · Qt 6.11.2
/// Created 2026-10-18 14:05:12 (UTC+02:00) · detail: normal
/// Contains: …
/// Does not contain: …
/// The log stays on this device; Brulion never sends it anywhere.
/// Recent syncs:
///   #43 …
/// ```
pub fn export_header(info: &ExportInfo) -> Vec<String> {
    let dt = info.created.date_time;
    let created = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
    );
    let offset = format_utc_offset(info.created.utc_offset_seconds);
    let detail = if info.detailed {
        tr!("brulion::diag::LogExport", "detailed")
    } else {
        tr!("brulion::diag::LogExport", "normal")
    };

    let mut lines = vec![
        tr!("brulion::diag::LogExport", "Brulion — event log"),
        tr!(
            "brulion::diag::LogExport",
            "Version %1 · %2 · Qt %3",
            info.version,
            info.device,
            info.qt_version
        ),
        tr!(
            "brulion::diag::LogExport",
            "Created %1 (%2) · detail: %3",
            created,
            offset,
            detail
        ),
        tr!(
            "brulion::diag::LogExport",
            "Contains: the Nextcloud server address and user name, names and paths of the notes that changes and errors concern, the notebook folder, device and app versions."
        ),
        tr!(
            "brulion::diag::LogExport",
            "Does not contain: passwords, app passwords, tokens, cookies or note contents — Brulion removes them before anything is written to the log."
        ),
        tr!(
            "brulion::diag::LogExport",
            "The log stays on this device; Brulion never sends it anywhere."
        ),
    ];

    if !info.recent_syncs.is_empty() {
        lines.push(tr!("brulion::diag::LogExport", "Recent syncs:"));
        for line in &info.recent_syncs {
            lines.push(format!("  {line}"));
        }
    }
    lines
}

/// `"brulion-event-log-2026-10-18-1403.txt"` (translated stem in context
/// `brulion::diag::LogExport`).
pub fn suggested_file_name(now: DateTime) -> String {
    let stem = tr!("brulion::diag::LogExport", "brulion-event-log");
    format!(
        "{stem}-{:04}-{:02}-{:02}-{:02}{:02}.txt",
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute(),
    )
}

/// Keeps `text` within `max_bytes` (UTF-8): the header lines up to the `"----"` line stay, the
/// newest entries are kept, and a translated note says that older entries were left out. Unchanged
/// when `text` already fits. Never cuts in the middle of an entry or at a continuation line
/// starting with `'\t'`.
pub fn cap_for_clipboard(text: &str, max_bytes: usize) -> String {
    let bytes = text.as_bytes();
    if bytes.len() <= max_bytes {
        return text.to_owned();
    }
    let head = match text.find(HEADER_END) {
        Some(sep) => &text[..sep + HEADER_END.len()],
        None => "",
    };
    let note = format!(
        "{}\n",
        tr!(
            "brulion::diag::LogExport",
            "(older entries left out — use “Save” or “Share” for the whole log)"
        )
    );
    let room = max_bytes
        .saturating_sub(head.len())
        .saturating_sub(note.len());
    let mut cut = bytes.len() - room;
    // Start at an entry: after a newline, not at a continuation line ("\t…").
    while cut < bytes.len() {
        match bytes[cut..].iter().position(|&b| b == b'\n') {
            Some(rel) => {
                cut += rel + 1;
                if cut < bytes.len() && bytes[cut] != b'\t' {
                    break;
                }
            }
            None => {
                cut = bytes.len();
                break;
            }
        }
    }
    cut = cut.max(head.len());
    format!("{head}{note}{}", &text[cut..])
}
