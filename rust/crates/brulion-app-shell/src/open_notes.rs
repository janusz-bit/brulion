//! A change of a note of the open notebook, plain or encrypted.
//!
//! What the app adds by itself — a quick capture, a task, a set of the gym, what a widget took
//! down — goes through [`OpenNotes::change_day`] or [`OpenNotes::change_note`]. A plain note is
//! read strictly and written with a compare-and-swap. An encrypted one is decrypted in memory,
//! changed and encrypted again with the key it was opened with, as the editor saves it: nothing of
//! it reaches the disk or the index in plain text. A locked one is refused (`note_locked`), and
//! nothing is written.

use std::collections::HashMap;

use brulion_dates::{Date, Now};
use brulion_encryption::meld;
use brulion_index::VaultIndex;
use brulion_markdown::lines::mask_inline_code;
use brulion_markdown::tokens::find_tokens;
use brulion_markdown::{TokenKind, is_encrypted_note_path};
use brulion_notebook::{DayNote, day_note, ensure_journal};
use brulion_vault::{ChangeSource, Vault, WriteOutcome};

use crate::editor::PageEditorSession;
use crate::lifecycle::VaultStatsCache;
use crate::planning::PlanningContext;
use crate::protocol::{RpcError, UiLanguage};
use crate::security::{
    Moment, SecurityState, UnlockedNoteEntry, note_display_title, note_locked_error,
};
use crate::unwritten::utf8_for_edit;
use crate::vault_ops::sync_vault_events_with_stats;

/// How many times a change reads the note again when another program wrote it between the read and
/// the write.
const WRITE_ATTEMPTS: usize = 3;

/// The open notebook as a change of its notes needs it.
pub struct OpenNotes<'a> {
    pub vault: &'a mut Vault,
    pub index: &'a mut VaultIndex,
    pub stats_cache: &'a mut VaultStatsCache,
    pub threads_changed: &'a mut bool,
    pub sessions: &'a mut HashMap<String, PageEditorSession>,
    pub security: &'a mut SecurityState,
    pub now: Moment,
    pub language: UiLanguage,
    /// What the user has to be told about a change that was made ([`Self::warn_of_reminders`]).
    pub warning: Option<String>,
}

/// A note after a change of it.
#[derive(Debug)]
pub struct ChangedNote<T> {
    pub path: String,
    /// The note's whole text now, decrypted when the note is encrypted.
    pub text: String,
    /// What the change made besides the text.
    pub made: T,
}

impl OpenNotes<'_> {
    /// The index, the statistics and the threads follow what was written.
    pub fn sync_events(&mut self) {
        if sync_vault_events_with_stats(self.vault, self.index, self.stats_cache) {
            *self.threads_changed = true;
        }
    }

    /// Changes the page of `day`, which is made from the journal template when the day has none.
    /// `change` gets the page's path and text and gives the new text; it may be asked again when
    /// another program wrote the page meanwhile.
    pub fn change_day<T>(
        &mut self,
        day: Date,
        ctx: &PlanningContext,
        change: impl FnMut(&str, &str) -> Result<(String, T), RpcError>,
    ) -> Result<ChangedNote<T>, RpcError> {
        let now = Now::new(ctx.now_local, ctx.tz.clone());
        let locale = ctx.language.to_dates_locale();
        let path = match ensure_journal(self.vault, day, &now, locale, ChangeSource::User) {
            Err(encrypted) => encrypted.path,
            Ok(ensured) if ensured.path.is_empty() => {
                return Err(RpcError::io(if ensured.error.is_empty() {
                    "Unable to ensure the day's journal page".to_string()
                } else {
                    ensured.error
                }));
            }
            Ok(ensured) => {
                self.sync_events();
                ensured.path
            }
        };
        self.change_note(&path, change)
    }

    /// Whether `day` takes what will be typed for it: not while its page is encrypted and locked.
    /// Asked before a form, whose text would be lost with the refusal.
    pub fn check_day(&mut self, day: Date) -> Result<(), RpcError> {
        match day_note(self.vault, day) {
            DayNote::Encrypted(encrypted) if self.unlocked_text(&encrypted.path)?.is_none() => {
                Err(self.locked(&encrypted.path))
            }
            _ => Ok(()),
        }
    }

    /// Changes the note at `path`, which is there.
    pub fn change_note<T>(
        &mut self,
        path: &str,
        change: impl FnMut(&str, &str) -> Result<(String, T), RpcError>,
    ) -> Result<ChangedNote<T>, RpcError> {
        let changed = if is_encrypted_note_path(path) {
            self.change_encrypted(path, change)?
        } else {
            self.change_plain(path, change)?
        };
        if let Some(session) = self.sessions.get_mut(path) {
            session.sync_from_source(&changed.text);
        }
        Ok(changed)
    }

    fn change_plain<T>(
        &mut self,
        path: &str,
        mut change: impl FnMut(&str, &str) -> Result<(String, T), RpcError>,
    ) -> Result<ChangedNote<T>, RpcError> {
        let mut existing = String::new();
        for _ in 0..WRITE_ATTEMPTS {
            // A file that cannot be read is never taken for an empty note the change replaces, and
            // one that is not UTF-8 would be written back with U+FFFD in place of its letters.
            let bytes = self.vault.read_binary(path).ok_or_else(|| {
                RpcError::io(format!("Cannot read the note {path}: nothing was written"))
            })?;
            existing = utf8_for_edit(path, &bytes)?;
            let (text, made) = change(path, &existing)?;
            match self
                .vault
                .write_text_if_unchanged(path, &text, &existing, ChangeSource::User)
            {
                WriteOutcome::Written => {
                    self.sync_events();
                    return Ok(ChangedNote {
                        path: path.to_owned(),
                        text,
                        made,
                    });
                }
                WriteOutcome::Changed => {}
                WriteOutcome::Failed => {
                    return Err(RpcError::io(format!(
                        "Cannot write the note {path}: {}",
                        self.vault.error_string()
                    )));
                }
            }
        }
        Err(RpcError::page_conflict(
            path,
            existing,
            "The note kept changing while it was written; nothing was written",
        ))
    }

    fn change_encrypted<T>(
        &mut self,
        path: &str,
        mut change: impl FnMut(&str, &str) -> Result<(String, T), RpcError>,
    ) -> Result<ChangedNote<T>, RpcError> {
        // Open now: the moment left for the last saves of a note that got locked
        // (`Self::encrypted_text_to_change`) is for what was typed in the note itself.
        let Some((existing, _)) = self.unlocked_text(path)? else {
            return Err(self.locked(path));
        };
        let (text, made) = change(path, &existing)?;
        self.write_encrypted(path, &text)?;
        self.warn_of_reminders(path, &existing, &text);
        Ok(ChangedNote {
            path: path.to_owned(),
            text,
            made,
        })
    }

    /// Nothing rings for an encrypted page: the index, which reminders and alarms come from, never
    /// has its text. Whoever adds one there is told so.
    fn warn_of_reminders(&mut self, path: &str, before: &str, after: &str) {
        if reminders_in(after) <= reminders_in(before) {
            return;
        }
        let title = note_display_title(path);
        self.warning = Some(match self.language {
            UiLanguage::Pl => {
                format!("Strona „{title}” jest zaszyfrowana, więc przypomnienie nie zadzwoni.")
            }
            UiLanguage::En => {
                format!("The page “{title}” is encrypted, so the reminder will not ring.")
            }
            UiLanguage::De => {
                format!(
                    "Die Seite „{title}“ ist verschlüsselt, daher klingelt die Erinnerung nicht."
                )
            }
        });
    }

    fn locked(&self, path: &str) -> RpcError {
        note_locked_error(&note_display_title(path), self.language)
    }

    /// The text and the hint of an encrypted note that is open; `None` when it is locked.
    pub fn unlocked_text(&mut self, norm: &str) -> Result<Option<(String, String)>, RpcError> {
        let raw_text = self
            .vault
            .read_text(norm)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;

        if let Some(existing_key) = self.security.unlocked_note(norm).map(|e| e.key.clone()) {
            let opened = meld::open_note_with_key(&raw_text, &existing_key);
            if opened.ok() {
                let plain = opened.text.to_string();
                let hint = opened.hint.clone();
                if let Some(entry) = self.security.unlocked_note_mut(norm) {
                    entry.hint = opened.hint;
                }
                return Ok(Some((plain, hint)));
            }
            if let Some(pw) = self.security.password_for(norm, self.now) {
                let reopened = meld::open_note(&raw_text, &pw, None);
                if reopened.ok() {
                    let plain = reopened.text.to_string();
                    let hint = reopened.hint.clone();
                    self.security.store_unlocked_note(
                        norm,
                        UnlockedNoteEntry {
                            key: reopened.key,
                            hint: reopened.hint,
                        },
                    );
                    return Ok(Some((plain, hint)));
                }
            }
            self.security.remove_unlocked_note(norm);
            self.sessions.remove(norm);
        }
        Ok(None)
    }

    /// The text of an encrypted note for a change of it: an open note's, or the one of a note whose
    /// time was over a moment ago, into which what was typed before is still saved.
    pub fn encrypted_text_to_change(&mut self, norm: &str) -> Result<String, RpcError> {
        if let Some((text, _)) = self.unlocked_text(norm)? {
            return Ok(text);
        }
        let Some(key) = self.security.note_to_save(norm).map(|e| e.key.clone()) else {
            return Err(self.locked(norm));
        };
        let raw = self
            .vault
            .read_text(norm)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
        let opened = meld::open_note_with_key(&raw, &key);
        if opened.ok() {
            Ok(opened.text.to_string())
        } else {
            Err(self.locked(norm))
        }
    }

    /// Encrypts `markdown` with the note's key and writes it; the note's hint.
    pub fn write_encrypted(&mut self, norm: &str, markdown: &str) -> Result<String, RpcError> {
        let Some((key, hint)) = self
            .security
            .note_to_save(norm)
            .map(|e| (e.key.clone(), e.hint.clone()))
        else {
            return Err(self.locked(norm));
        };
        let ciphertext = meld::write_note_file_with_key(markdown, &key, &hint, None)
            .or_else(|| {
                self.security.password_for(norm, self.now).map(|pw| {
                    meld::write_note_file(markdown, &pw, &hint, None, meld::DEFAULT_ITERATIONS)
                })
            })
            .ok_or_else(|| RpcError::internal("Failed to encrypt note content"))?;

        self.vault.set_history_reason("edit");
        let wrote = self.vault.write_text(norm, &ciphertext, ChangeSource::User);
        self.vault.set_history_reason("");
        if !wrote {
            return Err(RpcError::io(self.vault.error_string().to_string()));
        }
        self.sync_events();

        self.security.secrets_written(self.now);
        Ok(hint)
    }
}

fn reminders_in(text: &str) -> usize {
    text.lines()
        .flat_map(|line| find_tokens(&mask_inline_code(line)))
        .filter(|t| matches!(t.kind, TokenKind::Reminder | TokenKind::ReminderCompat))
        .count()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A notebook's own things, as `AppShell` holds them.
    pub(crate) struct OwnNotes {
        pub vault: Vault,
        pub index: VaultIndex,
        sessions: HashMap<String, PageEditorSession>,
        stats_cache: VaultStatsCache,
        threads_changed: bool,
        security: SecurityState,
    }

    impl OwnNotes {
        pub(crate) fn new(vault: Vault) -> Self {
            Self {
                vault,
                index: VaultIndex::new(brulion_markdown::VaultConfig::default()),
                sessions: HashMap::new(),
                stats_cache: VaultStatsCache::default(),
                threads_changed: false,
                security: SecurityState::new(0, false, None, 0),
            }
        }

        pub(crate) fn notes(&mut self) -> OpenNotes<'_> {
            OpenNotes {
                vault: &mut self.vault,
                index: &mut self.index,
                stats_cache: &mut self.stats_cache,
                threads_changed: &mut self.threads_changed,
                sessions: &mut self.sessions,
                security: &mut self.security,
                now: Moment::default(),
                language: UiLanguage::Pl,
                warning: None,
            }
        }
    }

    /// Runs `run` on the notes of `vault`, none of them open.
    pub(crate) fn with_notes<T>(
        vault: &mut Vault,
        index: &mut VaultIndex,
        language: UiLanguage,
        run: impl FnOnce(&mut OpenNotes<'_>) -> T,
    ) -> T {
        run(&mut OpenNotes {
            vault,
            index,
            stats_cache: &mut VaultStatsCache::default(),
            threads_changed: &mut false,
            sessions: &mut HashMap::new(),
            security: &mut SecurityState::new(0, false, None, 0),
            now: Moment::default(),
            language,
            warning: None,
        })
    }
}
