//! Journal days that have no file yet.
//!
//! A day has a page before it has a note: the journal shows today, "Go to day" and a link to a
//! date open any day, and looking at one never makes its file. Such a day reads as what a new day
//! starts with — the journal template filled in for that day, or nothing — and its file is written
//! by the first change (`editor.command`, `page.write`, a property set), the same text
//! `ensure_journal` starts a day with for a capture.

use std::collections::HashMap;

use brulion_dates::{Now, UiLocale};
use brulion_markdown::journal_date_from_path;
use brulion_notebook::dialect_config;
use brulion_notebook::journals::{journal_file_for, new_journal_text};
use brulion_util::paths;
use brulion_vault::Vault;

/// The text of a note, and whether it is only what the note will start with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteText {
    pub text: String,
    /// No file holds `text` yet: it is a day's starting text, and the first change writes it.
    pub unwritten: bool,
}

/// What the days without a note start with, as each was first shown.
///
/// A day's starting text is kept until its note is written, so that a template with the time of
/// day in it does not change under a block being typed into; it is made anew when the template
/// or the language changed.
#[derive(Debug, Default)]
pub struct UnwrittenDays {
    starts: HashMap<String, Start>,
}

#[derive(Debug)]
struct Start {
    /// The template as it was read, before it was filled in.
    template: String,
    /// The language its names (the weekday, the month) were written in.
    locale: UiLocale,
    text: String,
}

impl UnwrittenDays {
    /// The text of the note at `path`: its file's, or — when `path` is where a journal day's note
    /// will be and the day has none — what that day starts with. `None` for any other path
    /// without a readable file: a page that does not exist, a day whose note is under another
    /// name, a file that is there and cannot be read (never taken for an empty day: a write
    /// would replace it).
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

    /// What the day whose note will be at `path` starts with; `None` when `path` is not that
    /// (see [`Self::read_or_start`]) or the note is there.
    pub fn start_text(
        &mut self,
        vault: &mut Vault,
        path: &str,
        now: &Now,
        locale: UiLocale,
    ) -> Option<String> {
        let day = journal_date_from_path(path, &dialect_config(vault.config()))?;
        if vault.exists(path) || on_disk(vault, path) || journal_file_for(vault, day) != path {
            self.starts.remove(path);
            return None;
        }
        let template_path = paths::normalize(&vault.config().journal_template);
        let template = if template_path.is_empty() {
            String::new()
        } else {
            vault.read_text(&template_path).unwrap_or_default()
        };
        if let Some(start) = self.starts.get(path)
            && start.template == template
            && start.locale == locale
        {
            return Some(start.text.clone());
        }
        let text = if template.is_empty() {
            String::new()
        } else {
            new_journal_text(vault, day, now, locale)
        };
        self.starts.insert(
            path.to_owned(),
            Start {
                template,
                locale,
                text: text.clone(),
            },
        );
        Some(text)
    }

    /// Forgets every day (another notebook is opened).
    pub fn clear(&mut self) {
        self.starts.clear();
    }
}

/// A file is at `path` on disk, also one the vault has not listed yet (it just arrived).
pub(crate) fn on_disk(vault: &Vault, path: &str) -> bool {
    vault
        .fs()
        .metadata(&vault.absolute_path(path))
        .is_some_and(|m| m.exists())
}
