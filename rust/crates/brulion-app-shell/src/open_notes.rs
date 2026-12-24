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
use brulion_vault::util::decode_utf8;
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
pub const WRITE_ATTEMPTS: usize = 3;

const BOM: &[u8] = "\u{feff}".as_bytes();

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
    /// `change` gets the page's path and text and gives the new text; it is asked again when
    /// another program wrote the page meanwhile, or put another in its place.
    pub fn change_day<T>(
        &mut self,
        day: Date,
        ctx: &PlanningContext,
        mut change: impl FnMut(&str, &str) -> Result<(String, T), RpcError>,
    ) -> Result<ChangedNote<T>, RpcError> {
        let now = Now::new(ctx.now_local, ctx.tz.clone());
        let locale = ctx.language.to_dates_locale();
        let mut path = String::new();
        for _ in 0..WRITE_ATTEMPTS {
            // Which file is the day's is asked each time: a sync may have brought its encrypted
            // page in place of the plain one that was read.
            path = match ensure_journal(self.vault, day, &now, locale, ChangeSource::User) {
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
            if let Some(changed) = self.try_change(&path, &mut change)? {
                return Ok(changed);
            }
        }
        Err(self.kept_changing(&path))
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
        mut change: impl FnMut(&str, &str) -> Result<(String, T), RpcError>,
    ) -> Result<ChangedNote<T>, RpcError> {
        for _ in 0..WRITE_ATTEMPTS {
            if let Some(changed) = self.try_change(path, &mut change)? {
                return Ok(changed);
            }
        }
        Err(self.kept_changing(path))
    }

    fn kept_changing(&mut self, path: &str) -> RpcError {
        RpcError::page_conflict(
            path,
            self.text_there(path).unwrap_or_default(),
            "The note kept changing while it was written; nothing was written",
        )
    }

    /// The note's text as it is now; `None` for a locked note, or one that cannot be read.
    fn text_there(&mut self, path: &str) -> Option<String> {
        if is_encrypted_note_path(path) {
            return Some(self.unlocked_text(path).ok()??.0);
        }
        self.vault.read_text(path)
    }

    /// One attempt at a change: `None` when the file is no longer the one that was read.
    fn try_change<T>(
        &mut self,
        path: &str,
        change: &mut impl FnMut(&str, &str) -> Result<(String, T), RpcError>,
    ) -> Result<Option<ChangedNote<T>>, RpcError> {
        let is_encrypted = is_encrypted_note_path(path);
        let (existing, bytes) = if is_encrypted {
            // Open now: the moment left for the last saves of a note that got locked
            // (`Self::encrypted_text_to_change`) is for what was typed in the note itself.
            match self.unlocked_text(path)? {
                Some((text, _)) => (text, Vec::new()),
                None => return Err(self.locked(path)),
            }
        } else {
            // A file that cannot be read is never taken for an empty note the change replaces, and
            // one that is not UTF-8 would be written back with U+FFFD in place of its letters.
            let bytes = self.vault.read_binary(path).ok_or_else(|| {
                RpcError::io(format!("Cannot read the note {path}: nothing was written"))
            })?;
            (utf8_for_edit(path, &bytes)?, bytes)
        };
        let (text, made) = change(path, &existing)?;
        let is_written = if is_encrypted {
            self.try_write_encrypted(path, &text)?.is_some()
        } else {
            self.write_over(path, &text, &bytes)?
        };
        if !is_written {
            return Ok(None);
        }
        if is_encrypted {
            self.warn_of_reminders(path, &existing, &text);
        }
        if let Some(session) = self.sessions.get_mut(path) {
            session.sync_from_source(&text);
        }
        Ok(Some(ChangedNote {
            path: path.to_owned(),
            text,
            made,
        }))
    }

    /// Writes `text` over the file whose bytes were `read`; `false` when it holds others by now, or
    /// is gone: the note may be elsewhere, encrypted (a sync brought that page).
    fn write_over(&mut self, path: &str, text: &str, read: &[u8]) -> Result<bool, RpcError> {
        let mut data = Vec::with_capacity(text.len() + BOM.len());
        if read.starts_with(BOM) {
            data.extend_from_slice(BOM);
        }
        data.extend_from_slice(text.as_bytes());
        match self
            .vault
            .write_binary_if_unchanged(path, &data, Some(read), ChangeSource::User)
        {
            WriteOutcome::Written => {
                self.sync_events();
                Ok(true)
            }
            WriteOutcome::Changed => {
                self.sync_events();
                Ok(false)
            }
            WriteOutcome::Failed => Err(RpcError::io(format!(
                "Cannot write the note {path}: {}",
                self.vault.error_string()
            ))),
        }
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

    /// The bytes of an encrypted note's file and its text as the format reads it.
    fn read_ciphertext(&mut self, norm: &str) -> Result<(Vec<u8>, String), RpcError> {
        let bytes = self
            .vault
            .read_binary(norm)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
        let text = decode_utf8(&bytes);
        Ok((bytes, text))
    }

    /// The text and the hint of an encrypted note that is open; `None` when it is locked. The next
    /// [`Self::write_encrypted`] writes over what was read here only.
    pub fn unlocked_text(&mut self, norm: &str) -> Result<Option<(String, String)>, RpcError> {
        let (bytes, raw_text) = self.read_ciphertext(norm)?;

        if let Some(existing_key) = self.security.unlocked_note(norm).map(|e| e.key.clone()) {
            let opened = meld::open_note_with_key(&raw_text, &existing_key);
            if opened.ok() {
                let plain = opened.text.to_string();
                let hint = opened.hint.clone();
                if let Some(entry) = self.security.unlocked_note_mut(norm) {
                    entry.hint = opened.hint;
                    entry.read = bytes;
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
                            read: bytes,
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
        let (bytes, raw) = self.read_ciphertext(norm)?;
        let opened = meld::open_note_with_key(&raw, &key);
        if !opened.ok() {
            return Err(self.locked(norm));
        }
        self.security.note_was_read(norm, bytes);
        Ok(opened.text.to_string())
    }

    /// Encrypts `markdown` with the note's key and writes it; the note's hint. A `conflict` with
    /// the note's text of now when the file is no longer the one last read (a sync brought another
    /// version of it): nothing is written over that.
    pub fn write_encrypted(&mut self, norm: &str, markdown: &str) -> Result<String, RpcError> {
        if let Some(hint) = self.try_write_encrypted(norm, markdown)? {
            return Ok(hint);
        }
        let now = self.encrypted_text_to_change(norm)?;
        Err(RpcError::page_conflict(
            norm,
            now,
            "The note changed while it was written; nothing was written",
        ))
    }

    /// `None`: the file is no longer the one last read.
    fn try_write_encrypted(
        &mut self,
        norm: &str,
        markdown: &str,
    ) -> Result<Option<String>, RpcError> {
        let Some((key, hint, read)) = self
            .security
            .note_to_save(norm)
            .map(|e| (e.key.clone(), e.hint.clone(), e.read.clone()))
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
        let written = self.write_over(norm, &ciphertext, &read);
        self.vault.set_history_reason("");
        if !written? {
            return Ok(None);
        }
        self.security.secrets_written(self.now);
        Ok(Some(hint))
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
