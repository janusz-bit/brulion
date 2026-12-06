//! Daily notes as the app and the command line write them (`journals.h`, docs/SYNTAX.md §1, §12):
//! where the note of a day is (also under another name the journal folder accepts), creating it
//! from the journal template, and appending a block to a note.

use brulion_dates::{Now, QtLocale, UiLocale};
use brulion_markdown::templates::{TemplateVars, apply_template};
use brulion_markdown::{journal_date_from_path, journal_path_for_date};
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

/// The note of the day `date`: its existing file (also one that just arrived on disk and the
/// vault has not listed yet, or one under another accepted name), else where it will be created.
/// Never writes.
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
/// overwritten.
pub fn ensure_journal(
    vault: &mut Vault,
    date: Date,
    now: &Now,
    locale: UiLocale,
    source: ChangeSource,
) -> EnsuredJournal {
    let path = journal_file_for(vault, date);
    if path.is_empty() {
        return EnsuredJournal::default();
    }
    if vault.exists(&path) || on_disk(vault, &path) {
        return EnsuredJournal {
            path,
            ..EnsuredJournal::default()
        };
    }
    let content = new_journal_text(vault, date, now, locale);
    create_unless_there(vault, path, &content, source)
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
