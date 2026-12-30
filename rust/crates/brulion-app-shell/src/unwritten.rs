//! Notes that have no file yet: journal days, and the weekly and monthly notes.
//!
//! Such a note has a page before it has a file: the journal shows today, "Go to day" and a link
//! to a date open any day, the palette opens this week's note — and looking at one never makes
//! its file. It reads as what a new note of its kind starts with — its template (the journal's,
//! the week's, the month's) filled in for its day or period, or nothing — and its file is
//! written by the first change (`editor.command`, `page.write`, a property set), the same text
//! `ensure_journal` and `ensure_periodic_note` start a note with.

use std::collections::HashMap;

use brulion_dates::{Now, UiLocale};
use brulion_markdown::journal_date_from_path;
use brulion_notebook::dialect_config;
use brulion_notebook::journals::{day_note, encrypted_day_at, new_journal_text};
use brulion_notebook::periodicnotes::{encrypted_periodic_at, new_periodic_text, periodic_note};
use brulion_periodic::{Period, date_from_path, template_path};
use brulion_util::paths;
use brulion_vault::Vault;
use jiff::civil::Date;

use crate::protocol::RpcError;

/// The text of a note, and whether it is only what the note will start with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteText {
    pub text: String,
    /// No file holds `text` yet: it is the note's starting text, and the first change writes it.
    pub unwritten: bool,
}

/// A note that begins with its first change, by the path its file will have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// The journal's note of a day.
    Day(Date),
    /// The note of a week or a month, by a day of it.
    Period(Period, Date),
}

impl Kind {
    fn of(vault: &Vault, path: &str) -> Option<Self> {
        if let Some(day) = journal_date_from_path(path, &dialect_config(vault.config())) {
            return Some(Self::Day(day));
        }
        let settings = vault.config().periodic();
        [Period::Week, Period::Month]
            .into_iter()
            .find_map(|period| {
                Some(Self::Period(
                    period,
                    date_from_path(period, path, &settings)?,
                ))
            })
    }

    /// Where the note is — also under another name its folder accepts — or will be.
    fn file(self, vault: &mut Vault) -> String {
        match self {
            Self::Day(day) => day_note(vault, day).to_open().to_owned(),
            Self::Period(period, day) => periodic_note(vault, period, day).to_open().to_owned(),
        }
    }

    /// The notebook's template for a note of this kind ("" for none).
    fn template(self, vault: &Vault) -> String {
        match self {
            Self::Day(_) => paths::normalize(&vault.config().journal_template),
            Self::Period(period, _) => template_path(period, &vault.config().periodic()),
        }
    }

    fn start_text(self, vault: &mut Vault, now: &Now, locale: UiLocale) -> String {
        match self {
            Self::Day(day) => new_journal_text(vault, day, now, locale),
            Self::Period(period, day) => new_periodic_text(vault, period, day, now, locale),
        }
    }
}

/// What the notes without a file start with, as each was first shown.
///
/// A note's starting text is kept until the note is written, so that a template with the time of
/// day in it does not change under a block being typed into; it is made anew when the template
/// or the language changed.
#[derive(Debug, Default)]
pub struct UnwrittenNotes {
    starts: HashMap<String, Start>,
}

#[derive(Debug)]
struct Start {
    /// The template as it was read, before it was filled in.
    template: String,
    /// The language its names (the weekday, the month) were written in.
    locale: UiLocale,
    /// Whether extension template variables were evaluated for this cached start text.
    vars_resolved: bool,
    text: String,
}

impl UnwrittenNotes {
    /// The text of the note at `path`: its file's, or — when `path` is where a journal day's or
    /// a week's or month's note will be and there is none — what that note starts with. `None`
    /// for any other path without a readable file: a page that does not exist, a note that is
    /// under another name, a file that is there and cannot be read (never taken for an empty
    /// note: a write would replace it).
    pub fn read_or_start(
        &mut self,
        vault: &mut Vault,
        path: &str,
        now: &Now,
        locale: UiLocale,
    ) -> Option<NoteText> {
        if let Some(text) = vault.read_text(path) {
            self.starts.remove(path);
            return Some(NoteText {
                text,
                unwritten: false,
            });
        }
        let text = self.start_text(vault, path, now, locale)?;
        Some(NoteText {
            text,
            unwritten: true,
        })
    }

    /// The text of the note at `path` for an edit that writes it back. That one decodes lossily,
    /// which is for looking only: here a file that is not UTF-8 is an error (see
    /// [`utf8_for_edit`]), and so is one that is there and cannot be read.
    pub fn read_utf8_or_start(
        &mut self,
        vault: &mut Vault,
        path: &str,
        now: &Now,
        locale: UiLocale,
    ) -> Result<NoteText, RpcError> {
        self.read_utf8_or_start_with_vars(vault, path, now, locale, None)
    }

    /// [`Self::read_utf8_or_start`] with optional extension template variable resolver.
    pub fn read_utf8_or_start_with_vars(
        &mut self,
        vault: &mut Vault,
        path: &str,
        now: &Now,
        locale: UiLocale,
        variable: Option<brulion_markdown::templates::TemplateVariable<'_>>,
    ) -> Result<NoteText, RpcError> {
        if let Some(bytes) = vault.read_binary(path) {
            let text = utf8_for_edit(path, &bytes)?;
            self.starts.remove(path);
            return Ok(NoteText {
                text,
                unwritten: false,
            });
        }
        if let Some(text) = self.start_text_with_vars(vault, path, now, locale, variable) {
            return Ok(NoteText {
                text,
                unwritten: true,
            });
        }
        if vault.exists(path) || on_disk(vault, path) {
            return Err(RpcError::io(format!(
                "Cannot read the note {path}: nothing was written"
            )));
        }
        Err(no_note_at(vault, path))
    }

    /// What the note that will be at `path` starts with; `None` when `path` is not that (see
    /// [`Self::read_or_start`]) or the note is there.
    pub fn start_text(
        &mut self,
        vault: &mut Vault,
        path: &str,
        now: &Now,
        locale: UiLocale,
    ) -> Option<String> {
        self.start_text_with_vars(vault, path, now, locale, None)
    }

    /// [`Self::start_text`] with optional extension template variable resolver.
    pub fn start_text_with_vars(
        &mut self,
        vault: &mut Vault,
        path: &str,
        now: &Now,
        locale: UiLocale,
        variable: Option<brulion_markdown::templates::TemplateVariable<'_>>,
    ) -> Option<String> {
        let kind = Kind::of(vault, path)?;
        if vault.exists(path) || on_disk(vault, path) || kind.file(vault) != path {
            self.starts.remove(path);
            return None;
        }
        let template_path = kind.template(vault);
        let template = if template_path.is_empty() {
            String::new()
        } else {
            vault.read_text(&template_path).unwrap_or_default()
        };
        let has_vars = variable.is_some();
        if let Some(start) = self.starts.get(path)
            && start.template == template
            && start.locale == locale
            && (start.vars_resolved || !has_vars)
        {
            return Some(start.text.clone());
        }
        let text = if template.is_empty() {
            String::new()
        } else if let Some(var_fn) = variable {
            let (when, end) = match kind {
                Kind::Day(day) => (day.to_datetime(now.datetime.time()), None),
                Kind::Period(period, day) => {
                    let start = brulion_periodic::period_start(period, day).unwrap_or(day);
                    let end = brulion_periodic::period_end(period, day);
                    (start.to_datetime(now.datetime.time()), end)
                }
            };
            brulion_markdown::templates::apply_template(
                &template,
                &brulion_markdown::templates::TemplateVars {
                    now: when,
                    title: paths::page_title(path),
                    locale,
                    end,
                    variable: Some(var_fn),
                },
            )
            .text
        } else {
            kind.start_text(vault, now, locale)
        };
        self.starts.insert(
            path.to_owned(),
            Start {
                template,
                locale,
                vars_resolved: has_vars,
                text: text.clone(),
            },
        );
        Some(text)
    }

    /// Forgets every note (another notebook is opened).
    pub fn clear(&mut self) {
        self.starts.clear();
    }
}

/// The answer to a change of `path`, which is neither a file nor where a note begins. A day that
/// was open before it had a note, and whose encrypted page came meanwhile (a sync), is told as
/// that: nothing plain goes beside the encrypted page.
pub(crate) fn no_note_at(vault: &mut Vault, path: &str) -> RpcError {
    if let Some(day) = encrypted_day_at(vault, path) {
        return RpcError::new("note_encrypted", format!("Cannot write {path}: {day}"));
    }
    if let Some(period) = encrypted_periodic_at(vault, path) {
        return RpcError::new("note_encrypted", format!("Cannot write {path}: {period}"));
    }
    RpcError::not_found(format!("Page not found: {path}"))
}

/// The text in `bytes`, the file at `path`, for an edit that writes it back.
/// [`Vault::read_text`] decodes lossily (a Windows-1250 note would be saved with U+FFFD in place
/// of its letters), so a file that is not UTF-8 is refused. A BOM is left out here; the vault's
/// write puts it back.
pub(crate) fn utf8_for_edit(path: &str, bytes: &[u8]) -> Result<String, RpcError> {
    if std::str::from_utf8(bytes).is_err() {
        return Err(RpcError::invalid_params(format!(
            "Cannot change {path}: the file is not valid UTF-8 text"
        )));
    }
    Ok(brulion_vault::util::decode_utf8(bytes))
}

/// The text of the note at `path` for an edit that writes it back: `None` when there is no such
/// file; an error when the file is there and cannot be read (never taken for an empty note) or
/// is not UTF-8 ([`utf8_for_edit`]).
pub(crate) fn read_utf8_for_edit(
    vault: &mut Vault,
    path: &str,
) -> Result<Option<String>, RpcError> {
    match vault.read_binary(path) {
        Some(bytes) => utf8_for_edit(path, &bytes).map(Some),
        None if vault.exists(path) || on_disk(vault, path) => Err(RpcError::io(format!(
            "Cannot read the note {path}: nothing was written"
        ))),
        None => Ok(None),
    }
}

/// A file is at `path` on disk, also one the vault has not listed yet (it just arrived).
pub(crate) fn on_disk(vault: &Vault, path: &str) -> bool {
    vault
        .fs()
        .metadata(&vault.absolute_path(path))
        .is_some_and(|m| m.exists())
}
