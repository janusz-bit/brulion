//! Narrow host traits (docs/RUST.md R7) and shared helpers for `brulion-app-io`.
//!
//! No Qt, no threads, no async runtime, and no hidden globals live here: vault access, platform
//! file saving/printing, settings storage, HTTP/WebDAV transports, and clocks enter through narrow
//! traits, and controller notifications are collected via `take_events()`.

use std::collections::{HashMap, VecDeque};
use std::fmt;

use brulion_dates::UiLocale;
use brulion_index::VaultIndex;
use brulion_io::paperdoc::{PaperDocument, SharedRenderer};
use brulion_markdown::TagStyles;
use brulion_qurl::Url;
use brulion_text::{fold_key, fold_key_with_map, is_word_char};
use brulion_tr::{arg, translate};
use brulion_util::unicode::is_space;
use brulion_vault::config::VaultConfig;
use brulion_vault::history::HistoryEntry;
use brulion_vault::types::{ChangeSource, FileStat};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

/// Runtime platform flavour (affects picker tips, export saving target, CORS hints).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlatformKind {
    #[default]
    Desktop,
    Android,
    Web,
}

impl PlatformKind {
    pub fn is_mobile(self) -> bool {
        self == PlatformKind::Android
    }

    pub fn is_web(self) -> bool {
        self == PlatformKind::Web
    }

    pub fn is_desktop(self) -> bool {
        self == PlatformKind::Desktop
    }
}

/// Outcome of sending a paper document to the system print flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintOutcome {
    /// Sent to a printer (desktop dialog accepted or printed immediately).
    Printed,
    /// Handed off to the system print UI (Android; completion happens outside Brulion).
    HandedOff,
    /// The user dismissed the print dialog.
    Cancelled,
}

// ---- Browser file picker bookkeeping (`src/platform/pickedfiles.h`) ---------------------------

/// One file returned by the browser's `<input type=file>` picker (`platform::PickedFile`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PickedFile {
    /// Name as the browser reports it (Unicode preserved).
    pub name: String,
    /// Bytes of the file; empty when not read (`too_large` or `over_total`).
    pub data: Vec<u8>,
    pub size: i64,
    /// Above the per-file limit: never read into memory.
    pub too_large: bool,
    /// The pick's total limit was reached before this file: not read (nor any file after it).
    pub over_total: bool,
}

impl PickedFile {
    /// Its bytes are in `data`.
    pub fn is_read(&self) -> bool {
        !self.too_large && !self.over_total
    }
}

/// Bookkeeping of the browser's multi-file picker (`platform::PickCollector`).
///
/// Files above `max_file_bytes` are skipped and reported `too_large`; reading stops at the file
/// that would take the read bytes above `max_total_bytes` (it and every later file: `over_total`).
/// A negative limit disables that bound.
pub struct PickCollector {
    max_bytes: i64,
    max_total_bytes: i64,
    read_bytes: i64,
    stopped: bool,
    files: VecDeque<PickedFile>,
    expected: Option<usize>,
    processed: usize,
    finished: bool,
    result: Option<Vec<PickedFile>>,
}

impl fmt::Debug for PickCollector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PickCollector")
            .field("max_bytes", &self.max_bytes)
            .field("max_total_bytes", &self.max_total_bytes)
            .field("read_bytes", &self.read_bytes)
            .field("stopped", &self.stopped)
            .field("expected", &self.expected)
            .field("processed", &self.processed)
            .field("finished", &self.finished)
            .finish()
    }
}

impl PickCollector {
    pub fn new(max_file_bytes: i64, max_total_bytes: i64) -> Self {
        Self {
            max_bytes: max_file_bytes,
            max_total_bytes,
            read_bytes: 0,
            stopped: false,
            files: VecDeque::new(),
            expected: None,
            processed: 0,
            finished: false,
            result: None,
        }
    }

    /// The picker closed with `count` files chosen (`0`: cancelled).
    pub fn closed(&mut self, count: usize) {
        if self.finished {
            return;
        }
        self.expected = Some(count);
        self.finish_if_complete();
    }

    /// Decide whether to accept the next file of `size` bytes named `name`.
    /// Returns `Some(index)` in the pending buffer queue when accepted, or `None` when skipped.
    pub fn accept(&mut self, size: u64, name: &str) -> Option<usize> {
        if self.finished {
            return None;
        }
        let clamped_size = i64::try_from(size).unwrap_or(i64::MAX);
        if self.stopped {
            self.files.push_back(PickedFile {
                name: name.to_owned(),
                data: Vec::new(),
                size: clamped_size,
                too_large: false,
                over_total: true,
            });
            self.processed += 1;
            self.finish_if_complete();
            return None;
        }
        if self.max_bytes >= 0 && clamped_size > self.max_bytes {
            self.files.push_back(PickedFile {
                name: name.to_owned(),
                data: Vec::new(),
                size: clamped_size,
                too_large: true,
                over_total: false,
            });
            self.processed += 1;
            self.finish_if_complete();
            return None;
        }
        if self.max_total_bytes >= 0 && clamped_size > self.max_total_bytes - self.read_bytes {
            self.stopped = true;
            self.files.push_back(PickedFile {
                name: name.to_owned(),
                data: Vec::new(),
                size: clamped_size,
                too_large: false,
                over_total: true,
            });
            self.processed += 1;
            self.finish_if_complete();
            return None;
        }
        self.read_bytes = self.read_bytes.saturating_add(clamped_size);
        let idx = self.files.len();
        self.files.push_back(PickedFile {
            name: name.to_owned(),
            data: Vec::new(),
            size: clamped_size,
            too_large: false,
            over_total: false,
        });
        Some(idx)
    }

    /// Supply the bytes for the file accepted at `index` (or the last accepted file) and mark it
    /// ready.
    pub fn ready_with(&mut self, index: usize, data: Vec<u8>) {
        if self.finished {
            return;
        }
        if let Some(slot) = self.files.get_mut(index) {
            slot.data = data;
        }
        self.processed += 1;
        self.finish_if_complete();
    }

    /// Mark the last accepted file ready when its bytes were already supplied.
    pub fn ready(&mut self) {
        if self.finished {
            return;
        }
        self.processed += 1;
        self.finish_if_complete();
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    /// Take the completed list of picked files once [`Self::finished`] is true.
    pub fn take_result(&mut self) -> Option<Vec<PickedFile>> {
        self.result.take()
    }

    fn finish_if_complete(&mut self) {
        if self.finished {
            return;
        }
        if let Some(expected) = self.expected
            && self.processed >= expected
        {
            self.finished = true;
            let list: Vec<PickedFile> = self.files.drain(..).collect();
            self.result = Some(list);
        }
    }
}

// ---- Host traits (R7) -------------------------------------------------------------------------

/// Read/write notebook, index, history, and clock access lent to IO controllers.
pub trait WorkspaceHost {
    fn is_open(&self) -> bool;
    fn vault_name(&self) -> String;
    fn vault_root(&self) -> String;
    /// Notebook device-state folder (`<appData>/notebooks/<id>`), or `""` in memory-only mode.
    fn state_dir(&self) -> String;
    /// App data folder (for secrets files in `PublishController`), or `""` in memory-only mode.
    fn app_data_dir(&self) -> String;
    fn config(&self) -> VaultConfig;
    fn files(&self) -> Vec<String>;
    fn file_stats(&self) -> Vec<FileStat> {
        self.files()
            .into_iter()
            .map(|path| {
                let size = self.file_size(&path).unwrap_or(0);
                FileStat::new(path, false, size, 0)
            })
            .collect()
    }
    fn folders(&self) -> Vec<String>;
    fn exists(&self, path: &str) -> bool;
    fn file_size(&self, path: &str) -> Option<i64>;
    fn read_text(&self, path: &str) -> Option<String>;
    fn read_binary(&self, path: &str) -> Option<Vec<u8>>;
    fn write_text(&mut self, path: &str, text: &str, source: ChangeSource) -> Result<(), String>;
    fn write_binary(&mut self, path: &str, data: &[u8], source: ChangeSource)
    -> Result<(), String>;
    fn remove(&mut self, path: &str, source: ChangeSource) -> Result<(), String>;
    fn rename(&mut self, from: &str, to: &str, source: ChangeSource) -> Result<(), String>;
    /// Create a new file without overwriting an existing path (picking `"Name 2.ext"` if taken).
    /// Returns the vault path actually written.
    fn create_binary(
        &mut self,
        path: &str,
        data: &[u8],
        source: ChangeSource,
    ) -> Result<String, String> {
        let existing: Vec<String> = self.files();
        let target = brulion_util::paths::unique_path(path, |candidate| {
            existing
                .iter()
                .any(|p| brulion_qt::eq_ignoring_case(p, candidate))
        });
        self.write_binary(&target, data, source)?;
        Ok(target)
    }
    /// Stream a staged on-disk file into the vault without overwriting an existing path.
    /// Returns the vault path actually written.
    fn create_binary_from_disk(
        &mut self,
        vault_path: &str,
        disk_path: &str,
        source: ChangeSource,
    ) -> Result<String, String> {
        let bytes = std::fs::read(disk_path).map_err(|e| e.to_string())?;
        self.create_binary(vault_path, &bytes, source)
    }
    /// Staging base directory for unpacking large archives during import (`""` = in memory only).
    fn cache_dir(&self) -> String {
        String::new()
    }
    fn list_history(&self, path: &str) -> Vec<HistoryEntry>;
    fn read_history(&self, id: &str) -> Option<String>;
    /// Convert epoch milliseconds to a local wall-clock time (`yyyy-MM-dd HH:mm` for conflict base).
    fn local_time_from_ms(&self, ms: i64) -> DateTime;
    fn index(&self) -> Option<&VaultIndex>;
    fn macro_texts(&self, _paths: &[String]) -> HashMap<String, HashMap<String, String>> {
        HashMap::new()
    }
    fn tag_styles(&self) -> TagStyles {
        TagStyles::new()
    }
    fn picture_cache_read(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }
    fn now_local(&self) -> DateTime;
    fn now_utc_ms(&self) -> i64;
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
    fn ui_locale(&self) -> UiLocale {
        UiLocale::English
    }
    fn locale_name(&self) -> String {
        "en_GB".to_owned()
    }
}

/// Cached / remote web-picture lookup lent to `ExportController`.
pub trait WebPictureHost {
    /// Cached `(bytes, format)` for `url`, if already in the device cache.
    fn cached_picture(&self, _url: &str) -> Option<(Vec<u8>, String)> {
        None
    }
    /// Whether `host` points to this device or its private network.
    fn is_private_host(&self, host: &str) -> bool {
        brulion_webpicture::is_private_host(host)
    }
    /// Request that the host fetch `url` (`force = true` for user-initiated export).
    /// The host notifies the controller later via `ExportController::on_web_picture_changed`.
    fn load_web_picture(&mut self, _url: &str, _force: bool) {}
}

/// Platform operations for saving exports, printing, and document rendering.
pub trait ExportPlatformHost {
    fn platform(&self) -> PlatformKind {
        PlatformKind::Desktop
    }
    fn print_available(&self) -> bool {
        true
    }
    /// Default folder suggested by a save dialog (`Documents` / `Downloads` / home).
    fn default_save_folder(&self) -> String {
        String::new()
    }
    /// Automatic export folder used when no save dialog is shown (e.g. Android Downloads).
    fn export_folder(&self) -> String {
        String::new()
    }
    fn paper_renderer(&self) -> Option<SharedRenderer> {
        None
    }
    fn write_local_file(&mut self, path: &str, data: &[u8]) -> Result<(), String>;
    fn write_document_url(&mut self, url: &str, data: &[u8]) -> Result<(), String>;
    /// Android MediaStore Downloads save: `None` when unsupported (fall back to `export_folder`),
    /// `Some(Ok(display_name))` on success, `Some(Err(message))` on failure.
    fn save_to_downloads(
        &mut self,
        _file_name: &str,
        _mime: &str,
        _data: &[u8],
    ) -> Option<Result<String, String>> {
        None
    }
    fn download_in_browser(
        &mut self,
        file_name: &str,
        mime: &str,
        data: &[u8],
    ) -> Result<(), String>;
    /// Print on desktop (or print-to-PDF test path).
    fn print_document(
        &mut self,
        document: &PaperDocument,
        title: &str,
        pdf_path: Option<&str>,
    ) -> Result<PrintOutcome, String>;
    /// Android system print handoff for a rendered PDF.
    fn print_pdf_bytes(&mut self, _title: &str, _pdf_bytes: &[u8]) -> Result<(), String> {
        Err("System printing is unavailable.".to_owned())
    }
    /// Browser print dialog for a single-HTML export.
    fn print_html_in_browser(&mut self, _html: &[u8]) -> Result<(), String> {
        Err("Browser printing is unavailable.".to_owned())
    }
}

/// Persistent settings seam for Microsoft To Do, Nextcloud, and Syncthing setup.
pub trait IoSettingsHost {
    fn ms_todo_client_id(&self) -> String;
    fn set_ms_todo_client_id(&mut self, value: &str);
    fn ms_todo_authority(&self) -> String;
    fn set_ms_todo_authority(&mut self, value: &str);

    fn nextcloud_enabled(&self) -> bool;
    fn nextcloud_server(&self) -> String;
    fn nextcloud_user(&self) -> String;
    fn nextcloud_folder(&self) -> String;
    fn nextcloud_interval_minutes(&self) -> i32;
    fn nextcloud_device_name(&self) -> String;
    fn nextcloud_password_set(&self) -> bool;
    fn nextcloud_password(&self) -> String;
    fn proposed_nextcloud_folder(&self) -> String;
    /// Path or name of another notebook already syncing `folder` on the saved account (`""` if none).
    fn nextcloud_folder_user(&self, folder: &str) -> String;
    fn set_nextcloud_password(&mut self, password: &str) -> bool;
    fn set_nextcloud_settings(
        &mut self,
        enabled: bool,
        server: &str,
        user: &str,
        folder: &str,
        interval_minutes: i32,
        device_name: &str,
    );
    fn disable_nextcloud_everywhere(&mut self, except_current: bool);

    fn syncthing_url(&self) -> String;
    fn set_syncthing_url(&mut self, url: &str);
    fn syncthing_api_key(&self) -> String;
    fn set_syncthing_api_key(&mut self, key: &str) -> bool;
    fn clear_syncthing_api_key(&mut self) -> bool;
}

// ---- Shared pure helpers ----------------------------------------------------------------------

/// Translate a plural (`numerus="yes"`) message containing `%n` without registering a non-plural
/// `QT_TRANSLATE_NOOP` entry via `tr!` (mirrors `brulion_io::iomsg::plural`).
pub(crate) fn plural(context: &str, text: &str, n: i64) -> String {
    translate(context, text, "").replace("%n", &n.to_string())
}

/// Translate a plural message containing `%n` and one `%1` placeholder.
pub(crate) fn plural_arg1(context: &str, text: &str, n: i64, arg1: &dyn fmt::Display) -> String {
    let base = plural(context, text, n);
    arg(&base, &[arg1])
}

/// Format a byte count in traditional 1024-base units with one decimal place
/// (`QLocale::formattedDataSize(bytes, 1, QLocale::DataSizeTraditionalFormat)`).
pub fn data_size_text(bytes: i64, locale: UiLocale) -> String {
    let magnitude = bytes.unsigned_abs();
    let power = if magnitude == 0 {
        0
    } else {
        (63 - magnitude.leading_zeros() as usize) / 10
    };
    if power == 0 {
        return format!("{bytes} bytes");
    }
    const UNITS: [&str; 6] = ["kB", "MB", "GB", "TB", "PB", "EB"];
    let unit = UNITS[(power - 1).min(UNITS.len() - 1)];
    let scaled = bytes as f64 / 1024f64.powi(power as i32);
    let formatted = format!("{scaled:.1} {unit}");
    if matches!(locale, UiLocale::Polish | UiLocale::German) {
        formatted.replace('.', ",")
    } else {
        formatted
    }
}

/// Build a `file://` URL from a local POSIX path (`QUrl::fromLocalFile`).
pub fn local_file_url(path: &str) -> String {
    let mut url = if path.starts_with('/') {
        Url::new("file:///")
    } else {
        Url::new("file:")
    };
    url.set_path_decoded(path);
    url.to_encoded()
}

/// Format a civil date as `YYYY-MM-DD`.
pub fn format_iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// Format a civil date-time as `YYYY-MM-DD HH:MM`.
pub fn format_date_time_minutes(dt: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute()
    )
}

/// Parse an ISO `YYYY-MM-DD` date strictly.
pub fn parse_iso_date(text: &str) -> Option<Date> {
    let trimmed = text.trim();
    if trimmed.len() != 10 {
        return None;
    }
    let (y, m, d) = brulion_qt::date_from_iso(trimmed)?;
    Date::new(
        i16::try_from(y).ok()?,
        i8::try_from(m).ok()?,
        i8::try_from(d).ok()?,
    )
    .ok()
}

// ---- fzf-like fuzzy matching (`src/app/ui/texthelper.cpp`) ------------------------------------

const SCORE_MATCH: i32 = 16;
const GAP_START: i32 = -3;
const GAP_EXTENSION: i32 = -1;
const BONUS_BOUNDARY: i32 = 8;
const BONUS_CAMEL: i32 = 7;
const BONUS_CONSECUTIVE: i32 = 5;
const FIRST_CHAR_MULTIPLIER: i32 = 2;
const MAX_FUZZY_TEXT_LEN: usize = 1024;
const NEG_INF: i32 = i32::MIN / 4;

/// Result of [`fuzzy_match`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FuzzyMatch {
    /// Positive when matched; `0` when not matched.
    pub score: i32,
    /// Character indices in the original text that matched (ascending, deduplicated).
    pub positions: Vec<usize>,
}

/// One ranked entry returned by [`fuzzy_rank_list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyRanked {
    pub index: usize,
    pub score: i32,
    pub positions: Vec<usize>,
}

fn is_separator(c: char) -> bool {
    !is_word_char(c)
}

fn is_subsequence(needle: &[char], haystack: &[char]) -> bool {
    let mut i = 0;
    for &ch in haystack {
        if i < needle.len() && ch == needle[i] {
            i += 1;
        }
    }
    i == needle.len()
}

/// fzf-like diacritic- and case-insensitive fuzzy match (port of `ui::fuzzyMatch`).
pub fn fuzzy_match(query: &str, text: &str) -> FuzzyMatch {
    let q: Vec<char> = fold_key(query).chars().filter(|&c| !is_space(c)).collect();
    if q.is_empty() {
        return FuzzyMatch {
            score: 1,
            positions: Vec::new(),
        };
    }

    let folded = fold_key_with_map(text);
    let f_items: Vec<(usize, char)> = folded
        .text
        .char_indices()
        .take(MAX_FUZZY_TEXT_LEN)
        .collect();
    let f_chars: Vec<char> = f_items.iter().map(|&(_, c)| c).collect();
    let n = f_chars.len();
    let m = q.len();
    if m > n || !is_subsequence(&q, &f_chars) {
        return FuzzyMatch::default();
    }

    // Map each byte offset in `text` to its char index and char value.
    let mut byte_to_char: HashMap<usize, (usize, char)> = HashMap::new();
    for (ci, (bi, ch)) in text.char_indices().enumerate() {
        byte_to_char.insert(bi, (ci, ch));
    }

    let mut bonus = vec![0i32; n];
    bonus[0] = BONUS_BOUNDARY;
    for j in 1..n {
        let orig_b = folded.to_original(f_items[j].0);
        let prev_b = folded.to_original(f_items[j - 1].0);
        if prev_b == orig_b {
            bonus[j] = bonus[j - 1];
            continue;
        }
        let cur = byte_to_char.get(&orig_b).map_or('\0', |&(_, c)| c);
        let prev = byte_to_char.get(&prev_b).map_or('\0', |&(_, c)| c);
        if is_separator(prev) && !is_separator(cur) {
            bonus[j] = BONUS_BOUNDARY;
        } else if prev.is_lowercase() && cur.is_uppercase() {
            bonus[j] = BONUS_CAMEL;
        } else if !prev.is_ascii_digit() && cur.is_ascii_digit() {
            bonus[j] = BONUS_CAMEL / 2;
        }
    }

    let mut score = vec![NEG_INF; m * n];
    let mut from = vec![-1isize; m * n];
    let at = |i: usize, j: usize| i * n + j;

    for (j, (&fc, &b)) in f_chars.iter().zip(bonus.iter()).enumerate() {
        if fc == q[0] {
            score[at(0, j)] = SCORE_MATCH + b * FIRST_CHAR_MULTIPLIER;
        }
    }
    for (i, &qi) in q.iter().enumerate().skip(1) {
        let mut best = NEG_INF;
        let mut best_k: isize = -1;
        for j in i..n {
            if j >= 2 {
                let extended = if best == NEG_INF {
                    NEG_INF
                } else {
                    best + GAP_EXTENSION
                };
                let prev_score = score[at(i - 1, j - 2)];
                let opened = if prev_score == NEG_INF {
                    NEG_INF
                } else {
                    prev_score + GAP_START
                };
                if opened >= extended {
                    best = opened;
                    best_k = (j - 2) as isize;
                } else {
                    best = extended;
                }
            }
            if f_chars[j] != qi {
                continue;
            }
            let mut candidate = NEG_INF;
            let mut k: isize = -1;
            let consecutive = score[at(i - 1, j - 1)];
            if consecutive != NEG_INF {
                candidate = consecutive + BONUS_CONSECUTIVE;
                k = (j - 1) as isize;
            }
            if best != NEG_INF && best > candidate {
                candidate = best;
                k = best_k;
            }
            if candidate == NEG_INF {
                continue;
            }
            score[at(i, j)] = candidate + SCORE_MATCH + bonus[j];
            from[at(i, j)] = k;
        }
    }

    let mut best_score = NEG_INF;
    let mut best_j: Option<usize> = None;
    for j in (m - 1)..n {
        let s = score[at(m - 1, j)];
        if s > best_score {
            best_score = s;
            best_j = Some(j);
        }
    }
    let Some(mut cur_j) = best_j else {
        return FuzzyMatch::default();
    };

    let mut folded_positions = vec![0usize; m];
    for i in (0..m).rev() {
        folded_positions[i] = cur_j;
        let prev = from[at(i, cur_j)];
        if i > 0 {
            if prev < 0 {
                return FuzzyMatch::default();
            }
            cur_j = prev as usize;
        }
    }

    let mut positions = Vec::with_capacity(m);
    for p in folded_positions {
        let orig_b = folded.to_original(f_items[p].0);
        let orig_c = byte_to_char.get(&orig_b).map_or(0, |&(ci, _)| ci);
        if positions.last().copied() != Some(orig_c) {
            positions.push(orig_c);
        }
    }

    let q_str: String = q.iter().collect();
    if folded.text == q_str {
        best_score += SCORE_MATCH;
    } else if folded.text.starts_with(&q_str) {
        best_score += SCORE_MATCH / 2;
    }
    FuzzyMatch {
        score: best_score.max(1),
        positions,
    }
}

/// Rank `texts` against `query` (port of `ui::fuzzyRankList`).
///
/// An empty/whitespace-only query keeps input order up to `limit` (`0` = unlimited).
pub fn fuzzy_rank_list(
    query: &str,
    texts: &[String],
    limit: usize,
    secondary: &[String],
) -> Vec<FuzzyRanked> {
    struct Entry {
        index: usize,
        score: i32,
        length: usize,
        positions: Vec<usize>,
    }

    let empty_query = query.trim().is_empty();
    let mut ranked: Vec<Entry> = Vec::new();
    for (i, text) in texts.iter().enumerate() {
        if empty_query {
            ranked.push(Entry {
                index: i,
                score: 0,
                length: 0,
                positions: Vec::new(),
            });
            continue;
        }
        let mut matched = fuzzy_match(query, text);
        if let Some(sec) = secondary.get(i)
            && !sec.is_empty()
        {
            let other = fuzzy_match(query, sec);
            if other.score / 2 > matched.score {
                matched = FuzzyMatch {
                    score: other.score / 2,
                    positions: Vec::new(),
                };
            }
        }
        if matched.score > 0 {
            ranked.push(Entry {
                index: i,
                score: matched.score,
                length: text.chars().count(),
                positions: matched.positions,
            });
        }
    }
    if !empty_query {
        ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.length.cmp(&b.length)));
    }
    if limit > 0 && ranked.len() > limit {
        ranked.truncate(limit);
    }
    ranked
        .into_iter()
        .map(|r| FuzzyRanked {
            index: r.index,
            score: r.score,
            positions: r.positions,
        })
        .collect()
}
