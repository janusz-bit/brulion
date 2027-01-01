//! `.brulion/config.json` — the vault settings shared between devices (`vaultconfig.h`,
//! docs/SYNTAX.md §1).
//!
//! * [`parse_vault_config`] → [`ParsedVaultConfig`] {config, raw, warnings}: missing keys and
//!   keys with invalid values fall back to the defaults (one warning per invalid value); invalid
//!   JSON or a non-object gives the defaults and a warning. Unknown keys stay in `raw`, so a newer
//!   Brulion on another device keeps its settings when this device saves the file.
//! * [`serialize_vault_config`] writes `raw` with the known keys replaced, indented as
//!   `QJsonDocument::Indented` does (R8: byte for byte).
//! * `weekStartsOn` uses the JavaScript convention of the v1 app (0 = Sunday … 6 = Saturday; 7 is
//!   Sunday too); `journalMode` / `pageMode` are "outline" or "document"; `flashcards` holds the
//!   values that differ from the defaults, its unknown keys kept; `themePage` is written only while
//!   it is set.
//!
//! The notebook's dictionary (`.brulion/dictionary.txt`): [`parse_dictionary`] /
//! [`serialize_dictionary`].
//!
//! # Where it matches Qt on purpose
//!
//! * JSON is read and written by `brulion-qtjson` (`QJsonDocument`): keys in `QString`'s order,
//!   four spaces, a number's `QJsonValue(double)` storage ([`brulion_qtjson::qt_double`]); a
//!   warning quotes the value as compact JSON and an invalid document's
//!   `QJsonParseError::errorString()` and `offset`.
//! * `QString::trimmed()` trims Unicode white space; PCRE2's `\s` (tags split at `[,\s]+`, a tag
//!   with white space refused) and `\d` (the reminder time) are ASCII only; a separator's 40 and a
//!   dictionary word's 100 characters are UTF-16 units; the dictionary sorts by UTF-16 code unit.
//! * `QString::toLower()` (tags), `QString::compare(…, Qt::CaseInsensitive)` (note modes) and
//!   `QString::toDouble()` (numbers the settings field types) are `brulion-util`'s and
//!   `brulion-qt`'s; dates of [`is_usable_journal_format`] are written by `brulion-dates`'
//!   `QLocale::c()` formats.
//! * Checked against the C++ module: `tests/qt_oracle.txt.gz` (18 229 generated inputs).
//!
//! # Differences
//!
//! * `default_reminder_time` is a `jiff` time, always valid: the C++'s invalid `QTime` (written as
//!   the default) cannot be made. A [`NoteMode`] is always one of two (the C++ falls back from a
//!   cast integer). `week_starts_on` is `Qt::DayOfWeek`'s number (1 … 7); another is written as
//!   Monday, as the C++ writes an invalid one.
//! * `QVariantMap` ([`flashcards_settings`], [`apply_flashcards_config`]) is a map of
//!   `brulion-markdown`'s [`Variant`]: `Int` stands for `int` and `qlonglong`; the C++'s algorithm
//!   numbers are `double`s there too.

use std::collections::BTreeMap;

use brulion_markdown::types::NoteMode;
use brulion_markdown::value::Value as Variant;
use brulion_periodic::{Period, PeriodicSettings};
use brulion_qtjson::{JsonFormat, Object, Value, qt_double, to_json};
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use jiff::civil::Time;

/// ".brulion/config.json" — the vault path of the settings file.
pub const VAULT_CONFIG_PATH: &str = ".brulion/config.json";
/// ".brulion/dictionary.txt" — the notebook's personal dictionary.
pub const VAULT_DICTIONARY_PATH: &str = ".brulion/dictionary.txt";
/// ".brulion/profile.toml" — the notebook's declarative plugin profile (data only, never executable approvals).
pub const VAULT_PROFILE_PATH: &str = ".brulion/profile.toml";
/// ".brulion/comments" — the folder of a shared notebook's comments, one file each.
pub const COMMENTS_FOLDER: &str = ".brulion/comments";
/// ".brulion/chats" — persisted AI chat threads, one JSON file per thread, synced across devices.
pub const CHATS_FOLDER: &str = ".brulion/chats";

/// The files of the settings folder a notebook tracks and syncs: its settings, its dictionary, and its declarative plugin profile.
pub const NOTEBOOK_SETTINGS_FILES: [&str; 3] =
    [VAULT_CONFIG_PATH, VAULT_DICTIONARY_PATH, VAULT_PROFILE_PATH];

pub fn is_notebook_settings_file(path: &str) -> bool {
    NOTEBOOK_SETTINGS_FILES.contains(&path)
}

/// The comments folder or a `.md` file right in it.
pub fn is_comment_path(path: &str) -> bool {
    if path == COMMENTS_FOLDER {
        return true;
    }
    let prefix = ".brulion/comments/";
    path.len() > prefix.len() + 3
        && path.starts_with(prefix)
        && path.ends_with(".md")
        && !path[prefix.len()..].contains('/')
}

/// A file of the settings folder (`.brulion`) that is the notebook's, not this device's: its
/// settings and its personal dictionary ([`NOTEBOOK_SETTINGS_FILES`]) and a comment of a shared
/// notebook — a `.md` file right in `.brulion/comments`, hidden and temporary names left out as
/// the comments' store leaves them, never the folder's own name and never a name holding a
/// backslash (which [`paths::normalize`] treats as a separator). Exactly these names: another
/// letter case, another extension or a folder below is something else.
pub fn is_notebook_data_file(path: &str) -> bool {
    is_notebook_settings_file(path)
        || (path != COMMENTS_FOLDER
            && !path.contains('\\')
            && is_comment_path(path)
            && !paths::basename(path).starts_with('.'))
}

/// The persisted AI chats folder or a `.json` thread file right in it (dotfiles / temp files excluded).
pub fn is_chat_thread_path(path: &str) -> bool {
    if path == CHATS_FOLDER {
        return true;
    }
    let prefix = ".brulion/chats/";
    let Some(name) = path.strip_prefix(prefix) else {
        return false;
    };
    name.len() > 5 && !name.starts_with('.') && name.ends_with(".json") && !name.contains('/')
}

/// A persisted AI chat thread the notebook syncs: a `.json` file right in [`CHATS_FOLDER`]
/// ([`is_chat_thread_path`] without the folder's own name), never a hidden or temporary name
/// (the app writes `.<name>.tmp` first), another extension, a folder below, or a name holding a
/// backslash (which [`paths::normalize`] treats as a separator). Brulion's conflict copies
/// (`<id>.conflict-<device>-<stamp>.json`) are such files too.
pub fn is_chat_data_file(path: &str) -> bool {
    path != CHATS_FOLDER && !path.contains('\\') && is_chat_thread_path(path)
}

/// A conflict copy of the notebook's settings ([`VAULT_CONFIG_PATH`]) right in `.brulion`: the
/// file a sync keeps the other side's settings in when the two could not be merged — Brulion's
/// `config.conflict-<device>-<yyyyMMdd>-<HHmmss>[ N].json` (WebDAV sync, GitHub) or Syncthing's
/// `config.sync-conflict-<yyyyMMdd>-<HHmmss>-<DEVICE>.json`. Exactly these names: another letter
/// case, another extension, a copy of a copy, a folder below or a name holding a backslash or a
/// line break is something else. The vault tracks such a copy (it can be read, resolved and
/// trashed) without listing it with the notes or the notebook's data files: no sync, backup or
/// publishing takes it along, it stays on the device until the Sync Center resolves it.
pub fn is_config_conflict_copy(path: &str) -> bool {
    let Some(name) = path.strip_prefix(".brulion/") else {
        return false;
    };
    if name.contains(['/', '\\', '\n']) {
        return false;
    }
    if let Some(copy) = paths::parse_syncthing_conflict(path) {
        return copy.original == VAULT_CONFIG_PATH;
    }
    const MARK: &str = ".conflict-";
    if name.rfind(MARK) != Some("config".len()) {
        return false;
    }
    let Some(rest) = name
        .strip_prefix("config.conflict-")
        .and_then(|rest| rest.strip_suffix(".json"))
    else {
        return false;
    };
    // "<device>-<yyyyMMdd>-<HHmmss>", then perhaps " N" (the unique name Vault::create gives).
    let rest = match rest.rsplit_once(' ') {
        Some((head, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => rest,
    };
    let bytes = rest.as_bytes();
    let n = bytes.len();
    // "-dddddddd-dddddd" after a device name of at least one byte.
    n > 16
        && bytes[n - 16] == b'-'
        && bytes[n - 15..n - 7].iter().all(u8::is_ascii_digit)
        && bytes[n - 7] == b'-'
        && bytes[n - 6..].iter().all(u8::is_ascii_digit)
}

/// `QVariantMap`: what [`flashcards_settings`] gives and [`apply_flashcards_config`] takes —
/// `brulion-markdown`'s [`Variant`]s by key (`QMap`'s order: the keys here are ASCII).
pub type VariantMap = BTreeMap<String, Variant>;

/// The flashcards' settings (the Spaced Repetition plugin's, docs/SYNTAX.md §15).
#[derive(Debug, Clone, PartialEq)]
pub struct FlashcardsConfig {
    /// The tags of decks, lower case without "#"; empty: this device's setting.
    pub tags: Vec<String>,
    pub single_line_separator: String,
    pub single_line_reversed_separator: String,
    pub multiline_separator: String,
    pub multiline_reversed_separator: String,
    /// Empty: a blank line ends a multi-line card.
    pub multiline_end_marker: String,
    /// `==answer==`
    pub cloze_highlights: bool,
    /// `**answer**`
    pub cloze_bold: bool,
    /// `{{answer}}`
    pub cloze_curly: bool,
    /// A card's deck is its note's folder.
    pub folders_as_decks: bool,
    /// The plugin's convertClozePatternsToInputs.
    pub clozes_as_inputs: bool,
    /// The next note to review drawn, not the first.
    pub open_random_note: bool,
    /// The tags of notes reviewed as a whole; empty: "review".
    pub review_tags: Vec<String>,
    pub tags_to_ignore: Vec<String>,
    pub note_tags_to_ignore: Vec<String>,
    /// Folders' paths or globs.
    pub folders_to_ignore: Vec<String>,
    /// The plugin's own cloze patterns.
    pub cloze_patterns: Vec<String>,
    /// A new note's ease (130 … 1000).
    pub base_ease: i32,
    /// Easy's extra factor (1 … 5).
    pub easy_bonus: f64,
    /// Hard's factor of the interval (0.1 … 1).
    pub lapses_interval_change: f64,
    /// Days (1 … 36525).
    pub max_note_interval: i32,
    pub load_balance: bool,
    /// FSRS-6's 21 parameters fitted to the notebook's review log; empty: the defaults.
    pub fsrs_weights: Vec<f64>,
}

impl Default for FlashcardsConfig {
    fn default() -> Self {
        Self {
            tags: Vec::new(),
            single_line_separator: "::".into(),
            single_line_reversed_separator: ":::".into(),
            multiline_separator: "?".into(),
            multiline_reversed_separator: "??".into(),
            multiline_end_marker: String::new(),
            cloze_highlights: true,
            cloze_bold: false,
            cloze_curly: false,
            folders_as_decks: false,
            clozes_as_inputs: false,
            open_random_note: false,
            review_tags: Vec::new(),
            tags_to_ignore: Vec::new(),
            note_tags_to_ignore: Vec::new(),
            folders_to_ignore: Vec::new(),
            cloze_patterns: Vec::new(),
            base_ease: 250,
            easy_bonus: 1.3,
            lapses_interval_change: 0.5,
            max_note_interval: 36525,
            load_balance: true,
            fsrs_weights: Vec::new(),
        }
    }
}

/// The notebook's settings (`VaultConfig` of `types.h`).
#[derive(Debug, Clone, PartialEq)]
pub struct VaultConfig {
    pub journals_folder: String,
    /// Qt QDate format string.
    pub journal_file_format: String,
    pub new_pages_folder: String,
    pub attachments_folder: String,
    pub templates_folder: String,
    pub journal_template: String,
    pub default_reminder_time: Time,
    /// `Qt::DayOfWeek`: 1 = Monday … 7 = Sunday (another number is written as the default).
    pub week_starts_on: u8,
    /// Journal pages without an explicit `brulion:` mode.
    pub journal_mode: NoteMode,
    /// New pages; other pages the content does not decide.
    pub page_mode: NoteMode,
    pub weekly_folder: String,
    pub weekly_file_format: String,
    pub weekly_template: String,
    pub monthly_folder: String,
    pub monthly_file_format: String,
    pub monthly_template: String,
    pub flashcards: FlashcardsConfig,
    /// The notebook's theme page: its vault path, "" none.
    pub theme_page: String,
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self {
            journals_folder: "journals".into(),
            journal_file_format: "yyyy-MM-dd".into(),
            new_pages_folder: String::new(),
            attachments_folder: "assets".into(),
            templates_folder: "templates".into(),
            journal_template: "templates/journal.md".into(),
            default_reminder_time: Time::constant(9, 0, 0, 0),
            week_starts_on: 1,
            journal_mode: NoteMode::Outline,
            page_mode: NoteMode::Document,
            weekly_folder: "journals".into(),
            weekly_file_format: "yyyy-'W'ww".into(),
            weekly_template: "templates/weekly.md".into(),
            monthly_folder: "journals".into(),
            monthly_file_format: "yyyy-MM".into(),
            monthly_template: "templates/monthly.md".into(),
            flashcards: FlashcardsConfig::default(),
            theme_page: String::new(),
        }
    }
}

impl VaultConfig {
    /// The weekly and monthly notes' six fields (`brulion-periodic` takes them).
    pub fn periodic(&self) -> PeriodicSettings {
        PeriodicSettings {
            weekly_folder: self.weekly_folder.clone(),
            weekly_file_format: self.weekly_file_format.clone(),
            weekly_template: self.weekly_template.clone(),
            monthly_folder: self.monthly_folder.clone(),
            monthly_file_format: self.monthly_file_format.clone(),
            monthly_template: self.monthly_template.clone(),
        }
    }
}

/// What [`parse_vault_config`] made of a file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedVaultConfig {
    /// Defaults merged with the valid values of the file.
    pub config: VaultConfig,
    /// The whole JSON object incl. unknown keys ({} when invalid).
    pub raw: Object,
    /// Human-readable problems (English; logged by the Vault).
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------------------------
// Keys
// ---------------------------------------------------------------------------------------------

const VERSION: &str = "version";
const JOURNALS_FOLDER: &str = "journalsFolder";
const JOURNAL_FILE_FORMAT: &str = "journalFileFormat";
const NEW_PAGES_FOLDER: &str = "newPagesFolder";
const ATTACHMENTS_FOLDER: &str = "attachmentsFolder";
const TEMPLATES_FOLDER: &str = "templatesFolder";
const JOURNAL_TEMPLATE: &str = "journalTemplate";
const DEFAULT_REMINDER_TIME: &str = "defaultReminderTime";
const WEEK_STARTS_ON: &str = "weekStartsOn";
const JOURNAL_MODE: &str = "journalMode";
const PAGE_MODE: &str = "pageMode";
const WEEKLY_FOLDER: &str = "weeklyFolder";
const WEEKLY_FILE_FORMAT: &str = "weeklyFileFormat";
const WEEKLY_TEMPLATE: &str = "weeklyTemplate";
const MONTHLY_FOLDER: &str = "monthlyFolder";
const MONTHLY_FILE_FORMAT: &str = "monthlyFileFormat";
const MONTHLY_TEMPLATE: &str = "monthlyTemplate";
const FLASHCARDS: &str = "flashcards";
const THEME_PAGE: &str = "themePage";
const FC_WEIGHTS: &str = "fsrsWeights";

type Fc = FlashcardsConfig;

/// A number of the note-review algorithm: its key, range and whether it is a whole number.
struct AlgorithmNumber {
    key: &'static str,
    min: f64,
    max: f64,
    whole: bool,
    get: fn(&Fc) -> f64,
    set: fn(&mut Fc, f64),
}

impl AlgorithmNumber {
    /// `v` as this number: a JSON number in the range (whole when it must be).
    fn parse(&self, v: &Value) -> Option<f64> {
        if !v.is_double() {
            return None;
        }
        let n = v.to_double();
        if n < self.min || n > self.max || (self.whole && n != n.floor()) {
            return None;
        }
        Some(n)
    }
}

const ALGORITHM_NUMBERS: [AlgorithmNumber; 4] = [
    AlgorithmNumber {
        key: "baseEase",
        min: 130.0,
        max: 1000.0,
        whole: true,
        get: |c| f64::from(c.base_ease),
        set: |c, v| c.base_ease = v as i32,
    },
    AlgorithmNumber {
        key: "easyBonus",
        min: 1.0,
        max: 5.0,
        whole: false,
        get: |c| c.easy_bonus,
        set: |c, v| c.easy_bonus = v,
    },
    AlgorithmNumber {
        key: "lapsesIntervalChange",
        min: 0.1,
        max: 1.0,
        whole: false,
        get: |c| c.lapses_interval_change,
        set: |c, v| c.lapses_interval_change = v,
    },
    AlgorithmNumber {
        key: "maxNoteInterval",
        min: 1.0,
        max: 36525.0,
        whole: true,
        get: |c| f64::from(c.max_note_interval),
        set: |c, v| c.max_note_interval = v as i32,
    },
];

struct TagKey {
    key: &'static str,
    field: fn(&mut Fc) -> &mut Vec<String>,
}
const TAG_KEYS: [TagKey; 4] = [
    TagKey {
        key: "tags",
        field: |c| &mut c.tags,
    },
    TagKey {
        key: "reviewTags",
        field: |c| &mut c.review_tags,
    },
    TagKey {
        key: "tagsToIgnore",
        field: |c| &mut c.tags_to_ignore,
    },
    TagKey {
        key: "noteTagsToIgnore",
        field: |c| &mut c.note_tags_to_ignore,
    },
];

struct TextKey {
    key: &'static str,
    field: fn(&mut Fc) -> &mut String,
    trim: bool,
}
const TEXT_KEYS: [TextKey; 5] = [
    TextKey {
        key: "singleLineSeparator",
        field: |c| &mut c.single_line_separator,
        trim: false,
    },
    TextKey {
        key: "singleLineReversedSeparator",
        field: |c| &mut c.single_line_reversed_separator,
        trim: false,
    },
    TextKey {
        key: "multilineSeparator",
        field: |c| &mut c.multiline_separator,
        trim: true,
    },
    TextKey {
        key: "multilineReversedSeparator",
        field: |c| &mut c.multiline_reversed_separator,
        trim: true,
    },
    TextKey {
        key: "multilineEndMarker",
        field: |c| &mut c.multiline_end_marker,
        trim: true,
    },
];

struct FlagKey {
    key: &'static str,
    field: fn(&mut Fc) -> &mut bool,
}
const FLAG_KEYS: [FlagKey; 7] = [
    FlagKey {
        key: "clozeHighlights",
        field: |c| &mut c.cloze_highlights,
    },
    FlagKey {
        key: "clozeBold",
        field: |c| &mut c.cloze_bold,
    },
    FlagKey {
        key: "clozeCurly",
        field: |c| &mut c.cloze_curly,
    },
    FlagKey {
        key: "foldersAsDecks",
        field: |c| &mut c.folders_as_decks,
    },
    FlagKey {
        key: "loadBalance",
        field: |c| &mut c.load_balance,
    },
    FlagKey {
        key: "clozesAsInputs",
        field: |c| &mut c.clozes_as_inputs,
    },
    FlagKey {
        key: "openRandomNote",
        field: |c| &mut c.open_random_note,
    },
];

/// A setting that is a list of texts: a JSON array of strings, or one text split at `separator`.
struct ListKey {
    key: &'static str,
    field: fn(&mut Fc) -> &mut Vec<String>,
    separator: char,
}
const LIST_KEYS: [ListKey; 2] = [
    ListKey {
        key: "foldersToIgnore",
        field: |c| &mut c.folders_to_ignore,
        separator: ',',
    },
    ListKey {
        key: "clozePatterns",
        field: |c| &mut c.cloze_patterns,
        separator: '\n',
    },
];

/// Reads a field through its `&mut` accessor without changing it.
fn peek<T: Clone>(c: &Fc, field: fn(&mut Fc) -> &mut T) -> T {
    let mut copy = c.clone();
    field(&mut copy).clone()
}

// ---------------------------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------------------------

/// PCRE2's `\s` without Unicode properties (Qt's `QRegularExpression` default): ASCII white space.
fn is_pcre_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r')
}

/// `QString::trimmed()`.
fn trimmed(s: &str) -> &str {
    s.trim()
}

fn path_value(v: &Value) -> Option<String> {
    v.as_str().map(paths::normalize)
}

/// A theme page: a Markdown file's vault path, "" none.
fn theme_page_value(v: &Value) -> Option<String> {
    let path = paths::normalize(v.as_str()?);
    if !path.is_empty() && (!paths::is_markdown(&path) || paths::is_ignored(&path)) {
        return None;
    }
    Some(path)
}

fn format_value(v: &Value) -> Option<String> {
    let format = trimmed(v.as_str()?);
    is_usable_journal_format(format).then(|| format.to_string())
}

fn period_format_value(v: &Value, period: Period) -> Option<String> {
    let format = trimmed(v.as_str()?);
    brulion_periodic::is_usable_format(period, format).then(|| format.to_string())
}

/// `^(\d{1,2}):(\d{2})$` of the trimmed text (ASCII digits; `$` may stand before a final "\n",
/// which trimming has removed), a valid `QTime`.
fn time_value(v: &Value) -> Option<Time> {
    let text = trimmed(v.as_str()?);
    let (h, m) = text.split_once(':')?;
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if h.is_empty() || h.len() > 2 || m.len() != 2 || !digits(h) || !digits(m) {
        return None;
    }
    Time::new(h.parse().ok()?, m.parse().ok()?, 0, 0).ok()
}

fn week_start_value(v: &Value) -> Option<u8> {
    if !v.is_double() {
        return None;
    }
    let d = v.to_double();
    if d != d.floor() || !(0.0..=7.0).contains(&d) {
        return None;
    }
    let n = d as u8;
    Some(if n == 0 { 7 } else { n })
}

/// "outline" / "document": case-insensitive, surrounding white space ignored.
fn note_mode_value(v: &Value) -> Option<NoteMode> {
    let name = trimmed(v.as_str()?);
    if brulion_qt::eq_ignoring_case(name, "outline") {
        Some(NoteMode::Outline)
    } else if brulion_qt::eq_ignoring_case(name, "document") {
        Some(NoteMode::Document)
    } else {
        None
    }
}

fn note_mode_name(mode: NoteMode) -> &'static str {
    match mode {
        NoteMode::Outline => "outline",
        NoteMode::Document => "document",
    }
}

/// A value as compact JSON (`QJsonDocument` of `[v]` with the brackets stripped).
pub(crate) fn compact_json(v: &Value) -> String {
    let json = to_json(&Value::Array(vec![v.clone()]), JsonFormat::Compact);
    json[1..json.len() - 1].to_string()
}

/// A separator: a text of at most 40 UTF-16 units without a line break (empty: switched off).
fn separator_value(v: &Value, trim: bool) -> Option<String> {
    let text = v.as_str()?;
    if utf16_len(text) > 40 || text.contains(['\n', '\r']) {
        return None;
    }
    Some(if trim { trimmed(text) } else { text }.to_string())
}

/// Splits at runs of `,` and ASCII white space, empty parts left out (`[,\s]+`, SkipEmptyParts).
fn split_tags(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || is_pcre_space(c))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Tags as a JSON array of strings or one text ("flashcards, fiszki").
fn tags_value(v: &Value) -> Option<Vec<String>> {
    let raw = match v {
        Value::String(s) => split_tags(s.as_str()),
        Value::Array(items) => {
            let mut raw = Vec::new();
            for item in items {
                raw.push(item.as_str()?.to_string());
            }
            raw
        }
        _ => return None,
    };
    Some(normalize_flashcard_tags(&raw))
}

/// `parts` trimmed, the empty ones and repeats left out.
fn texts_of<S: AsRef<str>>(parts: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in parts {
        let folder = trimmed(p.as_ref());
        if !folder.is_empty() && !out.iter().any(|o| o == folder) {
            out.push(folder.to_string());
        }
    }
    out
}

fn list_value(v: &Value, separator: char) -> Option<Vec<String>> {
    match v {
        Value::String(s) => Some(texts_of(&s.as_str().split(separator).collect::<Vec<_>>())),
        Value::Array(items) => {
            let mut parts = Vec::new();
            for item in items {
                parts.push(item.as_str()?.to_string());
            }
            Some(texts_of(&parts))
        }
        _ => None,
    }
}

/// FSRS's parameters: `numbers` clipped to FSRS's bounds when they are all 21, none for none.
fn weights_of(numbers: &[Option<f64>]) -> Option<Vec<f64>> {
    if numbers.is_empty() {
        return Some(Vec::new());
    }
    if numbers.len() != brulion_fsrsfit::PARAM_COUNT {
        return None;
    }
    let mut w = [0.0; brulion_fsrsfit::PARAM_COUNT];
    for (i, n) in numbers.iter().enumerate() {
        match n {
            Some(n) if n.is_finite() => w[i] = *n,
            _ => return None,
        }
    }
    Some(brulion_fsrsfit::clipped(&w).to_vec())
}

fn weights_value(v: &Value) -> Option<Vec<f64>> {
    let items = v.as_array()?;
    let numbers: Vec<Option<f64>> = items
        .iter()
        .map(|n| n.is_double().then(|| n.to_double()))
        .collect();
    weights_of(&numbers)
}

fn assigned<T>(field: &mut T, value: Option<T>) -> bool {
    match value {
        Some(v) => {
            *field = v;
            true
        }
        None => false,
    }
}

/// The value `v` of the flashcard setting `key` into `fc`: true, false when it is no such value
/// (the default stays), `None` for a key this version does not know (kept in the file).
fn read_flashcard_key(fc: &mut Fc, key: &str, v: &Value) -> Option<bool> {
    if let Some(t) = TAG_KEYS.iter().find(|t| t.key == key) {
        return Some(assigned((t.field)(fc), tags_value(v)));
    }
    if let Some(t) = TEXT_KEYS.iter().find(|t| t.key == key) {
        return Some(assigned((t.field)(fc), separator_value(v, t.trim)));
    }
    if let Some(f) = FLAG_KEYS.iter().find(|f| f.key == key) {
        return Some(assigned(
            (f.field)(fc),
            match v {
                Value::Bool(b) => Some(*b),
                _ => None,
            },
        ));
    }
    if let Some(n) = ALGORITHM_NUMBERS.iter().find(|n| n.key == key) {
        let value = n.parse(v);
        if let Some(value) = value {
            (n.set)(fc, value);
        }
        return Some(value.is_some());
    }
    if key == FC_WEIGHTS {
        return Some(assigned(&mut fc.fsrs_weights, weights_value(v)));
    }
    if let Some(l) = LIST_KEYS.iter().find(|l| l.key == key) {
        return Some(assigned((l.field)(fc), list_value(v, l.separator)));
    }
    None
}

fn invalid(key: &str, v: &Value) -> String {
    format!("Invalid value for \"{key}\": {}", compact_json(v))
}

/// The "flashcards" object into `out.config.flashcards`; an invalid value is a warning and the
/// default.
fn merge_flashcards(out: &mut ParsedVaultConfig) {
    let Some(value) = out.raw.get(FLASHCARDS).cloned() else {
        return;
    };
    let Some(o) = value.as_object() else {
        out.warnings.push(invalid(FLASHCARDS, &value));
        return;
    };
    for (key, v) in o.iter() {
        if read_flashcard_key(&mut out.config.flashcards, key.as_str(), v) == Some(false) {
            out.warnings.push(format!(
                "Invalid value for \"{FLASHCARDS}.{}\": {}",
                key.as_str(),
                compact_json(v)
            ));
        }
    }
}

/// The values of `c` that differ from the defaults, as the "flashcards" object (empty: none).
fn flashcards_object(c: &Fc) -> Object {
    let d = Fc::default();
    let mut o = Object::new();
    for t in &TAG_KEYS {
        let tags = normalize_flashcard_tags(&peek(c, t.field));
        if !tags.is_empty() {
            o.insert(t.key, string_array(&tags));
        }
    }
    for t in &TEXT_KEYS {
        let ok = separator_value(&Value::from(peek(c, t.field)), t.trim);
        if let Some(ok) = ok
            && ok != peek(&d, t.field)
        {
            o.insert(t.key, ok);
        }
    }
    for f in &FLAG_KEYS {
        let v = peek(c, f.field);
        if v != peek(&d, f.field) {
            o.insert(f.key, v);
        }
    }
    for n in &ALGORITHM_NUMBERS {
        let v = (n.get)(c);
        if v != (n.get)(&d) {
            o.insert(n.key, qt_double(v));
        }
    }
    if !c.fsrs_weights.is_empty() {
        o.insert(
            FC_WEIGHTS,
            Value::Array(c.fsrs_weights.iter().map(|&w| qt_double(w)).collect()),
        );
    }
    for l in &LIST_KEYS {
        let list = texts_of(&peek(c, l.field));
        if !list.is_empty() {
            o.insert(l.key, string_array(&list));
        }
    }
    o
}

fn string_array(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| Value::from(s.as_str())).collect())
}

/// `key` is a flashcard setting of this version.
fn is_flashcard_key(key: &str) -> bool {
    TAG_KEYS.iter().any(|t| t.key == key)
        || TEXT_KEYS.iter().any(|t| t.key == key)
        || FLAG_KEYS.iter().any(|f| f.key == key)
        || ALGORITHM_NUMBERS.iter().any(|n| n.key == key)
        || key == FC_WEIGHTS
        || LIST_KEYS.iter().any(|l| l.key == key)
}

/// The keys of a file's "flashcards" object this version does not know, kept as they are.
fn unknown_flashcard_keys(fc: &Object) -> Object {
    let mut out = fc.clone();
    let known: Vec<String> = fc
        .keys()
        .filter(|k| is_flashcard_key(k))
        .map(str::to_string)
        .collect();
    for k in known {
        out.remove(&k);
    }
    out
}

/// Sets a field from `key` of `out.raw` through `parse`, or records a warning.
fn merge_key<T>(
    out: &mut ParsedVaultConfig,
    key: &str,
    parse: impl Fn(&Value) -> Option<T>,
    set: impl FnOnce(&mut VaultConfig, T),
) {
    let Some(v) = out.raw.get(key).cloned() else {
        return;
    };
    match parse(&v) {
        Some(value) => set(&mut out.config, value),
        None => out.warnings.push(invalid(key, &v)),
    }
}

// ---------------------------------------------------------------------------------------------
// The dictionary
// ---------------------------------------------------------------------------------------------

const MAX_DICTIONARY_WORD: usize = 100;

/// The words of a dictionary file: one per line, trimmed, blank lines, duplicates and lines over
/// 100 UTF-16 units left out, sorted by code unit (letter case counts).
pub fn parse_dictionary(text: &str) -> Vec<String> {
    let mut words: Vec<String> = text
        .split('\n')
        .map(trimmed)
        .filter(|w| !w.is_empty() && utf16_len(w) <= MAX_DICTIONARY_WORD)
        .map(str::to_string)
        .collect();
    words.sort_by(|a, b| crate::types::qstring_cmp(a, b));
    words.dedup();
    words
}

/// `words` as a dictionary file: [`parse_dictionary`]'s rules, one word per line ending in "\n".
pub fn serialize_dictionary<S: AsRef<str>>(words: &[S]) -> String {
    let joined = words
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<_>>()
        .join("\n");
    parse_dictionary(&joined)
        .into_iter()
        .map(|w| w + "\n")
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------------------------

/// True when `format` (Qt QDate format) gives distinct names for distinct days, months and years.
pub fn is_usable_journal_format(format: &str) -> bool {
    use brulion_dates::qt_format::{QtLocale, format_date};
    if trimmed(format).is_empty() {
        return false;
    }
    let base = jiff::civil::date(2026, 1, 2);
    let name = format_date(base, format, QtLocale::C);
    let other = |d: jiff::civil::Date| format_date(d, format, QtLocale::C);
    name != other(jiff::civil::date(2026, 1, 3))
        && name != other(jiff::civil::date(2026, 2, 2))
        && name != other(jiff::civil::date(2027, 1, 2))
}

/// Parse config.json text (a leading UTF-8 BOM is ignored).
pub fn parse_vault_config(json: &[u8]) -> ParsedVaultConfig {
    let mut out = ParsedVaultConfig::default();
    let json = json.strip_prefix(b"\xef\xbb\xbf").unwrap_or(json);
    let doc = match brulion_qtjson::parse(json) {
        Ok(doc) => doc,
        Err(error) => {
            out.warnings.push(format!(
                "Invalid JSON in {VAULT_CONFIG_PATH}: {} (offset {})",
                error.error_string(),
                error.offset
            ));
            return out;
        }
    };
    let Value::Object(raw) = doc else {
        out.warnings
            .push(format!("{VAULT_CONFIG_PATH} must contain a JSON object"));
        return out;
    };
    out.raw = raw;
    merge_key(
        &mut out,
        VERSION,
        |v| (v.is_double() && v.to_double() == 1.0).then_some(()),
        |_, ()| {},
    );
    merge_key(&mut out, JOURNALS_FOLDER, path_value, |c, v| {
        c.journals_folder = v
    });
    merge_key(&mut out, JOURNAL_FILE_FORMAT, format_value, |c, v| {
        c.journal_file_format = v
    });
    merge_key(&mut out, NEW_PAGES_FOLDER, path_value, |c, v| {
        c.new_pages_folder = v
    });
    merge_key(&mut out, ATTACHMENTS_FOLDER, path_value, |c, v| {
        c.attachments_folder = v
    });
    merge_key(&mut out, TEMPLATES_FOLDER, path_value, |c, v| {
        c.templates_folder = v
    });
    merge_key(&mut out, JOURNAL_TEMPLATE, path_value, |c, v| {
        c.journal_template = v
    });
    merge_key(&mut out, DEFAULT_REMINDER_TIME, time_value, |c, v| {
        c.default_reminder_time = v
    });
    merge_key(&mut out, WEEK_STARTS_ON, week_start_value, |c, v| {
        c.week_starts_on = v
    });
    merge_key(&mut out, JOURNAL_MODE, note_mode_value, |c, v| {
        c.journal_mode = v
    });
    merge_key(&mut out, PAGE_MODE, note_mode_value, |c, v| c.page_mode = v);
    // Weekly and monthly notes: next to the daily ones unless their folder is set.
    out.config.weekly_folder = out.config.journals_folder.clone();
    out.config.monthly_folder = out.config.journals_folder.clone();
    merge_key(&mut out, WEEKLY_FOLDER, path_value, |c, v| {
        c.weekly_folder = v
    });
    merge_key(
        &mut out,
        WEEKLY_FILE_FORMAT,
        |v| period_format_value(v, Period::Week),
        |c, v| c.weekly_file_format = v,
    );
    merge_key(&mut out, WEEKLY_TEMPLATE, path_value, |c, v| {
        c.weekly_template = v
    });
    merge_key(&mut out, MONTHLY_FOLDER, path_value, |c, v| {
        c.monthly_folder = v
    });
    merge_key(
        &mut out,
        MONTHLY_FILE_FORMAT,
        |v| period_format_value(v, Period::Month),
        |c, v| c.monthly_file_format = v,
    );
    merge_key(&mut out, MONTHLY_TEMPLATE, path_value, |c, v| {
        c.monthly_template = v
    });
    merge_flashcards(&mut out);
    merge_key(&mut out, THEME_PAGE, theme_page_value, |c, v| {
        c.theme_page = v
    });
    out
}

/// The known keys of `config` (normalised; invalid values replaced by the defaults).
pub fn vault_config_to_json(config: &VaultConfig) -> Object {
    let defaults = VaultConfig::default();
    let format = trimmed(&config.journal_file_format);
    let time = config.default_reminder_time;
    let week_start = if (1..=7).contains(&config.week_starts_on) {
        config.week_starts_on
    } else {
        defaults.week_starts_on
    };
    let periodic = config.periodic();
    let mut o = Object::new();
    o.insert(VERSION, 1i64);
    o.insert(JOURNALS_FOLDER, paths::normalize(&config.journals_folder));
    o.insert(
        JOURNAL_FILE_FORMAT,
        if is_usable_journal_format(format) {
            format.to_string()
        } else {
            defaults.journal_file_format.clone()
        },
    );
    o.insert(NEW_PAGES_FOLDER, paths::normalize(&config.new_pages_folder));
    o.insert(
        ATTACHMENTS_FOLDER,
        paths::normalize(&config.attachments_folder),
    );
    o.insert(TEMPLATES_FOLDER, paths::normalize(&config.templates_folder));
    o.insert(JOURNAL_TEMPLATE, paths::normalize(&config.journal_template));
    o.insert(
        DEFAULT_REMINDER_TIME,
        format!("{:02}:{:02}", time.hour(), time.minute()),
    );
    o.insert(
        WEEK_STARTS_ON,
        i64::from(if week_start == 7 { 0 } else { week_start }),
    );
    o.insert(JOURNAL_MODE, note_mode_name(config.journal_mode));
    o.insert(PAGE_MODE, note_mode_name(config.page_mode));
    o.insert(WEEKLY_FOLDER, paths::normalize(&config.weekly_folder));
    o.insert(
        WEEKLY_FILE_FORMAT,
        brulion_periodic::file_format(Period::Week, &periodic),
    );
    o.insert(WEEKLY_TEMPLATE, paths::normalize(&config.weekly_template));
    o.insert(MONTHLY_FOLDER, paths::normalize(&config.monthly_folder));
    o.insert(
        MONTHLY_FILE_FORMAT,
        brulion_periodic::file_format(Period::Month, &periodic),
    );
    o.insert(MONTHLY_TEMPLATE, paths::normalize(&config.monthly_template));
    let flashcards = flashcards_object(&config.flashcards);
    if !flashcards.is_empty() {
        o.insert(FLASHCARDS, flashcards);
    }
    let theme = paths::normalize(&config.theme_page);
    if !theme.is_empty() && paths::is_markdown(&theme) {
        o.insert(THEME_PAGE, theme);
    }
    o
}

/// `raw` with the known keys replaced by `config`'s values, as indented JSON ending in "\n".
pub fn serialize_vault_config(config: &VaultConfig, raw: &Object) -> Vec<u8> {
    let mut out = raw.clone();
    let known = vault_config_to_json(config);
    out.remove(THEME_PAGE); // written only while there is one
    for (key, value) in known.iter() {
        out.insert(key.clone(), value.clone());
    }
    // "flashcards" holds only what differs from the defaults; its keys this version does not know
    // stay, and the file's own object stays when it is none (a file the user broke is theirs).
    let mine = flashcards_object(&config.flashcards);
    match raw.get(FLASHCARDS) {
        None | Some(Value::Object(_)) => {
            let mut fc = match raw.get(FLASHCARDS) {
                Some(Value::Object(o)) => unknown_flashcard_keys(o),
                _ => Object::new(),
            };
            for (key, value) in mine.iter() {
                fc.insert(key.clone(), value.clone());
            }
            if fc.is_empty() {
                out.remove(FLASHCARDS);
            } else {
                out.insert(FLASHCARDS, fc);
            }
        }
        Some(_) => {
            if !mine.is_empty() {
                out.insert(FLASHCARDS, mine);
            }
        }
    }
    to_json(&Value::Object(out), JsonFormat::Indented).into_bytes()
}

/// True when every field of `a` equals the one of `b`.
pub fn same_vault_config(a: &VaultConfig, b: &VaultConfig) -> bool {
    a == b
}

/// `tags` as the flashcards' tags: without "#", lower case, no white space inside, no duplicates.
pub fn normalize_flashcard_tags<S: AsRef<str>>(tags: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let t = trimmed(tag.as_ref()).trim_start_matches('#');
        let t = brulion_util::unicode::to_lower(trimmed(t));
        if !t.is_empty() && !t.contains(is_pcre_space) && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// `v` as a number: a number, or a text of one as a settings field types it ("1,3" or "1.3").
fn number_of(v: &Variant) -> Option<f64> {
    match v {
        Variant::Int(n) => Some(*n as f64),
        Variant::Double(d) => Some(*d),
        Variant::String(s) => brulion_qt::to_double(&trimmed(s).replace(',', ".")),
        _ => None,
    }
}

/// `QVariant::toStringList()` of a list.
fn variant_strings(v: &Variant) -> Vec<String> {
    match v {
        Variant::StringList(l) => l.clone(),
        Variant::List(items) => items.iter().map(Variant::to_qstring).collect(),
        _ => Vec::new(),
    }
}

/// `v` as the setting `key` of `c` (QML's and the command line's values); false when `key` is
/// none or `v` is no value of it.
fn apply_flashcard_key(c: &mut Fc, key: &str, v: &Variant) -> bool {
    if let Some(t) = TAG_KEYS.iter().find(|t| t.key == key) {
        let json = match v {
            Variant::String(s) => Value::from(s.as_str()),
            Variant::StringList(l) => string_array(l),
            _ => return false,
        };
        return assigned((t.field)(c), tags_value(&json));
    }
    if key == FC_WEIGHTS {
        let numbers: Vec<Option<f64>> = match v {
            Variant::String(s) => s
                .split(|ch: char| ch == ',' || ch == ';' || is_pcre_space(ch))
                .filter(|w| !w.is_empty())
                .map(|w| number_of(&Variant::String(w.to_string())))
                .collect(),
            Variant::List(items) => items.iter().map(number_of).collect(),
            _ => return false,
        };
        return assigned(&mut c.fsrs_weights, weights_of(&numbers));
    }
    if let Some(l) = LIST_KEYS.iter().find(|l| l.key == key) {
        let parts = match v {
            Variant::String(s) => s.split(l.separator).map(str::to_string).collect(),
            Variant::StringList(_) | Variant::List(_) => variant_strings(v),
            _ => return false,
        };
        *(l.field)(c) = texts_of(&parts);
        return true;
    }
    if TEXT_KEYS.iter().any(|t| t.key == key) {
        return matches!(v, Variant::String(s) if read_flashcard_key(c, key, &Value::from(s.as_str())) == Some(true));
    }
    if FLAG_KEYS.iter().any(|f| f.key == key) {
        return matches!(v, Variant::Bool(b) if read_flashcard_key(c, key, &Value::Bool(*b)) == Some(true));
    }
    let number = number_of(v);
    ALGORITHM_NUMBERS.iter().any(|n| n.key == key)
        && number.is_some_and(|n| read_flashcard_key(c, key, &qt_double(n)) == Some(true))
}

/// Sets the keys of `values` (the "flashcards" object's) in `config`. False, with `config`
/// unchanged, for an unknown key or a value that cannot be used.
pub fn apply_flashcards_config(config: &mut FlashcardsConfig, values: &VariantMap) -> bool {
    let mut c = config.clone();
    for (key, value) in values {
        if !apply_flashcard_key(&mut c, key, value) {
            return false;
        }
    }
    *config = c;
    true
}

/// The notebook's flashcard settings as the flashcards extension takes them: tags (one text, only
/// when the notebook sets any) and the plugin's card settings.
pub fn flashcards_settings(c: &FlashcardsConfig) -> VariantMap {
    let mut m = VariantMap::new();
    for t in &TEXT_KEYS {
        m.insert(t.key.into(), Variant::String(peek(c, t.field)));
    }
    for f in &FLAG_KEYS {
        m.insert(f.key.into(), Variant::Bool(peek(c, f.field)));
    }
    for n in &ALGORITHM_NUMBERS {
        m.insert(n.key.into(), Variant::Double((n.get)(c)));
    }
    for t in &TAG_KEYS {
        let tags = normalize_flashcard_tags(&peek(c, t.field));
        if !tags.is_empty() {
            m.insert(t.key.into(), Variant::String(tags.join(", ")));
        }
    }
    for l in &LIST_KEYS {
        let list = texts_of(&peek(c, l.field));
        if !list.is_empty() {
            m.insert(l.key.into(), Variant::StringList(list));
        }
    }
    if !c.fsrs_weights.is_empty() {
        m.insert(
            FC_WEIGHTS.into(),
            Variant::List(c.fsrs_weights.iter().map(|&w| Variant::Double(w)).collect()),
        );
    }
    m
}
