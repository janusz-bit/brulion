//! Recently used notebooks model (`src/app/shell/recentnotebooks.{h,cpp}`): rows derived from
//! [`AppSettings::recent_vaults`], human-readable paths (`~/...`), localized relative last-opened
//! labels, asynchronous folder availability probing driven by host events, and automatic pruning
//! of vanished temporary folders.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::Path;

use brulion_dates::{DateSpec, UiLocale, add_days, format_date_short, format_human};
use jiff::civil::{Date, DateTime, Time};

use crate::appsettings::AppSettings;

pub const AVAILABILITY_CHECKING: &str = "checking";
pub const AVAILABILITY_AVAILABLE: &str = "available";
pub const AVAILABILITY_MISSING: &str = "missing";
pub const AVAILABILITY_UNREACHABLE: &str = "unreachable";

/// Default folder-probe timeout in milliseconds (4 seconds).
pub const DEFAULT_TIMEOUT_MS: i32 = 4000;

/// One row of the recent notebooks list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentRow {
    /// Cleaned notebook folder path (forward slashes).
    pub path: String,
    /// Display name (stored name, or folder basename; empty if path is `/`).
    pub name: String,
    /// ISO local date-time string as stored (`""` when unknown).
    pub last_opened: String,
    /// `""` | `"checking"` | `"available"` | `"missing"` | `"unreachable"`.
    pub state: String,
    /// Whether the folder lives under one of the temporary roots.
    pub temporary: bool,
}

/// Request emitted to the host to probe a notebook folder off the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentProbeRequest {
    pub path: String,
    pub generation: u64,
}

/// Model and scheduling events emitted by [`RecentNotebooks`], drained with
/// [`RecentNotebooks::take_events`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecentEvent {
    CountChanged,
    StatesChanged,
    DataChanged { first: usize, last: usize },
    RowsRemoved { first: usize, last: usize },
    ModelReset,
    StartProbes(Vec<RecentProbeRequest>),
    StartTimeout(i32),
    StopTimeout,
}

struct AssumePredicate(Box<dyn Fn(&str) -> bool + Send>);

impl fmt::Debug for AssumePredicate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AssumePredicate(..)")
    }
}

/// Recent notebooks list model backed by [`AppSettings`].
#[derive(Debug)]
pub struct RecentNotebooks {
    rows: Vec<RecentRow>,
    running: BTreeMap<String, u64>,
    next_generation: u64,
    assume_available: Option<AssumePredicate>,
    language: String,
    home: String,
    temporary_roots: Vec<String>,
    timeout_ms: i32,
    checks_started: bool,
    on_browser: bool,
    on_windows: bool,
    events: Vec<RecentEvent>,
}

impl RecentNotebooks {
    /// Builds the model from `settings`'s current recent vaults without starting probes yet.
    pub fn new(settings: &AppSettings) -> Self {
        let mut this = Self {
            rows: Vec::new(),
            running: BTreeMap::new(),
            next_generation: 0,
            assume_available: None,
            language: "en".to_owned(),
            home: String::new(),
            temporary_roots: default_temporary_roots(),
            timeout_ms: DEFAULT_TIMEOUT_MS,
            checks_started: false,
            on_browser: false,
            on_windows: cfg!(windows),
            events: Vec::new(),
        };
        this.reload(settings);
        this.events.clear();
        this
    }

    pub fn take_events(&mut self) -> Vec<RecentEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn rows(&self) -> &[RecentRow] {
        &self.rows
    }

    pub fn row(&self, index: usize) -> Option<&RecentRow> {
        self.rows.get(index)
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn unavailable_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| r.state == AVAILABILITY_MISSING || r.state == AVAILABILITY_UNREACHABLE)
            .count()
    }

    pub fn checking(&self) -> bool {
        self.rows
            .iter()
            .any(|r| r.state == AVAILABILITY_CHECKING || r.state.is_empty())
    }

    /// Display name for row `index` (`NameRole`: falls back to `display_path` when name is empty,
    /// e.g. for `/`).
    pub fn row_name(&self, index: usize) -> Option<String> {
        let row = self.rows.get(index)?;
        if row.name.is_empty() {
            Some(display_path_for(&row.path, &self.home, self.on_windows))
        } else {
            Some(row.name.clone())
        }
    }

    /// Display path for row `index` (`DisplayPathRole`).
    pub fn row_display_path(&self, index: usize) -> Option<String> {
        let row = self.rows.get(index)?;
        Some(display_path_for(&row.path, &self.home, self.on_windows))
    }

    /// Formatted last-opened label for row `index` (`LastOpenedTextRole`).
    pub fn row_last_opened_text(&self, index: usize, now: Option<DateTime>) -> Option<String> {
        let row = self.rows.get(index)?;
        let when = parse_iso_datetime(&row.last_opened);
        Some(last_opened_text(when, now, self.locale()))
    }

    pub fn shown_path(&self, path: &str) -> String {
        display_path_for(path, &self.home, self.on_windows)
    }

    pub fn set_language(&mut self, language: &str) {
        let next = brulion_dates::ui_language(language);
        if next == self.language {
            return;
        }
        self.language = next.to_owned();
        if !self.rows.is_empty() {
            self.events.push(RecentEvent::DataChanged {
                first: 0,
                last: self.rows.len() - 1,
            });
        }
    }

    pub fn set_home(&mut self, home: impl Into<String>) {
        let home = home.into();
        if home == self.home {
            return;
        }
        self.home = home;
        if !self.rows.is_empty() {
            self.events.push(RecentEvent::DataChanged {
                first: 0,
                last: self.rows.len() - 1,
            });
        }
    }

    pub fn set_assume_available(&mut self, pred: impl Fn(&str) -> bool + Send + 'static) {
        self.assume_available = Some(AssumePredicate(Box::new(pred)));
    }

    pub fn set_timeout(&mut self, milliseconds: i32) {
        self.timeout_ms = milliseconds.max(1);
    }

    pub fn timeout(&self) -> i32 {
        self.timeout_ms
    }

    pub fn set_temporary_roots(&mut self, roots: Vec<String>) {
        self.temporary_roots = roots;
        for (i, row) in self.rows.iter_mut().enumerate() {
            let temporary = is_under_with_case(&row.path, &self.temporary_roots, self.on_windows);
            if temporary != row.temporary {
                row.temporary = temporary;
                self.events
                    .push(RecentEvent::DataChanged { first: i, last: i });
            }
        }
    }

    /// Browser/WASM mode: notebooks live in IndexedDB so every entry is immediately `"available"`.
    pub fn set_on_browser(&mut self, on_browser: bool) {
        self.on_browser = on_browser;
    }

    /// Overrides Windows path semantics (`\` separator and case-insensitive matching) for tests.
    pub fn set_on_windows(&mut self, on_windows: bool) {
        self.on_windows = on_windows;
    }

    pub fn is_temporary(&self, path: &str) -> bool {
        is_under_with_case(path, &self.temporary_roots, self.on_windows)
    }

    pub fn locale(&self) -> UiLocale {
        brulion_dates::ui_locale_or(&self.language)
    }

    pub fn index_of(&self, path: &str) -> Option<usize> {
        let cleaned = clean_path_for(path, self.on_windows);
        self.rows.iter().position(|r| r.path == cleaned)
    }

    pub fn availability(&self, path: &str) -> &str {
        self.index_of(path)
            .map_or("", |row| self.rows[row].state.as_str())
    }

    /// Synchronizes rows with `settings.recent_vaults()`, emitting incremental row removals when
    /// entries were only removed (preserving order) and scheduling probes for newly added rows if
    /// checks have already started.
    pub fn reload(&mut self, settings: &AppSettings) {
        let stored = settings.recent_vaults();
        let mut next = Vec::with_capacity(stored.len());
        let mut unchecked = Vec::new();

        for entry in stored {
            let path = clean_path_for(&entry.path, self.on_windows);
            if path.is_empty() {
                continue;
            }
            let name = if entry.name.is_empty() {
                file_name_of(&path)
            } else {
                entry.name
            };
            let temporary = self.is_temporary(&path);
            let state = if let Some(known) = self.index_of(&path) {
                self.rows[known].state.clone()
            } else {
                unchecked.push(path.clone());
                if self.checks_started {
                    AVAILABILITY_CHECKING.to_owned()
                } else {
                    String::new()
                }
            };
            next.push(RecentRow {
                path,
                name,
                last_opened: entry.last_opened,
                state,
                temporary,
            });
        }

        let before: Vec<String> = self.rows.iter().map(|r| r.path.clone()).collect();
        let after: Vec<String> = next.iter().map(|r| r.path.clone()).collect();
        let only_removed = after.len() < before.len() && {
            let mut j = 0;
            for p in &before {
                if j < after.len() && after[j] == *p {
                    j += 1;
                }
            }
            j == after.len()
        };

        let old_count = self.rows.len();
        if before == after {
            self.rows = next;
            if !self.rows.is_empty() {
                self.events.push(RecentEvent::DataChanged {
                    first: 0,
                    last: self.rows.len() - 1,
                });
            }
        } else if only_removed {
            for i in (0..before.len()).rev() {
                if after.contains(&before[i]) {
                    continue;
                }
                self.rows.remove(i);
                self.events
                    .push(RecentEvent::RowsRemoved { first: i, last: i });
            }
            self.rows = next;
            if !self.rows.is_empty() {
                self.events.push(RecentEvent::DataChanged {
                    first: 0,
                    last: self.rows.len() - 1,
                });
            }
        } else {
            self.rows = next;
            self.events.push(RecentEvent::ModelReset);
        }

        if old_count != self.rows.len() {
            self.events.push(RecentEvent::CountChanged);
        }
        self.events.push(RecentEvent::StatesChanged);

        if self.checks_started && !unchecked.is_empty() {
            self.check(&unchecked);
        }
    }

    /// Starts checking every listed folder. Returns the probe requests the host should run off the
    /// UI thread (also emitted in [`RecentEvent::StartProbes`]).
    pub fn refresh(&mut self) -> Vec<RecentProbeRequest> {
        self.checks_started = true;
        let mut paths = Vec::with_capacity(self.rows.len());
        for (i, row) in self.rows.iter_mut().enumerate() {
            paths.push(row.path.clone());
            if row.state.is_empty() {
                row.state = AVAILABILITY_CHECKING.to_owned();
                self.events
                    .push(RecentEvent::DataChanged { first: i, last: i });
            }
        }
        self.events.push(RecentEvent::StatesChanged);
        self.check(&paths)
    }

    fn check(&mut self, paths: &[String]) -> Vec<RecentProbeRequest> {
        let mut requests = Vec::new();
        for path in paths {
            let assumed = self.assume_available.as_ref().is_some_and(|f| (f.0)(path));
            if assumed || self.on_browser {
                self.answer_immediate_available(path);
                continue;
            }
            // One check per folder at a time: a hanging share never piles up duplicate probes.
            if self.running.contains_key(path) {
                continue;
            }
            self.next_generation += 1;
            let generation = self.next_generation;
            self.running.insert(path.clone(), generation);
            requests.push(RecentProbeRequest {
                path: path.clone(),
                generation,
            });
        }
        if !requests.is_empty() {
            self.events.push(RecentEvent::StartProbes(requests.clone()));
            self.events.push(RecentEvent::StartTimeout(self.timeout_ms));
        }
        requests
    }

    fn answer_immediate_available(&mut self, path: &str) {
        self.running.remove(path);
        if self.running.is_empty() {
            self.events.push(RecentEvent::StopTimeout);
        }
        if let Some(row) = self.index_of(path)
            && self.rows[row].state != AVAILABILITY_AVAILABLE
        {
            self.rows[row].state = AVAILABILITY_AVAILABLE.to_owned();
            self.events.push(RecentEvent::DataChanged {
                first: row,
                last: row,
            });
            self.events.push(RecentEvent::StatesChanged);
        }
    }

    /// Delivers the host's probe result for `(path, generation)`. Pass `generation = 0` for an
    /// immediate answer that supersedes any running check.
    pub fn answer(&mut self, settings: &mut AppSettings, path: &str, generation: u64, state: &str) {
        if generation != 0 && self.running.get(path).copied() != Some(generation) {
            return;
        }
        self.running.remove(path);
        if self.running.is_empty() {
            self.events.push(RecentEvent::StopTimeout);
        }
        self.set_state(settings, path, state);
    }

    /// Called when the probe timeout elapses: marks every still-waiting folder `"unreachable"`
    /// while keeping its probe in `running` so a late answer still restores `"available"`.
    pub fn timed_out(&mut self, settings: &mut AppSettings) {
        let waiting: Vec<String> = self.running.keys().cloned().collect();
        for path in waiting {
            self.set_state(settings, &path, AVAILABILITY_UNREACHABLE);
        }
    }

    /// Removes `path` from the recent notebooks list in `settings` and updates the model.
    pub fn remove(&mut self, settings: &mut AppSettings, path: &str) {
        let before = settings.recent_vaults().len();
        settings.forget_recent_vault(path);
        if settings.recent_vaults().len() != before {
            self.reload(settings);
        }
    }

    /// Marks `path` as missing after an open attempt failed: drops it immediately if temporary,
    /// otherwise marks it `"missing"`.
    pub fn mark_missing(&mut self, settings: &mut AppSettings, path: &str) {
        let cleaned = clean_path_for(path, self.on_windows);
        self.set_state(settings, &cleaned, AVAILABILITY_MISSING);
    }

    /// Drops every temporary notebook whose folder no longer exists on the real filesystem.
    pub fn drop_vanished_temporary(&mut self, settings: &mut AppSettings) -> usize {
        self.drop_vanished_temporary_with(settings, |path| Path::new(path).is_dir())
    }

    /// Drops every temporary notebook for which `is_dir(path)` returns `false`.
    pub fn drop_vanished_temporary_with(
        &mut self,
        settings: &mut AppSettings,
        is_dir: impl Fn(&str) -> bool,
    ) -> usize {
        let gone: Vec<String> = self
            .rows
            .iter()
            .filter(|r| r.temporary && !is_dir(&r.path))
            .map(|r| r.path.clone())
            .collect();
        for path in &gone {
            settings.forget_recent_vault(path);
        }
        if !gone.is_empty() {
            self.reload(settings);
        }
        gone.len()
    }

    fn set_state(&mut self, settings: &mut AppSettings, path: &str, state: &str) {
        let Some(row) = self.index_of(path) else {
            return;
        };
        if state == AVAILABILITY_MISSING && self.rows[row].temporary {
            let target = self.rows[row].path.clone();
            settings.forget_recent_vault(&target);
            self.reload(settings);
            return;
        }
        if self.rows[row].state == state {
            return;
        }
        self.rows[row].state = state.to_owned();
        self.events.push(RecentEvent::DataChanged {
            first: row,
            last: row,
        });
        self.events.push(RecentEvent::StatesChanged);
    }
}

// ---- Pure helpers -------------------------------------------------------------------------------

fn clean_path_for(path: &str, windows: bool) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let normalized = if windows {
        trimmed.replace('\\', "/")
    } else {
        trimmed.to_owned()
    };
    brulion_qt::clean_path(&normalized)
}

fn to_native_for(path: &str, windows: bool) -> String {
    if windows {
        path.replace('/', "\\")
    } else {
        path.to_owned()
    }
}

fn eq_path(a: &str, b: &str, case_insensitive: bool) -> bool {
    if case_insensitive {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn starts_with_path(haystack: &str, prefix: &str, case_insensitive: bool) -> bool {
    if haystack.len() < prefix.len() {
        return false;
    }
    if !haystack.is_char_boundary(prefix.len()) {
        return false;
    }
    eq_path(&haystack[..prefix.len()], prefix, case_insensitive)
}

/// Returns whether `path` is one of `roots` or inside one (using current platform semantics).
pub fn is_under(path: &str, roots: &[String]) -> bool {
    is_under_with_case(path, roots, cfg!(windows))
}

/// Returns whether `path` is one of `roots` or inside one, with explicit Windows separator and
/// case-insensitivity control.
pub fn is_under_with_case(path: &str, roots: &[String], windows: bool) -> bool {
    let p = clean_path_for(path, windows);
    if p.is_empty() {
        return false;
    }
    roots.iter().any(|raw_root| {
        let root = clean_path_for(raw_root, windows);
        if root.is_empty() || root == "/" {
            return false; // the whole disk is no temporary folder
        }
        eq_path(&p, &root, windows)
            || (p.len() > root.len()
                && starts_with_path(&p, &root, windows)
                && p.as_bytes()[root.len()] == b'/')
    })
}

/// System temporary folders: `std::env::temp_dir()` (and its canonical path) plus `/tmp` and
/// `/var/tmp` outside Windows.
pub fn default_temporary_roots() -> Vec<String> {
    let windows = cfg!(windows);
    let mut roots = Vec::new();
    let temp = std::env::temp_dir();
    if let Some(s) = temp.to_str() {
        let cleaned = clean_path_for(s, windows);
        if !cleaned.is_empty() {
            roots.push(cleaned);
        }
    }
    if let Ok(canon) = fs::canonicalize(&temp)
        && let Some(s) = canon.to_str()
    {
        let cleaned = clean_path_for(s, windows);
        if !cleaned.is_empty() && !roots.contains(&cleaned) {
            roots.push(cleaned);
        }
    }
    if !windows {
        for extra in ["/tmp", "/var/tmp"] {
            let s = extra.to_owned();
            if !roots.contains(&s) {
                roots.push(s);
            }
        }
    }
    roots
}

/// Formats `path` for display: collapses `home` prefix to `~` and converts separators to the
/// platform's native separator.
pub fn display_path(path: &str, home: &str) -> String {
    display_path_for(path, home, cfg!(windows))
}

/// Like [`display_path`], with explicit Windows separator and case-insensitivity control.
pub fn display_path_for(path: &str, home: &str, windows: bool) -> String {
    let mut shown = clean_path_for(path, windows);
    let h = clean_path_for(home, windows);
    if !h.is_empty() && h != "/" {
        if eq_path(&shown, &h, windows) {
            shown = "~".to_owned();
        } else {
            let prefix = format!("{h}/");
            if starts_with_path(&shown, &prefix, windows) {
                shown = format!("~{}", &shown[h.len()..]);
            }
        }
    }
    to_native_for(&shown, windows)
}

/// Formats when a notebook was last opened relative to `now`:
/// `"Today 18:30"`, `"Yesterday 09:12"`, `"Fri, Nov 13"`, `"Oct 17, 2025"`;
/// in Polish `"Dziś 18:30"`, `"Wczoraj 09:12"`, `"Pt 13 lis"`, `"17 paź 2025"`.
/// Returns `""` when `when` is `None`.
pub fn last_opened_text(when: Option<DateTime>, now: Option<DateTime>, locale: UiLocale) -> String {
    let Some(when) = when else {
        return String::new();
    };
    let today = now.map(DateTime::date);
    let day = when.date();
    let text = if let Some(today_date) = today
        && (day == today_date || add_days(today_date, -1) == Some(day))
    {
        let time = Time::new(when.hour(), when.minute(), 0, 0).ok();
        format_human(&DateSpec::new(day, time), locale, Some(today_date))
    } else {
        format_date_short(day, locale, today.map(|d| i32::from(d.year())))
    };
    capitalize_first(&text)
}

/// Probes `path` synchronously on the local filesystem:
/// `"available"` (readable/traversable directory), `"unreachable"` (directory without read/exec
/// permission), or `"missing"` (not present or not a directory).
pub fn probe(path: &str) -> &'static str {
    if path.is_empty() {
        return AVAILABILITY_MISSING;
    }
    let Ok(meta) = fs::metadata(path) else {
        return AVAILABILITY_MISSING;
    };
    if !meta.is_dir() {
        return AVAILABILITY_MISSING;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode();
        let readable = fs::read_dir(path).is_ok();
        let executable = (mode & 0o111) != 0;
        if readable && executable {
            AVAILABILITY_AVAILABLE
        } else {
            AVAILABILITY_UNREACHABLE
        }
    }
    #[cfg(not(unix))]
    {
        if fs::read_dir(path).is_ok() {
            AVAILABILITY_AVAILABLE
        } else {
            AVAILABILITY_UNREACHABLE
        }
    }
}

fn capitalize_first(text: &str) -> String {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(text.len());
    for c in first.to_uppercase() {
        out.push(c);
    }
    out.push_str(chars.as_str());
    out
}

fn file_name_of(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed.rsplit('/').next().unwrap_or("").to_owned()
}

/// Parses an ISO 8601 local date-time string as stored by `AppSettings::add_recent_vault`
/// (`QDateTime::fromString(s, Qt::ISODate)`).
pub(crate) fn parse_iso_datetime(text: &str) -> Option<DateTime> {
    let s = text.trim();
    if !s.is_ascii() || s.len() < 10 {
        return None;
    }
    let date_part = &s[..10];
    let bytes = date_part.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i16 = date_part[0..4].parse().ok()?;
    let month: i8 = date_part[5..7].parse().ok()?;
    let day: i8 = date_part[8..10].parse().ok()?;
    let date = Date::new(year, month, day).ok()?;
    if s.len() == 10 {
        return Some(DateTime::from_parts(date, Time::constant(0, 0, 0, 0)));
    }
    let sep = s.as_bytes()[10];
    if sep != b'T' && sep != b't' && sep != b' ' {
        return None;
    }
    let mut time_part = &s[11..];
    // Strip trailing Z or timezone offset (+HH:MM / -HH:MM / +HHMM / -HHMM).
    if let Some(stripped) = time_part
        .strip_suffix('Z')
        .or_else(|| time_part.strip_suffix('z'))
    {
        time_part = stripped;
    } else if let Some(pos) = time_part.rfind(['+', '-']) {
        let tz = &time_part[pos + 1..];
        if (tz.len() == 5 && tz.as_bytes()[2] == b':') || tz.len() == 4 {
            time_part = &time_part[..pos];
        }
    }
    // Strip optional fractional seconds.
    if let Some((before_dot, frac)) = time_part.split_once('.') {
        if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        time_part = before_dot;
    }
    let parts: Vec<&str> = time_part.split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    let hour: i8 = parts[0].parse().ok()?;
    let minute: i8 = parts[1].parse().ok()?;
    let second: i8 = if parts.len() == 3 {
        parts[2].parse().ok()?
    } else {
        0
    };
    let time = Time::new(hour, minute, second, 0).ok()?;
    Some(DateTime::from_parts(date, time))
}
