//! The logger's logic (`log/logger.h`, `log/logfile_p.h`): redacts each message, truncates it,
//! collapses identical consecutive ones, rate-limits bursts of debug / info lines, keeps the
//! newest `capacity` entries in a ring and appends them to a rotating file (`brulion.log`,
//! `brulion.log.1`), notes a previous session that never ended, exports the log for sharing.
//!
//! The host keeps what is I/O or a thread (R7): Qt's message handler and the previous handler
//! (stderr, logcat), the mutex around the [`Logger`], the clock (every call takes `now`, ms
//! since the epoch), the coalesced "appended" notification (it calls [`Logger::tick`] when it
//! fires) and the files themselves, lent through [`LogFiles`].

use std::collections::HashMap;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::entry::{
    Entry, Level, format_line, format_repeat_line, format_time, parse_lines, truncate_message,
};
use crate::redact::{SecretRegistry, secrets};
use brulion_qt::from_utf8;

/// The log file and the one it rotates to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogFileName {
    /// `brulion.log`
    Current,
    /// `brulion.log.1`
    Rotated,
}

impl LogFileName {
    pub fn name(self) -> &'static str {
        match self {
            LogFileName::Current => "brulion.log",
            LogFileName::Rotated => "brulion.log.1",
        }
    }
}

/// The log's folder and its two files, lent by the host (`QDir`, `QFile` today).
pub trait LogFiles {
    /// Create the folder (with its parents) and make it owner-only — the log names notes and
    /// the server. `Err(message)` when it cannot be created.
    fn make_folder(&mut self) -> Result<(), String>;
    /// (Re)open `brulion.log` for appending (emptied first when `truncate`), owner-only.
    fn open(&mut self, truncate: bool) -> Result<(), String>;
    fn close(&mut self);
    fn is_open(&self) -> bool;
    /// The size of the open `brulion.log` in bytes.
    fn size(&self) -> u64;
    /// Append `data` to the open `brulion.log` and flush it; `Err(message)` on a write error.
    fn write(&mut self, data: &[u8]) -> Result<(), String>;
    /// Remove a file (harmless when it is not there).
    fn remove(&mut self, file: LogFileName);
    /// Rename `brulion.log` (closed) to `brulion.log.1` (removed before).
    fn rename_current_to_rotated(&mut self);
    fn exists(&self, file: LogFileName) -> bool;
    /// A file's bytes; `None` when it cannot be read.
    fn read(&self, file: LogFileName) -> Option<Vec<u8>>;
    /// The last `bytes` bytes of a file (all of it when shorter); `None` when it cannot be read.
    fn read_tail(&self, file: LogFileName, bytes: u64) -> Option<Vec<u8>> {
        let all = self.read(file)?;
        let skip = all
            .len()
            .saturating_sub(usize::try_from(bytes).unwrap_or(usize::MAX));
        Some(all[skip..].to_vec())
    }
}

/// The rotating file sink: lines queue until [`RotatingFile::flush`]; `brulion.log` becomes
/// `brulion.log.1` when it reached `max_bytes` (at open and after a write). A failure disables
/// the sink for good ([`RotatingFile::error`]).
#[derive(Debug)]
pub struct RotatingFile<F: LogFiles> {
    files: F,
    max_bytes: i64,
    pending: Vec<u8>,
    failed: bool,
    error: String,
}

impl<F: LogFiles> RotatingFile<F> {
    pub fn new(files: F, max_bytes: i64) -> Self {
        RotatingFile {
            files,
            max_bytes: max_bytes.max(4096),
            pending: Vec::new(),
            failed: false,
            error: String::new(),
        }
    }

    pub fn files(&self) -> &F {
        &self.files
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    /// Create the folder (owner-only) and open `brulion.log` for appending (rotating it first
    /// when it is full). False when that fails ([`RotatingFile::error`]); the sink is then
    /// disabled.
    pub fn open(&mut self) -> bool {
        if let Err(e) = self.files.make_folder() {
            self.fail(e);
            return false;
        }
        if !self.open_file(false) {
            return false;
        }
        if self.size() >= self.max_bytes {
            self.rotate();
        }
        self.files.is_open()
    }

    fn size(&self) -> i64 {
        i64::try_from(self.files.size()).unwrap_or(i64::MAX)
    }

    fn open_file(&mut self, truncate: bool) -> bool {
        match self.files.open(truncate) {
            Ok(()) => true,
            Err(e) => {
                self.fail(e);
                false
            }
        }
    }

    /// The existing files, oldest first.
    pub fn existing(&self) -> Vec<LogFileName> {
        [LogFileName::Rotated, LogFileName::Current]
            .into_iter()
            .filter(|&f| self.files.exists(f))
            .collect()
    }

    /// At least 4096.
    pub fn set_max_bytes(&mut self, bytes: i64) {
        self.max_bytes = bytes.max(4096);
    }

    pub fn max_bytes(&self) -> i64 {
        self.max_bytes
    }

    /// Queue `line` (a newline is added).
    pub fn append(&mut self, line: &str) {
        if self.failed {
            return;
        }
        self.pending.extend_from_slice(line.as_bytes());
        self.pending.push(b'\n');
    }

    /// Write the queued lines; rotate when the file reached the limit. False on a write error
    /// or when `brulion.log` cannot be reopened after rotating (the sink disables itself).
    pub fn flush(&mut self) -> bool {
        if self.failed {
            return false;
        }
        if self.pending.is_empty() || !self.files.is_open() {
            return self.files.is_open();
        }
        let data = std::mem::take(&mut self.pending);
        if let Err(e) = self.files.write(&data) {
            self.fail(e);
            return false;
        }
        if self.size() >= self.max_bytes {
            self.rotate();
        }
        !self.failed
    }

    fn rotate(&mut self) {
        self.files.close();
        self.files.remove(LogFileName::Rotated);
        self.files.rename_current_to_rotated();
        self.open_file(false);
    }

    /// Empty both files.
    pub fn clear(&mut self) {
        self.pending.clear();
        if self.failed {
            return;
        }
        self.files.close();
        self.files.remove(LogFileName::Rotated);
        self.open_file(true);
    }

    /// The files' bytes (the rotated one first), after a flush.
    pub fn read_all(&mut self) -> Vec<u8> {
        self.flush();
        let mut out = Vec::new();
        for f in [LogFileName::Rotated, LogFileName::Current] {
            if let Some(bytes) = self.files.read(f) {
                out.extend_from_slice(&bytes);
            }
        }
        out
    }

    /// The last `bytes` of `brulion.log` (or of `brulion.log.1` when `brulion.log` is empty).
    pub fn tail(&self, bytes: u64) -> Vec<u8> {
        for f in [LogFileName::Current, LogFileName::Rotated] {
            match self.files.read_tail(f, bytes) {
                Some(data) if !data.is_empty() => return data,
                _ => {}
            }
        }
        Vec::new()
    }

    fn fail(&mut self, error: String) {
        self.failed = true;
        self.error = error;
        self.pending.clear();
        if self.files.is_open() {
            self.files.close();
        }
    }
}

impl<F: LogFiles> Drop for RotatingFile<F> {
    fn drop(&mut self) {
        self.flush();
    }
}

/// How the logger behaves.
#[derive(Debug, Clone)]
pub struct LoggerOptions {
    /// Entries kept in memory (at least 16).
    pub capacity: usize,
    /// `brulion.log` rotates to `brulion.log.1` above this (at least 4096).
    pub max_file_bytes: i64,
    /// Identical consecutive messages within it collapse.
    pub repeat_window_ms: i64,
    /// Per category + level, debug / info only: a token bucket of `burst` lines refilled at
    /// `per_second`; dropped lines are counted and noted. `per_second` ≤ 0: no limit.
    pub burst: i32,
    pub per_second: i32,
    /// `"Brulion 0.2.1 (android 15, arm64-v8a, Qt 6.11.2)"` (the host gives the application's
    /// name when it has nothing better).
    pub session_info: String,
    /// The process id the session line names.
    pub pid: i64,
    /// The local time zone of the lines.
    pub zone: TimeZone,
}

impl Default for LoggerOptions {
    fn default() -> Self {
        LoggerOptions {
            capacity: 5000,
            max_file_bytes: 1024 * 1024,
            repeat_window_ms: 30_000,
            burst: 200,
            per_second: 20,
            session_info: String::new(),
            pid: 0,
            zone: TimeZone::UTC,
        }
    }
}

const SESSION_START: &str = "=== session start";
const SESSION_END: &str = "=== session end";
const TAIL_BYTES: u64 = 64 * 1024;
const MAX_EARLIER_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    refilled: i64,
    dropped: i32,
}

/// `"UTC+02:00"`: the zone's offset at `now`.
fn utc_offset_text(now: i64, zone: &TimeZone) -> String {
    let seconds = Timestamp::from_millisecond(now)
        .map(|ts| zone.to_offset(ts).seconds())
        .unwrap_or(0);
    let minutes = seconds.unsigned_abs() / 60;
    format!(
        "UTC{}{:02}:{:02}",
        if seconds < 0 { '-' } else { '+' },
        minutes / 60,
        minutes % 60
    )
}

/// The event log: the ring, the counters and the file sink.
#[derive(Debug)]
pub struct Logger<F: LogFiles> {
    options: LoggerOptions,
    registry: &'static SecretRegistry,
    /// Up to `capacity` entries, `head` the index of the oldest one.
    ring: Vec<Entry>,
    head: usize,
    seq: u64,
    problems: i32,
    file: Option<RotatingFile<F>>,
    file_warned: bool,
    /// Repeats of the newest entry not yet written to the file.
    unwritten_repeats: i32,
    buckets: HashMap<String, Bucket>,
    session_start: i64,
    session_ended: bool,
    /// The files held entries when this session started.
    had_earlier: bool,
    warnings: Vec<String>,
}

impl<F: LogFiles> Logger<F> {
    /// Start the log at `now`: with `files`, read the end of the newest file (did the previous
    /// session end? Android kills apps without a goodbye), open it and write a "session start"
    /// line, and — when the previous session has no "session end" — a line saying when it
    /// stopped. A file that cannot be opened leaves the log in memory only (a warning for the
    /// host's stderr: [`Logger::take_warnings`]).
    pub fn new(options: LoggerOptions, files: Option<F>, now: i64) -> Self {
        Self::with_registry(options, files, now, secrets())
    }

    /// As [`Logger::new`], with another registry of secrets (tests).
    pub fn with_registry(
        mut options: LoggerOptions,
        files: Option<F>,
        now: i64,
        registry: &'static SecretRegistry,
    ) -> Self {
        options.capacity = options.capacity.max(16);
        let mut logger = Logger {
            ring: Vec::with_capacity(options.capacity.min(1024)),
            file: files.map(|f| RotatingFile::new(f, options.max_file_bytes)),
            options,
            registry,
            head: 0,
            seq: 0,
            problems: 0,
            file_warned: false,
            unwritten_repeats: 0,
            buckets: HashMap::new(),
            session_start: now,
            session_ended: false,
            had_earlier: false,
            warnings: Vec::new(),
        };
        let mut previous_session = None;
        if let Some(file) = &mut logger.file {
            let tail = parse_lines(&from_utf8(&file.tail(TAIL_BYTES)), &logger.options.zone);
            logger.had_earlier = !tail.is_empty();
            for entry in tail.iter().rev() {
                if entry.message.starts_with(SESSION_END) {
                    break;
                }
                if entry.message.starts_with(SESSION_START) {
                    let last = tail.last().expect("not empty");
                    let last_time = if last.last_time > 0 {
                        last.last_time
                    } else {
                        last.time
                    };
                    previous_session = Some(format!(
                        "Previous session (started {}) ended without closing (stopped by the system or crashed); \
                         its last entry: {}",
                        format_time(entry.time, &logger.options.zone),
                        format_time(last_time, &logger.options.zone)
                    ));
                    break;
                }
            }
            if !file.open() {
                logger.warnings.push(format!(
                    "Brulion: the event log file cannot be opened: {}",
                    file.error()
                ));
                logger.file = None;
            }
        }
        let start = format!(
            "=== session start: {}, pid {}, {} ===",
            logger.options.session_info,
            logger.options.pid,
            utc_offset_text(now, &logger.options.zone)
        );
        logger.append(Level::Info, "brulion.app", &start, now);
        if let Some(text) = previous_session {
            logger.append(Level::Info, "brulion.app", &text, now);
        }
        logger.flush();
        logger
    }

    /// Messages for the host's own output (stderr), never through the log itself: the file
    /// could not be opened, or (once) not written.
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    pub fn set_max_file_bytes(&mut self, bytes: i64) {
        self.options.max_file_bytes = bytes;
        if let Some(file) = &mut self.file {
            file.set_max_bytes(bytes);
        }
    }

    pub fn max_file_bytes(&self) -> i64 {
        self.file
            .as_ref()
            .map_or(self.options.max_file_bytes, RotatingFile::max_bytes)
    }

    /// Record one message at `now`: redact, truncate, collapse, rate-limit, ring, file. True
    /// when the log changed (the host schedules its "appended" notification).
    pub fn append(&mut self, level: Level, category: &str, message: &str, now: i64) -> bool {
        let redacted = self.registry.redact(message);
        self.append_redacted(level, category, &redacted, now)
    }

    /// [`Logger::append`] of a message that has been redacted already (the message handler
    /// redacts once for the log and the previous handler).
    pub fn append_redacted(
        &mut self,
        level: Level,
        category: &str,
        redacted: &str,
        now: i64,
    ) -> bool {
        let text = truncate_message(redacted);
        let category = if category.is_empty() {
            "default"
        } else {
            category
        };
        if !self.collapse(level, category, &text, now) {
            if !self.admit(level, category, now) {
                return false;
            }
            self.store(level, category, text, now);
            if level >= Level::Warning {
                self.flush_file();
            }
        }
        true
    }

    fn newest_index(&self) -> usize {
        (self.head + self.ring.len() - 1) % self.ring.len()
    }

    fn at(&self, i: usize) -> &Entry {
        &self.ring[(self.head + i) % self.ring.len()]
    }

    fn push(&mut self, entry: Entry) {
        if self.ring.len() < self.options.capacity {
            self.ring.push(entry);
        } else {
            self.ring[self.head] = entry;
            self.head = (self.head + 1) % self.ring.len();
        }
    }

    /// Write the repeat note of the newest entry, if any repeats are unwritten.
    fn write_repeats(&mut self) {
        if self.unwritten_repeats <= 0 || self.ring.is_empty() {
            return;
        }
        let mut note = self.ring[self.newest_index()].clone();
        note.repeat = self.unwritten_repeats + 1;
        if let Some(file) = &mut self.file {
            file.append(&format_repeat_line(&note, &self.options.zone));
        }
        self.unwritten_repeats = 0;
    }

    /// Count `text` as one more repeat of the newest entry when it is the same message within
    /// the repeat window. The file gets the repeats later.
    fn collapse(&mut self, level: Level, category: &str, text: &str, time: i64) -> bool {
        if self.ring.is_empty() {
            return false;
        }
        let window = self.options.repeat_window_ms;
        let i = self.newest_index();
        let last = &mut self.ring[i];
        let last_time = if last.last_time > 0 {
            last.last_time
        } else {
            last.time
        };
        if last.level != level
            || last.category != category
            || last.message != text
            || time - last_time > window
        {
            return false;
        }
        last.repeat += 1;
        last.last_time = time;
        self.unwritten_repeats += 1;
        true
    }

    fn store(&mut self, level: Level, category: &str, message: String, time: i64) {
        self.write_repeats();
        self.seq += 1;
        let entry = Entry {
            seq: self.seq,
            time,
            level,
            category: category.to_owned(),
            message,
            ..Entry::default()
        };
        if level >= Level::Warning {
            self.problems += 1;
        }
        if let Some(file) = &mut self.file {
            file.append(&format_line(&entry, &self.options.zone));
        }
        self.push(entry);
    }

    /// The tokens of a bucket at `time`, before the burst cap.
    fn tokens_at(&self, b: &Bucket, time: i64) -> f64 {
        b.tokens + (time - b.refilled) as f64 * f64::from(self.options.per_second) / 1000.0
    }

    fn note_dropped(&mut self, category: &str, dropped: i32, time: i64) {
        let text = format!("(dropped {dropped} lines of {category}: too many at once)");
        self.store(Level::Info, category, text, time);
    }

    /// The token bucket of debug / info lines. True: the line may be stored.
    fn admit(&mut self, level: Level, category: &str, time: i64) -> bool {
        if level >= Level::Warning || self.options.per_second <= 0 {
            return true;
        }
        let key = format!("{category}\u{1f}{}", level.letter());
        let burst = f64::from(self.options.burst);
        let bucket = *self.buckets.entry(key.clone()).or_insert(Bucket {
            tokens: burst,
            refilled: time,
            dropped: 0,
        });
        let mut b = bucket;
        b.tokens = burst.min(self.tokens_at(&bucket, time));
        b.refilled = time;
        if b.tokens < 1.0 {
            b.dropped += 1;
            self.buckets.insert(key, b);
            return false;
        }
        b.tokens -= 1.0;
        let dropped = std::mem::take(&mut b.dropped);
        self.buckets.insert(key, b);
        if dropped > 0 {
            self.note_dropped(category, dropped, time);
        }
        true
    }

    /// Notes for buckets that dropped lines and have refilled since.
    fn note_drops(&mut self, time: i64) {
        let mut due: Vec<(String, i32)> = Vec::new();
        for (key, b) in &mut self.buckets {
            let tokens =
                b.tokens + (time - b.refilled) as f64 * f64::from(self.options.per_second) / 1000.0;
            if b.dropped > 0 && tokens >= 1.0 {
                let category = key.split('\u{1f}').next().unwrap_or_default().to_owned();
                due.push((category, std::mem::take(&mut b.dropped)));
            }
        }
        // QHash's order is no order: sorted here, so the notes come out the same every time.
        due.sort();
        for (category, dropped) in due {
            self.note_dropped(&category, dropped, time);
        }
    }

    fn flush_file(&mut self) -> bool {
        let Some(file) = &mut self.file else {
            return false;
        };
        let ok = file.flush();
        if !ok && !self.file_warned {
            self.file_warned = true;
            self.warnings.push(format!(
                "Brulion: the event log file cannot be written: {}",
                file.error()
            ));
        }
        ok
    }

    /// What the coalesced notification does before it tells the UI (at most every 250 ms, on
    /// the host's thread): notes for refilled buckets, the repeat note once the repeat window
    /// passed, a flush. Returns [`Logger::last_seq`].
    pub fn tick(&mut self, now: i64) -> u64 {
        self.note_drops(now);
        if self.unwritten_repeats > 0
            && !self.ring.is_empty()
            && now - self.ring[self.newest_index()].last_time > self.options.repeat_window_ms
        {
            self.write_repeats();
        }
        self.flush_file();
        self.seq
    }

    /// Entries with seq > `after_seq`, oldest first (copies). The newest entry may have changed
    /// since (repeat): read from `last_seq() - 1` to see it again.
    pub fn entries(&self, after_seq: u64) -> Vec<Entry> {
        let n = self.ring.len();
        let mut first = n;
        while first > 0 && self.at(first - 1).seq > after_seq {
            first -= 1;
        }
        (first..n).map(|i| self.at(i).clone()).collect()
    }

    pub fn last_seq(&self) -> u64 {
        self.seq
    }

    pub fn capacity(&self) -> usize {
        self.options.capacity
    }

    /// Warnings, errors and fatals recorded since start or [`Logger::clear`].
    pub fn problem_count(&self) -> i32 {
        self.problems
    }

    /// When this session started (ms since epoch).
    pub fn session_start(&self) -> i64 {
        self.session_start
    }

    /// The files held entries of earlier sessions when this one started (until clear()).
    pub fn has_earlier_entries(&self) -> bool {
        self.had_earlier
    }

    /// Entries of earlier sessions from the files (oldest first, at most the newest `max`; only
    /// the newest 2 MB of the files are read).
    pub fn earlier_entries(&mut self, max: usize) -> Vec<Entry> {
        let Some(file) = &mut self.file else {
            return Vec::new();
        };
        let mut bytes = file.read_all();
        if bytes.len() > MAX_EARLIER_BYTES {
            let tail = &bytes[bytes.len() - MAX_EARLIER_BYTES..];
            bytes = match tail.iter().position(|&b| b == b'\n') {
                Some(nl) => tail[nl + 1..].to_vec(),
                None => Vec::new(),
            };
        }
        let start = self.session_start;
        let mut out = parse_lines(&from_utf8(&bytes), &self.options.zone);
        out.retain(|e| e.time < start);
        if out.len() > max {
            out.drain(..out.len() - max);
        }
        out
    }

    /// Whether the file sink works (`directory()` is "" otherwise).
    pub fn has_file(&self) -> bool {
        self.file.is_some()
    }

    /// Existing log files, oldest first.
    pub fn files(&self) -> Vec<LogFileName> {
        self.file
            .as_ref()
            .map(RotatingFile::existing)
            .unwrap_or_default()
    }

    /// The lent files (tests, the host's paths).
    pub fn log_files(&self) -> Option<&F> {
        self.file.as_ref().map(RotatingFile::files)
    }

    /// Write pending lines now (also done at once for warnings and worse, by [`Logger::tick`]
    /// and by [`Logger::end_session`]). False when the file cannot be written or there is none.
    pub fn flush(&mut self) -> bool {
        self.flush_file()
    }

    /// Empty the ring and the files; keeps one line "Log cleared". The host then signals
    /// `cleared`.
    pub fn clear(&mut self, now: i64) {
        self.ring.clear();
        self.head = 0;
        self.problems = 0;
        self.unwritten_repeats = 0;
        self.buckets.clear();
        self.had_earlier = false;
        if let Some(file) = &mut self.file {
            file.clear();
        }
        self.append(Level::Info, "brulion.app", "Log cleared", now);
    }

    /// The log as text for sharing: `header` lines, a "----" line, then the files (or the ring
    /// when there is no file sink), redacted once more; at most `max_bytes` (UTF-8, 4 MiB by
    /// default), the newest kept, cut before a line that starts an entry.
    pub fn export_text(&mut self, header: &[&str], max_bytes: i64) -> String {
        self.write_repeats();
        let mut body = match &mut self.file {
            Some(file) => file.read_all(),
            None => {
                let mut body = Vec::new();
                for i in 0..self.ring.len() {
                    body.extend_from_slice(format_line(self.at(i), &self.options.zone).as_bytes());
                    body.push(b'\n');
                }
                body
            }
        };
        let head = format!("{}\n----\n", header.join("\n"));
        let room = usize::try_from((max_bytes - head.len() as i64).max(0)).unwrap_or(usize::MAX);
        let shortened = body.len() > room;
        if shortened {
            // Start at a line that begins an entry (not a continuation line).
            let mut cut = body.len() - room;
            loop {
                cut = match body[cut..].iter().position(|&b| b == b'\n') {
                    Some(nl) => cut + nl + 1,
                    None => body.len(),
                };
                if !(cut < body.len() && body[cut] == b'\t') {
                    break;
                }
            }
            body.drain(..cut);
        }
        let mut text = from_utf8(head.as_bytes());
        if shortened {
            text.push_str("(older entries left out)\n");
        }
        text += &self.registry.redact(&from_utf8(&body));
        text
    }

    /// "session end" line + flush (the application quits). Idempotent.
    pub fn end_session(&mut self, now: i64) {
        if std::mem::replace(&mut self.session_ended, true) {
            return;
        }
        // Stored directly (bypassing the Info token bucket) so a burst before quit never drops
        // the closing marker and triggers a false crash warning on the next start.
        self.store(
            Level::Info,
            "brulion.app",
            "=== session end ===".to_owned(),
            now,
        );
        self.flush_file();
    }
}

/// The default `max_bytes` of [`Logger::export_text`].
pub const EXPORT_MAX_BYTES: i64 = 4 * 1024 * 1024;
