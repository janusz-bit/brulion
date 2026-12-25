//! Daily notes as the app and the command line write them (`journals.h`, docs/SYNTAX.md §1, §12):
//! where the note of a day is (also under another name the journal folder accepts), creating it
//! from the journal template, and appending a block to a note.

use std::collections::HashSet;

use brulion_dates::{Now, QtLocale, UiLocale};
use brulion_markdown::templates::{TemplateVars, apply_template};
use brulion_markdown::{
    VaultConfig as DialectConfig, is_encrypted_note_path, journal_date_from_path,
    journal_path_for_date,
};
use brulion_text::{Line, detect_eol, join_lines, split_lines};
use brulion_util::paths;
use brulion_vault::{ChangeSource, Vault, VaultPath, WriteOutcome};
use jiff::civil::{Date, DateTime};

use crate::support::{dialect_config, on_disk, trimmed};

/// A daily note of `date` under any name `journal_date_from_path` accepts (Logseq's
/// "2026_10_14.md", "Journals/" capitalised on another device, an earlier file name format), the
/// configured folder's spelling first; "" when there is none.
pub fn existing_journal(vault: &Vault, date: Date) -> VaultPath {
    let config = vault.config();
    let dialect = dialect_config(config);
    let preferred = if config.journals_folder.is_empty() {
        String::new()
    } else {
        format!("{}/", config.journals_folder)
    };
    let in_preferred = |path: &str| !preferred.is_empty() && path.starts_with(&preferred);
    let mut found = String::new();
    for f in vault.markdown_files() {
        if journal_date_from_path(&f.path, &dialect) != Some(date) {
            continue;
        }
        // Several (e.g. "journals/" and "Journals/"): the configured spelling, else the first.
        if found.is_empty() || (in_preferred(&f.path) && !in_preferred(&found)) {
            found = f.path;
        }
    }
    found
}

/// The file a day's note is.
///
/// A writer has to say what it does with an encrypted day before it gets a path: there is none to
/// write plain text to, neither in the encrypted file nor beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum DayNote {
    /// The Markdown file that is there, or the one that will be created ("" when there can be
    /// none).
    Plain(VaultPath),
    /// The day's page is encrypted as a whole.
    Encrypted(EncryptedDay),
}

impl DayNote {
    /// The file to open or to name. Never the file to write: see [`Self::to_write`].
    pub fn to_open(&self) -> &str {
        match self {
            Self::Plain(path) | Self::Encrypted(EncryptedDay { path }) => path,
        }
    }

    /// The file plain text may be written to.
    pub fn to_write(self) -> Result<VaultPath, EncryptedDay> {
        match self {
            Self::Plain(path) => Ok(path),
            Self::Encrypted(day) => Err(day),
        }
    }
}

/// A day whose page is encrypted, met by a writer of plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptedDay {
    /// The encrypted file (`journals/2026-12-24.mdenc`).
    pub path: VaultPath,
}

impl std::fmt::Display for EncryptedDay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the page of this day is encrypted ({}); nothing was written",
            self.path
        )
    }
}

impl std::error::Error for EncryptedDay {}

/// The day of the encrypted daily note `path`.
fn day_of_encrypted(path: &str, dialect: &DialectConfig) -> Option<Date> {
    if !is_encrypted_note_path(path) {
        return None;
    }
    let (stem, _) = path.rsplit_once('.')?;
    journal_date_from_path(&format!("{stem}.md"), dialect)
}

/// The encrypted note of `date` under any name a daily note may have; `plain` is where its plain
/// file would be.
fn encrypted_journal(vault: &Vault, date: Date, plain: &str) -> Option<EncryptedDay> {
    let config = vault.config();
    let dialect = dialect_config(config);
    let is_of_day = |path: &str| day_of_encrypted(path, &dialect) == Some(date);
    // What a scan found, then the folders a day's file may be in as they are on the disk: a file
    // that just arrived is in no list yet, and has the name its own device gave it.
    let listed = vault.files_where(|f| !f.is_dir && is_of_day(&f.path));
    let mut found: Vec<VaultPath> = listed.into_iter().map(|f| f.path).collect();
    found.retain(|path| on_disk(vault, path));
    if found.is_empty() {
        let folder = paths::dirname(plain);
        found = vault.files_on_disk(folder, is_of_day);
        if folder != config.journals_folder {
            found.extend(vault.files_on_disk(&config.journals_folder, is_of_day));
        }
    }
    // Several: the name a plain file would have, the configured folder's spelling, else the first.
    let stem = paths::strip_markdown_extension(plain);
    let folder = format!("{}/", config.journals_folder);
    let rank = |path: &str| (!path.starts_with(stem), !path.starts_with(&folder));
    found.sort_by(|a, b| (rank(a), a).cmp(&(rank(b), b)));
    let path = found.into_iter().next()?;
    Some(EncryptedDay { path })
}

/// The note of the day `date`, plain or encrypted: its existing file (also one that just arrived on
/// disk and the vault has not listed yet, or one under another accepted name), else where it will
/// be created. Never writes.
///
/// A day that has both files is its plain one: that is the page the journal, the calendar and the
/// links to a date show.
pub fn day_note(vault: &mut Vault, date: Date) -> DayNote {
    let path = journal_file_for(vault, date);
    // (The disk decides: a plain page that was encrypted on another device a moment ago can still
    // be in the vault's list.)
    if path.is_empty() || on_disk(vault, &path) {
        return DayNote::Plain(path);
    }
    match encrypted_journal(vault, date, &path) {
        Some(day) => {
            if !on_disk(vault, &day.path) {
                // In a folder spelled in another Unicode form, which the vault finds by its path
                // once it has listed it.
                vault.rescan();
            }
            DayNote::Encrypted(day)
        }
        None => DayNote::Plain(path),
    }
}

/// The encrypted note of the day `date`, also one beside a plain note of it, which is the page the
/// day has then ([`day_note`]).
pub fn encrypted_note_of(vault: &mut Vault, date: Date) -> Option<EncryptedDay> {
    let plain = journal_file_for(vault, date);
    encrypted_journal(vault, date, &plain)
}

/// The encrypted note of the day whose plain file `path` would be: for a writer that was given a
/// path and is about to create that file. `None` when the file is there or is no day's.
pub fn encrypted_day_at(vault: &mut Vault, path: &str) -> Option<EncryptedDay> {
    if on_disk(vault, path) {
        return None;
    }
    let date = journal_date_from_path(path, &dialect_config(vault.config()))?;
    day_note(vault, date).to_write().err()
}

/// [`encrypted_day_at`] for the many files of an import. The notebook's list and each folder are
/// read once, not again for every file: only a day that has an encrypted page is looked up.
#[derive(Debug)]
pub struct EncryptedDays {
    days: HashSet<Date>,
    /// Folders whose files on the disk are in `days` too.
    folders: HashSet<String>,
}

impl EncryptedDays {
    pub fn new(vault: &Vault) -> Self {
        let dialect = dialect_config(vault.config());
        let listed = vault.files_where(|f| !f.is_dir && is_encrypted_note_path(&f.path));
        let days = listed.iter();
        let days = days.filter_map(|f| day_of_encrypted(&f.path, &dialect));
        let mut found = Self {
            days: days.collect(),
            folders: HashSet::new(),
        };
        found.read_folder(vault, &vault.config().journals_folder, &dialect);
        // (A plain page on the list may have been encrypted elsewhere since it was read.)
        let is_day = |path: &str| journal_date_from_path(path, &dialect).is_some();
        for day in vault.files_where(|f| !f.is_dir && is_day(&f.path)) {
            found.read_folder(vault, paths::dirname(&day.path), &dialect);
        }
        found
    }

    fn read_folder(&mut self, vault: &Vault, folder: &str, dialect: &DialectConfig) {
        if self.folders.insert(folder.to_owned()) {
            let files = vault.files_on_disk(folder, is_encrypted_note_path);
            let days = files.iter().filter_map(|f| day_of_encrypted(f, dialect));
            self.days.extend(days);
        }
    }

    /// What [`encrypted_day_at`] says of `path`, the next file to be written.
    pub fn at(&mut self, vault: &mut Vault, path: &str) -> Option<EncryptedDay> {
        let dialect = dialect_config(vault.config());
        // (An encrypted page may be among the imported files.)
        self.days.extend(day_of_encrypted(path, &dialect));
        let date = journal_date_from_path(path, &dialect)?;
        let plain = journal_path_for_date(date, &dialect, QtLocale::C);
        self.read_folder(vault, paths::dirname(&plain), &dialect);
        if !self.days.contains(&date) {
            return None;
        }
        encrypted_day_at(vault, path)
    }
}

/// The plain file of the day `date`: the existing one, else where it would be created. It says
/// nothing about an encrypted page of that day — a writer asks [`day_note`]. (Only the habits read
/// it: they look for the encrypted page themselves and then write no line at all.)
pub fn journal_file_for(vault: &mut Vault, date: Date) -> VaultPath {
    let path = journal_path_for_date(date, &dialect_config(vault.config()), QtLocale::C);
    // Also check the disk: a note that just arrived (Syncthing) may not be known yet.
    if vault.exists(&path) || on_disk(vault, &path) {
        return path;
    }
    // The day may have a note under another name the journal folder accepts: Logseq's
    // "2026_10_14.md", "Journals/" capitalised on another device, the previous file name format.
    // Never a second note for the same day next to it.
    let existing = existing_journal(vault, date);
    if existing.is_empty() { path } else { existing }
}

/// The template at `template_path` filled in for a page titled `title` at `when`
/// (`apply_template`: {{date}}, {{weekday}} in `locale`, …); "" when it cannot be read.
pub fn template_text(
    vault: &mut Vault,
    template_path: &str,
    when: DateTime,
    title: &str,
    locale: UiLocale,
) -> String {
    let Some(tpl) = vault.read_text(&paths::normalize(template_path)) else {
        return String::new();
    };
    let vars = TemplateVars {
        now: when,
        title,
        locale,
        end: None,
        variable: None,
    };
    apply_template(&tpl, &vars).text
}

/// The text a new daily note of `date` starts with ([`ensure_journal`]): the journal template
/// filled in for `date` at `now`'s time, else "". Never writes.
pub fn new_journal_text(vault: &mut Vault, date: Date, now: &Now, locale: UiLocale) -> String {
    let tpl = paths::normalize(&vault.config().journal_template);
    if tpl.is_empty() || !vault.exists(&tpl) {
        return String::new();
    }
    let file = journal_file_for(vault, date);
    template_text(
        vault,
        &tpl,
        date.to_datetime(now.datetime.time()),
        paths::page_title(&file),
        locale,
    )
}

/// What [`ensure_journal`] did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EnsuredJournal {
    /// The daily note ("" on failure).
    pub path: VaultPath,
    /// Written now (from the journal template, or empty).
    pub created: bool,
    /// Why it failed (`Vault::error_string`; "" for an invalid date).
    pub error: String,
}

/// Writes `content` to `path` unless a file is there (a note another program creates at the same
/// moment is kept, never overwritten: `write_text_if_unchanged` with an empty expected text).
pub(crate) fn create_unless_there(
    vault: &mut Vault,
    path: String,
    content: &str,
    source: ChangeSource,
) -> EnsuredJournal {
    let mut out = EnsuredJournal::default();
    match vault.write_text_if_unchanged(&path, content, "", source) {
        WriteOutcome::Written => {
            out.created = true;
            out.path = path;
        }
        WriteOutcome::Changed => out.path = path,
        WriteOutcome::Failed => out.error = vault.error_string().to_owned(),
    }
    out
}

/// The daily note of `date`, created from the journal template (filled for `date` at `now`'s
/// time) when missing. A note another program creates at the same moment is kept, never
/// overwritten. A day whose page is encrypted gets no plain one beside it.
pub fn ensure_journal(
    vault: &mut Vault,
    date: Date,
    now: &Now,
    locale: UiLocale,
    source: ChangeSource,
) -> Result<EnsuredJournal, EncryptedDay> {
    let path = day_note(vault, date).to_write()?;
    if path.is_empty() {
        return Ok(EnsuredJournal::default());
    }
    if vault.exists(&path) || on_disk(vault, &path) {
        return Ok(EnsuredJournal {
            path,
            ..EnsuredJournal::default()
        });
    }
    let content = new_journal_text(vault, date, now, locale);
    Ok(create_unless_there(vault, path, &content, source))
}

/// `^\s*[-*+]\s*$` (PCRE2's ASCII `\s`): a line that is an empty bullet.
fn is_empty_bullet(line: &str) -> bool {
    let t = line.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r'));
    matches!(t, "-" | "*" | "+")
}

/// Pure: `content` with `block` (lines joined with "\n") appended as its last block, written with
/// the note's own line ending. Trailing blank lines go, and a template's empty last bullet ("- ")
/// is filled instead of left above the block. Every other byte (a BOM, other line endings) stays.
pub fn append_block(content: &str, block: &str) -> String {
    if trimmed(block).is_empty() {
        return content.to_owned();
    }
    let eol = detect_eol(content).as_str();
    // A template often ends with an empty bullet ("- "): fill that instead of adding below it.
    let mut existing: Vec<Line<'_>> = split_lines(content);
    while existing.last().is_some_and(|l| trimmed(l.text).is_empty()) {
        existing.pop();
    }
    if existing.last().is_some_and(|l| is_empty_bullet(l.text)) {
        existing.pop();
    }
    let mut out = join_lines(&existing);
    if !out.is_empty() && !out.ends_with('\n') && !out.ends_with('\r') {
        out.push_str(eol);
    }
    // A leading BOM survives the trimming above (it is part of the first line's text).
    out.push_str(&block.replace('\r', "").replace('\n', eol));
    out.push_str(eol);
    out
}

/// `^([-*+]|\d+[.)])\s` (ASCII `\s`).
fn starts_with_list_marker(text: &str) -> bool {
    let b = text.as_bytes();
    let marker_len = match b.first() {
        Some(b'-' | b'*' | b'+') => 1,
        Some(b'0'..=b'9') => {
            let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
            if matches!(b.get(digits), Some(b'.' | b')')) {
                digits + 1
            } else {
                return false;
            }
        }
        _ => return false,
    };
    matches!(
        b.get(marker_len),
        Some(b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
    )
}

/// Pure: free text as one block (`captureToJournal`): its first line gets "- " unless it starts
/// with a list marker, further lines are indented by two spaces; blank lines at the edges drop.
/// "" for blank text.
pub fn block_from_text(text: &str) -> String {
    let cleaned = text.replace('\r', "");
    let mut lines: Vec<&str> = cleaned.split('\n').collect();
    while lines.first().is_some_and(|l| trimmed(l).is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| trimmed(l).is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut block = trimmed(lines[0]).to_owned();
    if !starts_with_list_marker(&block) {
        block.insert_str(0, "- ");
    }
    for line in &lines[1..] {
        block.push_str("\n  ");
        block.push_str(trimmed(line));
    }
    block
}
