//! Journal (daily note) paths (`journal.h`; docs/SYNTAX.md §1): `<journalsFolder>/<journalFileFormat>.md`
//! with Qt `QDate` format strings ("yyyy-MM-dd", "dd.MM.yyyy", "yyyy/MM/yyyy-MM-dd" for nested
//! folders), read and written through [`brulion_dates::qt_format`].
//!
//! # Differences from the C++
//!
//! * The locale is a [`QtLocale`] (C or Polish), the C++'s a `QLocale`; Brulion passes only those.
//! * Dates are `jiff::civil::Date`; "not a journal" is `None`.

use brulion_dates::{Date, QtLocale, qt_format};
use brulion_util::paths;
use brulion_util::unicode::{case_fold_char, is_digit, is_letter};

use crate::types::{VaultConfig, VaultPath};

const DEFAULT_FORMAT: &str = "yyyy-MM-dd";

fn journal_format(config: &VaultConfig) -> &str {
    if config.journal_file_format.is_empty() {
        DEFAULT_FORMAT
    } else {
        &config.journal_file_format
    }
}

/// Split a format on '/' outside 'quoted' literals.
fn split_format_path(format: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut quoted = false;
    let mut start = 0;
    for (i, c) in format.bytes().enumerate() {
        if c == b'\'' {
            quoted = !quoted;
        } else if c == b'/' && !quoted {
            parts.push(&format[start..i]);
            start = i + 1;
        }
    }
    parts.push(&format[start..]);
    parts
}

fn try_parse(text: &str, format: &str, locale: QtLocale) -> Option<Date> {
    qt_format::parse_date(text, format, locale, 2000)
        .filter(|&d| qt_format::format_date(d, format, locale) == text)
}

/// Parse `text` with `format` strictly: the date must format back to exactly `text`. Nested
/// formats are also tried path part by path part (last first).
fn parse_strict(text: &str, format: &str, locale: QtLocale) -> Option<Date> {
    if let Some(d) = try_parse(text, format, locale) {
        return Some(d);
    }
    let format_parts = split_format_path(format);
    let text_parts: Vec<&str> = text.split('/').collect();
    if format_parts.len() < 2 || format_parts.len() != text_parts.len() {
        return None;
    }
    format_parts
        .iter()
        .zip(&text_parts)
        .rev()
        .find_map(|(f, t)| {
            qt_format::parse_date(t, f, locale, 2000)
                .filter(|&d| qt_format::format_date(d, format, locale) == text)
        })
}

/// `QChar::isDigit` / `isLetter` look at one UTF-16 unit: a character outside the BMP is neither.
fn contains_digit(s: &str) -> bool {
    s.chars().any(|c| (c as u32) < 0x10000 && is_digit(c))
}

fn contains_letter(s: &str) -> bool {
    s.chars().any(|c| (c as u32) < 0x10000 && is_letter(c))
}

/// `s` without the prefix `prefix` compared case-insensitively (`startsWith(…, CaseInsensitive)`
/// then `sliced(prefix.size())`), or `None`.
fn strip_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let mut chars = s.chars();
    for p in prefix.chars() {
        if case_fold_char(chars.next()?) != case_fold_char(p) {
            return None;
        }
    }
    Some(chars.as_str())
}

/// Vault path of the daily note for `date`, e.g. "journals/2026-10-14.md". Day and month names
/// in the format are written in `locale` (C = English by default). A format that does not
/// round-trip (it cannot be parsed back to the same date) falls back to "yyyy-MM-dd".
pub fn journal_path_for_date(date: Date, config: &VaultConfig, locale: QtLocale) -> VaultPath {
    let format = journal_format(config);
    let mut name = qt_format::format_date(date, format, locale);
    if name.is_empty() || parse_strict(&name, format, locale) != Some(date) {
        name = qt_format::format_date(date, DEFAULT_FORMAT, QtLocale::C);
    }
    paths::join(&config.journals_folder, &format!("{name}.md"))
}

/// Date of a daily note path, or `None` when `path` is not a journal page: a Markdown file
/// inside `config.journals_folder` (case-insensitive; "" = vault root) whose name parses
/// strictly (exact round trip) with `journal_file_format` or the common "yyyy-MM-dd" /
/// "yyyy_MM_dd". Day and month names may be English or Polish.
pub fn journal_date_from_path(path: &str, config: &VaultConfig) -> Option<Date> {
    let p = paths::normalize(path);
    if !paths::is_markdown(&p) {
        return None;
    }
    let folder = paths::normalize(&config.journals_folder);
    let rel = if folder.is_empty() {
        p.as_str()
    } else {
        strip_prefix_ignore_case(&p, &format!("{folder}/"))?
    };
    let rel = paths::strip_markdown_extension(rel);
    if !contains_digit(rel) {
        return None;
    }
    let mut formats = vec![journal_format(config)];
    for f in [DEFAULT_FORMAT, "yyyy_MM_dd"] {
        if !formats.contains(&f) {
            formats.push(f);
        }
    }
    let mut locales = vec![QtLocale::C];
    if contains_letter(rel) {
        locales.push(QtLocale::Polish);
    }
    formats.iter().find_map(|format| {
        locales.iter().find_map(|&locale| {
            parse_strict(rel, format, locale).filter(|d| (1..=9999).contains(&d.year()))
        })
    })
}

/// The day a wiki-link target names, or `None`: a daily note's name as [`journal_date_from_path`]
/// reads it ("2026-10-13", the vault's journal format such as "13.10.2026"), also with the
/// journals folder or ".md" ("journals/2026-10-13.md"). Display only: the link stays as written.
pub fn journal_date_from_link_target(target: &str, config: &VaultConfig) -> Option<Date> {
    let normalized = paths::normalize(target.trim());
    let t = paths::strip_markdown_extension(&normalized);
    if t.is_empty() || !contains_digit(t) {
        return None;
    }
    let folder = paths::normalize(&config.journals_folder);
    // "journals/2026-10-13" names the note with its folder; "2026-10-13" (how links are written)
    // is a name inside the journals folder.
    if !folder.is_empty()
        && strip_prefix_ignore_case(t, &format!("{folder}/")).is_some()
        && let Some(d) = journal_date_from_path(&format!("{t}.md"), config)
    {
        return Some(d);
    }
    journal_date_from_path(&paths::join(&folder, &format!("{t}.md")), config)
}
