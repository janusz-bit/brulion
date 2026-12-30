//! App Lock, encrypted notes (`.mdenc`), inline encryption, and secret expiration.

use std::sync::Arc;

use brulion_crypto::SecureBytes;
use brulion_dates::iso_date;
use brulion_encryption::{Plaintext, fragments, meld};
use brulion_markdown::{
    ENCRYPTED_NOTE_EXTENSION, find_encrypted_fragments, is_encrypted_note_path,
    is_valid_encrypted_hint, journal_date_from_path,
};
use brulion_notebook::dialect_config;
use brulion_util::paths;
use brulion_vault::ChangeSource;
use serde_json::Value as JsonValue;

use crate::editor::PageEditorSession;
use crate::methods::rpc_method;
use crate::open_notes::OpenNotes;
use crate::protocol::{
    EncryptionDecryptInlineParams, EncryptionDecryptInlineResult, EncryptionDecryptNoteParams,
    EncryptionEncryptInlineParams, EncryptionEncryptInlineResult, EncryptionEncryptNoteParams,
    EncryptionLockNoteParams, EncryptionLockNoteResult, EncryptionNoteTransformResult,
    EncryptionStatusResult, EncryptionUnlockNoteParams, EncryptionUnlockNoteResult, HabitLogState,
    HabitsLogParams, LockActivityParams, LockConfigureParams, LockLockResult, LockStatus,
    LockUnlockParams, LockUnlockResult, PageDetail, PageIdParams, PagePropertiesResult,
    PlatformKind, RpcError, ShellEvent, ToastTone, VaultChangeReason,
};
use crate::security::{
    Expired, Moment, UnlockedNoteEntry, localized_encryption_failure, note_display_title,
    note_locked_error, password_required_message, read_encrypted_note_hint,
    strip_encrypted_extension,
};
use crate::store_file::with_newest;
use crate::study::{keep_habit_days_of, log_habit};
use crate::vault_ops::{build_page_detail, build_unlocked_encrypted_page_detail, save_favorite};
use crate::workspace_tools::detect_encrypted_vault;

use super::*;

/// The byte range `encryption.encryptInline` replaces in `content`, from the caller's UTF-16
/// `start`/`end`: `None` when neither is given (the fragment is appended). A half-given, inverted
/// or out-of-bounds range, or an offset inside a surrogate pair, is `invalid_params`; a range whose
/// text is not exactly `params.text` (stale text, wrong offsets) is a `conflict`, so nothing
/// unrelated is overwritten and the intended plaintext is never left behind unencrypted.
pub(super) fn inline_encryption_range(
    content: &str,
    params: &EncryptionEncryptInlineParams,
) -> Result<Option<(usize, usize)>, RpcError> {
    let (start, end) = match (params.start, params.end) {
        (None, None) => return Ok(None),
        (Some(start), Some(end)) => (start, end),
        _ => {
            return Err(RpcError::invalid_params(
                "Give both start and end of the text to encrypt, or neither",
            ));
        }
    };
    if start > end {
        return Err(RpcError::invalid_params(format!(
            "The range to encrypt is inverted: start {start} is after end {end}"
        )));
    }
    let start_byte = exact_utf16_to_byte_offset(content, start).ok_or_else(|| {
        RpcError::invalid_params(format!(
            "start {start} is not a character position in the note"
        ))
    })?;
    let end_byte = exact_utf16_to_byte_offset(content, end).ok_or_else(|| {
        RpcError::invalid_params(format!("end {end} is not a character position in the note"))
    })?;
    if content[start_byte..end_byte] != *params.text {
        return Err(RpcError::page_conflict(
            &params.page_id,
            content,
            "The note's text in the given range is not the text to encrypt; nothing was written",
        ));
    }
    Ok(Some((start_byte, end_byte)))
}

/// The UTF-8 byte offset of the UTF-16 offset `utf16`, or `None` past the end of `text` or between
/// the two halves of a surrogate pair.
pub(super) fn exact_utf16_to_byte_offset(text: &str, utf16: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units == utf16 {
            return Some(byte);
        }
        units += ch.len_utf16();
        if units > utf16 {
            return None;
        }
    }
    (units == utf16).then_some(text.len())
}

impl AppShell {
    /// Configure (or clear) the shell's app-lock unlock secret (immediately hashed via
    /// PBKDF2-HMAC-SHA512; plaintext is never stored).
    pub fn set_lock_passphrase(&mut self, passphrase: Option<String>) {
        let mono_now = self.mono_now();
        self.security
            .set_in_memory_passphrase(passphrase.as_deref(), mono_now);
    }

    /// Locks the open notebook as a start of the app does, when it has a PIN. For a host that put
    /// the notebook's files in place of others at the same path and opened it (the browser's
    /// snapshot after each load of the page): `open_vault` takes that for a refresh, which leaves
    /// the lock as it was — open —, and loading the page again would get past the PIN.
    pub fn lock_restored_notebook(&mut self) {
        let Some(state_dir) = self.device_state_dir().map(str::to_owned) else {
            return;
        };
        let mono_now = self.mono_now();
        let held = self.security.windows_hold_secrets();
        self.security
            .on_vault_mounted(self.fs.as_ref(), &state_dir, mono_now, false);
        self.notebook_secrets_gone(held);
        self.drop_encrypted_sessions();
        self.drop_texts_behind_lock();
    }

    /// Whether App Lock is engaged: nothing of the notebook may be read, run or changed.
    pub fn is_locked(&self) -> bool {
        self.security.is_locked()
    }

    /// Whether `page_id` refers to an encrypted `.mdenc` note that is currently locked.
    pub fn is_encrypted_note_locked(&self, page_id: &str) -> bool {
        if !is_encrypted_note_path(page_id) {
            return false;
        }
        match normalize_page_id(page_id) {
            Ok(norm) => self.security.unlocked_note(&norm).is_none(),
            Err(_) => true,
        }
    }

    /// Changes the encrypted note `path` while it is unlocked here (`note_locked` otherwise): for a
    /// writer of the host that works on the files of the notebook at `vault_root` and has no key.
    pub fn change_encrypted_note(
        &mut self,
        vault_root: &str,
        path: &str,
        mut change: impl FnMut(&str) -> Result<String, RpcError>,
    ) -> Result<(), RpcError> {
        self.expire_secrets();
        let mut notes = self.open_notes()?;
        let vault_path = notes.vault.root_path().to_string();
        if !same_root_path(&vault_path, vault_root) {
            return Err(RpcError::other_vault());
        }
        if !is_encrypted_note_path(path) {
            return Err(RpcError::invalid_params(format!(
                "Not an encrypted note: {path}"
            )));
        }
        notes.change_note(path, |_, text| Ok((change(text)?, ())))?;
        let warning = notes.warning;
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        self.warn(warning);
        Ok(())
    }

    pub(super) fn lock_status(&mut self) -> LockStatus {
        let encrypted_vault = self
            .open
            .as_ref()
            .is_some_and(|o| detect_encrypted_vault(self.fs.as_ref(), &o.vault, &o.index));
        self.security
            .lock_status(self.moment(), encrypted_vault, self.settings.language)
    }

    pub(super) fn lock_now(&mut self) -> LockLockResult {
        let held = self.security.windows_hold_secrets();
        let locked = self.security.lock_now();
        self.encrypted_notes_locked(held, false);
        self.drop_texts_behind_lock();
        LockLockResult { locked }
    }

    /// What no locked app keeps readable in memory: the pages of encrypted notes, the notes'
    /// texts for an undo of the last replace, and cached spellcheck words/suggestions.
    pub(super) fn drop_texts_behind_lock(&mut self) {
        self.drop_encrypted_sessions();
        self.replace_undo = None;
        self.spell.on_secrets_locked();
    }

    pub(super) fn lock_unlock(&mut self, params: &LockUnlockParams) -> LockUnlockResult {
        let wall_now = self.wall_now();
        let mono_now = self.mono_now();
        let language = self.settings.language;
        let state_dir = self.device_state_dir().map(str::to_string);
        let persist_ctx = state_dir.as_deref().map(|dir| (self.fs.as_ref(), dir));
        if params.biometric_verified {
            // Only honor OS biometric verification on mobile platforms that bridge native
            // BiometricPrompt / FaceID hardware AND when `settings.biometric_unlock` is enabled.
            // Desktop/web callers cannot bypass the PIN by asserting `biometricVerified: true`.
            let platform_supports_biometric =
                matches!(self.platform, PlatformKind::Android | PlatformKind::Ios);
            let biometric_allowed = self.settings.biometric_unlock && platform_supports_biometric;
            return self.security.unlock_biometric(
                biometric_allowed,
                wall_now,
                mono_now,
                language,
                persist_ctx,
            );
        }
        self.security.unlock(
            &params.passphrase,
            wall_now,
            mono_now,
            language,
            persist_ctx,
        )
    }

    pub(super) fn lock_configure(
        &mut self,
        params: &LockConfigureParams,
    ) -> Result<LockStatus, RpcError> {
        let wall_now = self.wall_now();
        let mono_now = self.mono_now();
        let language = self.settings.language;
        let state_dir = self.device_state_dir().map(str::to_string);
        let persist_ctx = state_dir.as_deref().map(|dir| (self.fs.as_ref(), dir));
        self.security
            .configure(params, wall_now, mono_now, language, persist_ctx)?;
        Ok(self.lock_status())
    }

    pub(super) fn lock_activity(&mut self, params: &LockActivityParams) -> LockStatus {
        let mono_now = self.mono_now();
        // First what was used, then whose time is over (`dispatch_rpc` leaves it to this).
        if let Some(ms_ago) = params.encrypted_notes_idle_ms {
            let now = self.moment();
            self.security.secrets_used_ago(ms_ago, now);
        }
        self.expire_secrets();
        let held = self.security.windows_hold_secrets();
        if self.security.handle_activity(params.event, mono_now) {
            self.encrypted_notes_locked(held, false);
            self.drop_texts_behind_lock();
        }
        self.lock_status()
    }

    // ---- Wave 8: Encrypted Notes (`.mdenc`) & Inline Meld Encrypt (`%%🔐...🔐%%`) ---------------

    pub(super) fn encryption_status(
        &mut self,
        raw_page_id: &str,
    ) -> Result<EncryptionStatusResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let moment = self.moment();

        // A journal day without a note answers too: nothing in it is encrypted yet.
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        if !open.vault.exists(&norm)
            && self
                .unwritten
                .start_text(&mut open.vault, &norm, &now, locale)
                .is_none()
        {
            return Err(RpcError::not_found(format!("Page not found: {norm}")));
        }

        if is_encrypted_note_path(&norm) {
            if let Some((decrypted, hint)) = self.resolve_unlocked_encrypted_note(&norm)? {
                let inline_spans = self
                    .security
                    .collect_inline_spans(&norm, &decrypted, moment);
                return Ok(EncryptionStatusResult {
                    page_id: norm.clone(),
                    path: norm,
                    is_encrypted_note: true,
                    is_unlocked: true,
                    hint,
                    inline_spans,
                    keyring_count: self.security.keyring_len(),
                });
            }
            let raw = self
                .open
                .as_mut()
                .ok_or_else(RpcError::vault_not_open)?
                .vault
                .read_text(&norm)
                .unwrap_or_default();
            return Ok(EncryptionStatusResult {
                page_id: norm.clone(),
                path: norm,
                is_encrypted_note: true,
                is_unlocked: false,
                hint: read_encrypted_note_hint(&raw),
                inline_spans: Vec::new(),
                keyring_count: self.security.keyring_len(),
            });
        }

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            .text;
        let inline_spans = self.security.collect_inline_spans(&norm, &content, moment);
        Ok(EncryptionStatusResult {
            page_id: norm.clone(),
            path: norm,
            is_encrypted_note: false,
            is_unlocked: false,
            hint: String::new(),
            inline_spans,
            keyring_count: self.security.keyring_len(),
        })
    }

    pub(super) fn encryption_unlock_note(
        &mut self,
        params: &EncryptionUnlockNoteParams,
    ) -> Result<EncryptionUnlockNoteResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if !is_encrypted_note_path(&norm) {
            return Err(RpcError::invalid_params(format!(
                "Page is not an encrypted .mdenc note: {norm}"
            )));
        }
        let read = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            open.vault
                .read_binary(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
        };
        let raw = brulion_vault::util::decode_utf8(&read);
        let pw = SecureBytes::from_utf8(&params.password);
        let opened = meld::open_note(&raw, &pw, None);
        if let Some(failure) = opened.failure {
            return Ok(EncryptionUnlockNoteResult {
                ok: false,
                page: None,
                error: Some(localized_encryption_failure(
                    failure,
                    self.settings.language,
                )),
                keyring_count: self.security.keyring_len(),
            });
        }

        let now = self.moment();
        let decrypted = opened.text.to_string();
        let hint = opened.hint.clone();
        self.security.remember_password(&norm, &pw, now);
        self.security.store_unlocked_note(
            &norm,
            UnlockedNoteEntry {
                key: opened.key,
                hint: opened.hint,
                read,
            },
        );

        let ctx = self.view_context();
        let detail = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let session = self
                .sessions
                .entry(norm.clone())
                .or_insert_with(|| PageEditorSession::from_source(&decrypted));
            session.sync_from_source(&decrypted);
            build_unlocked_encrypted_page_detail(
                &mut open.vault,
                session,
                &norm,
                &decrypted,
                &hint,
                &open.favorites,
                &ctx,
            )
        };

        Ok(EncryptionUnlockNoteResult {
            ok: true,
            page: Some(detail),
            error: None,
            keyring_count: self.security.keyring_len(),
        })
    }

    pub(super) fn encryption_lock_note(
        &mut self,
        params: &EncryptionLockNoteParams,
    ) -> Result<EncryptionLockNoteResult, RpcError> {
        let target = params
            .page_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(raw_id) = target {
            let norm = normalize_page_id(raw_id)?;
            self.security.lock_page(&norm);
            if is_encrypted_note_path(&norm) {
                self.sessions.remove(&norm);
            }
            self.forget_vim_text();
            self.spell.on_secrets_locked();
            self.emit(ShellEvent::EncryptionLocked {
                page_id: Some(norm),
                time_over: false,
                by_hand: true,
            });
        } else {
            let held = self.security.windows_hold_for_a_lock_by_hand();
            self.security.clear_session_secrets();
            self.encrypted_notes_locked(held, true);
        }
        Ok(EncryptionLockNoteResult {
            ok: true,
            keyring_count: self.security.keyring_len(),
        })
    }

    pub(super) fn encryption_encrypt_note(
        &mut self,
        params: &EncryptionEncryptNoteParams,
    ) -> Result<EncryptionNoteTransformResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if params.password.is_empty() {
            return Err(RpcError::invalid_params(
                "Encryption password cannot be empty",
            ));
        }
        if is_encrypted_note_path(&norm) {
            return Err(RpcError::invalid_params(format!(
                "Note is already encrypted: {norm}"
            )));
        }

        let hint = params.hint.as_deref().unwrap_or("").trim().to_string();
        let (plaintext, target_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            // The bytes themselves: `read_text` turns a broken character into U+FFFD, and the
            // original file and its history are deleted below, so a page that is not UTF-8
            // (e.g. saved in Windows-1250) would be lost for good. Refuse it before anything
            // is written or removed.
            let bytes = open
                .vault
                .read_binary(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
            if std::str::from_utf8(&bytes).is_err() {
                return Err(RpcError::invalid_params(format!(
                    "Cannot encrypt {norm}: the file is not valid UTF-8 text"
                )));
            }
            let content = brulion_vault::util::decode_utf8(&bytes);
            let stem = paths::strip_markdown_extension(&norm);
            let desired = format!("{stem}.{ENCRYPTED_NOTE_EXTENSION}");
            let unique = paths::unique_path(&desired, |cand| open.vault.exists(cand));
            (content, unique)
        };

        let pw = SecureBytes::from_utf8(&params.password);
        let note_key = meld::derive_note_key(&pw, None, meld::DEFAULT_ITERATIONS);
        let encrypted_json = meld::write_note_file_with_key(&plaintext, &note_key, &hint, None)
            .ok_or_else(|| RpcError::internal("Failed to encrypt note"))?;

        let ctx = self.view_context();
        let language = self.settings.language;
        let fs = Arc::clone(&self.fs);
        let (vault_path, detail) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            with_newest(|| {
                keep_habit_days_of(fs.as_ref(), &mut open.vault, &open.index, &norm, language)
            })?;
            if !open
                .vault
                .write_text(&target_path, &encrypted_json, ChangeSource::User)
            {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            if !open.vault.remove_permanently(&norm, ChangeSource::User) {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
            purge_plaintext_traces(&mut open.vault, &norm, &target_path, &self.time_zone);
            open.sync_events();
            if open.favorites.remove(&norm) {
                save_favorite(&mut open.vault, &norm, false);
                save_favorite(&mut open.vault, &target_path, true);
                open.favorites.insert(target_path.clone());
            }
            self.sessions.remove(&norm);
            let session = self
                .sessions
                .entry(target_path.clone())
                .or_insert_with(|| PageEditorSession::from_source(&plaintext));
            session.sync_from_source(&plaintext);
            let detail = build_unlocked_encrypted_page_detail(
                &mut open.vault,
                session,
                &target_path,
                &plaintext,
                &hint,
                &open.favorites,
                &ctx,
            );
            (open.vault.root_path().to_string(), detail)
        };

        let now = self.moment();
        self.security.lock_page(&norm);
        self.security.remember_password(&target_path, &pw, now);
        self.security.store_unlocked_note(
            &target_path,
            UnlockedNoteEntry {
                key: note_key,
                hint,
                read: encrypted_json.into_bytes(),
            },
        );
        self.retarget_tabs(&norm, &target_path, &detail.title);
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });

        Ok(EncryptionNoteTransformResult {
            ok: true,
            page_id: target_path.clone(),
            path: target_path,
            page: Some(detail),
            error: None,
        })
    }

    pub(super) fn encryption_decrypt_note_permanently(
        &mut self,
        params: &EncryptionDecryptNoteParams,
    ) -> Result<EncryptionNoteTransformResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if !is_encrypted_note_path(&norm) {
            return Err(RpcError::invalid_params(format!(
                "Note is not an encrypted .mdenc note: {norm}"
            )));
        }

        let (raw, target_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let raw = open
                .vault
                .read_text(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
            let stem = strip_encrypted_extension(&norm);
            let desired = format!("{stem}.md");
            let unique = paths::unique_path(&desired, |cand| open.vault.exists(cand));
            (raw, unique)
        };

        let pw = SecureBytes::from_utf8(&params.password);
        let decrypted = match meld::decrypt_note(&raw, &pw) {
            Ok(plain) => plain,
            Err(failure) => {
                return Ok(EncryptionNoteTransformResult {
                    ok: false,
                    page_id: norm.clone(),
                    path: norm,
                    page: None,
                    error: Some(localized_encryption_failure(
                        failure,
                        self.settings.language,
                    )),
                });
            }
        };

        let ctx = self.view_context();
        let planning_ctx = self.planning_context();
        let fs = Arc::clone(&self.fs);
        let decrypted_text = decrypted.as_str();
        let (vault_path, detail, modified_habit_notes) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let dialect = dialect_config(open.vault.config());
            let cleared_day_and_ids = journal_date_from_path(&target_path, &dialect).map(|day| {
                let day_iso = iso_date(day);
                let ids = cleared_habit_ids_for_day(fs.as_ref(), open.vault.root_path(), &day_iso);
                (day_iso, ids)
            });
            if !open
                .vault
                .write_text(&target_path, decrypted_text, ChangeSource::User)
            {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            if !open.vault.remove_permanently(&norm, ChangeSource::User) {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
            let mut modified_habit_notes: Vec<(String, String)> = Vec::new();
            if let Some((day_iso, ids)) = cleared_day_and_ids {
                for habit_id in ids {
                    let log_params = HabitsLogParams {
                        habit_id,
                        date: Some(day_iso.clone()),
                        state: Some(HabitLogState::Clear),
                        value: None,
                    };
                    match with_newest(|| {
                        log_habit(
                            fs.as_ref(),
                            &mut open.vault,
                            &mut open.index,
                            &log_params,
                            planning_ctx.now_local,
                            &planning_ctx.tz,
                            planning_ctx.language,
                        )
                    }) {
                        Ok((_, modified)) => modified_habit_notes.extend(modified),
                        Err(err) if err.code == "not_found" => {}
                        Err(err) => log::warn!(
                            "could not re-apply cleared habit day {day_iso} after decrypting {target_path}: {}",
                            err.message
                        ),
                    }
                }
            }
            let effective_text = if modified_habit_notes.is_empty() {
                decrypted_text.to_string()
            } else {
                open.vault
                    .read_text(&target_path)
                    .unwrap_or_else(|| decrypted_text.to_string())
            };
            if open.favorites.remove(&norm) {
                save_favorite(&mut open.vault, &norm, false);
                save_favorite(&mut open.vault, &target_path, true);
                open.favorites.insert(target_path.clone());
            }
            self.sessions.remove(&norm);
            let session = self
                .sessions
                .entry(target_path.clone())
                .or_insert_with(|| PageEditorSession::from_source(&effective_text));
            session.sync_from_source(&effective_text);
            let detail = build_page_detail(
                &mut open.vault,
                &open.index,
                session,
                &target_path,
                &effective_text,
                &open.favorites,
                &ctx,
            );
            (
                open.vault.root_path().to_string(),
                detail,
                modified_habit_notes,
            )
        };

        if !modified_habit_notes.is_empty() {
            self.follow_habit_check(&modified_habit_notes);
        }
        self.security.lock_page(&norm);
        self.retarget_tabs(&norm, &target_path, &detail.title);
        self.emit(ShellEvent::EncryptionDecrypted { page_id: norm });
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });

        Ok(EncryptionNoteTransformResult {
            ok: true,
            page_id: target_path.clone(),
            path: target_path,
            page: Some(detail),
            error: None,
        })
    }

    pub(super) fn encryption_encrypt_inline(
        &mut self,
        params: &EncryptionEncryptInlineParams,
    ) -> Result<EncryptionEncryptInlineResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if params.text.is_empty() {
            return Err(RpcError::invalid_params("Text to encrypt cannot be empty"));
        }
        if params.password.is_empty() {
            return Err(RpcError::invalid_params(
                "Encryption password cannot be empty",
            ));
        }
        let hint = params.hint.as_deref().unwrap_or("").trim();
        if !is_valid_encrypted_hint(hint) {
            return Err(RpcError::invalid_params(
                "Hint cannot contain 🔐, 💡, or line breaks",
            ));
        }

        let is_enc = is_encrypted_note_path(&norm);
        let content = if is_enc {
            self.resolve_unlocked_encrypted_note(&norm)?
                .ok_or_else(|| self.note_locked(&norm))?
                .0
        } else {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            open.vault
                .read_text(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
        };

        let pw = SecureBytes::from_utf8(&params.password);
        let hidden = params.hidden.unwrap_or(true);
        let fragment = fragments::encrypt_fragment(&params.text, &pw, hint, hidden, None)
            .ok_or_else(|| RpcError::invalid_params("Invalid encrypted fragment hint"))?;

        let range = inline_encryption_range(&content, params)?;
        let updated = match range {
            Some((start_byte, end_byte)) => {
                fragments::replace_range(&content, start_byte, end_byte, &fragment)
            }
            None => {
                if content.is_empty() {
                    format!("{fragment}\n")
                } else if content.ends_with('\n') {
                    format!("{content}{fragment}\n")
                } else {
                    format!("{content}\n{fragment}\n")
                }
            }
        };

        let detail = self.write_note_markdown_preserving_encryption(&norm, &updated)?;
        if range.is_some() {
            // The selection was the page's own text: every earlier snapshot of the page (and the
            // one this write just took of the page as it was) may hold it in plain text, so the
            // page's local version history goes, as with a whole note's encryption
            // (docs/SYNC-ENCRYPTION.md, "Encrypting a note: history and comments"). Text appended
            // from the dialog was never on the page, so its history stays.
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            purge_page_history(&open.vault, &norm);
        }
        let now = self.moment();
        self.security.remember_password(&norm, &pw, now);
        if let Some(span) = find_encrypted_fragments(&fragment).into_iter().next()
            && let Some(payload) = fragment.get(span.payload_from..span.payload_to)
        {
            self.security.cache_decrypted_fragment(
                &norm,
                payload,
                Plaintext::new(params.text.clone()),
            );
        }

        Ok(EncryptionEncryptInlineResult {
            ok: true,
            fragment,
            page: detail,
        })
    }

    pub(super) fn encryption_decrypt_inline(
        &mut self,
        params: &EncryptionDecryptInlineParams,
    ) -> Result<EncryptionDecryptInlineResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        let now = self.moment();

        let is_enc = is_encrypted_note_path(&norm);
        let content = if is_enc {
            self.resolve_unlocked_encrypted_note(&norm)?
                .ok_or_else(|| {
                    RpcError::new(
                        "note_locked",
                        "Encrypted note must be unlocked before decrypting passages",
                    )
                })?
                .0
        } else {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            open.vault
                .read_text(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
        };

        let spans = find_encrypted_fragments(&content);
        let span = spans.get(params.span_index).ok_or_else(|| {
            RpcError::not_found(format!(
                "Encrypted fragment {} not found in '{norm}'",
                params.span_index
            ))
        })?;
        let payload = content
            .get(span.payload_from..span.payload_to)
            .unwrap_or("")
            .to_string();

        let candidates: Vec<SecureBytes> =
            match params.password.as_deref().filter(|p| !p.is_empty()) {
                Some(explicit) => vec![SecureBytes::from_utf8(explicit)],
                None => self.security.candidates(&norm, now),
            };
        if candidates.is_empty() {
            return Ok(EncryptionDecryptInlineResult {
                ok: false,
                plaintext: None,
                page: None,
                error: Some(password_required_message(self.settings.language)),
            });
        }

        let mut last_failure = brulion_encryption::Failure::WrongPassword;
        for pw in candidates {
            match fragments::decrypt_fragment(&content, span, &pw) {
                Ok(plain) => {
                    self.security.remember_password(&norm, &pw, now);
                    if params.permanent == Some(true) {
                        let replaced =
                            fragments::decrypt_in_place(&content, span, &pw).map_err(|f| {
                                RpcError::internal(localized_encryption_failure(
                                    f,
                                    self.settings.language,
                                ))
                            })?;
                        self.security.remove_cached_fragment(&norm, &payload);
                        let detail =
                            self.write_note_markdown_preserving_encryption(&norm, &replaced)?;
                        return Ok(EncryptionDecryptInlineResult {
                            ok: true,
                            plaintext: Some(plain.to_string()),
                            page: Some(detail),
                            error: None,
                        });
                    }
                    let text = plain.to_string();
                    self.security
                        .cache_decrypted_fragment(&norm, &payload, plain);
                    return Ok(EncryptionDecryptInlineResult {
                        ok: true,
                        plaintext: Some(text),
                        page: None,
                        error: None,
                    });
                }
                Err(failure) => {
                    last_failure = failure;
                }
            }
        }

        Ok(EncryptionDecryptInlineResult {
            ok: false,
            plaintext: None,
            page: None,
            error: Some(localized_encryption_failure(
                last_failure,
                self.settings.language,
            )),
        })
    }

    pub(super) fn write_note_markdown_preserving_encryption(
        &mut self,
        norm: &str,
        markdown: &str,
    ) -> Result<PageDetail, RpcError> {
        let ctx = self.view_context();
        if is_encrypted_note_path(norm) {
            let hint = self.encrypt_and_write_unlocked_note(norm, markdown)?;
            let (vault_path, detail) = {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let session = self
                    .sessions
                    .entry(norm.to_string())
                    .or_insert_with(|| PageEditorSession::from_source(markdown));
                session.sync_from_source(markdown);
                let detail = build_unlocked_encrypted_page_detail(
                    &mut open.vault,
                    session,
                    norm,
                    markdown,
                    &hint,
                    &open.favorites,
                    &ctx,
                );
                (open.vault.root_path().to_string(), detail)
            };
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
            return Ok(detail);
        }

        let (vault_path, is_journal, detail) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let dialect = dialect_config(open.vault.config());
            let is_journal = journal_date_from_path(norm, &dialect).is_some();
            open.vault.set_history_reason("edit");
            let wrote = open.vault.write_text(norm, markdown, ChangeSource::User);
            open.vault.set_history_reason("");
            if !wrote {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
            let session = self
                .sessions
                .entry(norm.to_string())
                .or_insert_with(|| PageEditorSession::from_source(markdown));
            session.sync_from_source(markdown);
            let detail = build_page_detail(
                &mut open.vault,
                &open.index,
                session,
                norm,
                markdown,
                &open.favorites,
                &ctx,
            );
            (open.vault.root_path().to_string(), is_journal, detail)
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: if is_journal {
                VaultChangeReason::Journal
            } else {
                VaultChangeReason::Pages
            },
        });
        Ok(detail)
    }

    /// The open notebook with what a change of its notes needs (`crate::open_notes`).
    pub(super) fn open_notes(&mut self) -> Result<OpenNotes<'_>, RpcError> {
        let now = self.moment();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        Ok(OpenNotes {
            vault: &mut open.vault,
            index: &mut open.index,
            stats_cache: &mut open.stats_cache,
            threads_changed: &mut open.threads_changed,
            sessions: &mut self.sessions,
            security: &mut self.security,
            now,
            language: self.settings.language,
            warning: None,
        })
    }

    /// Tells the windows of [`OpenNotes::warning`], once the change is done.
    pub(super) fn warn(&mut self, warning: Option<String>) {
        let Some(message) = warning else {
            return;
        };
        self.emit(ShellEvent::Toast {
            id: "encrypted-day-reminder".to_owned(),
            message,
            tone: Some(ToastTone::Warning),
            action_label: None,
            action_command_id: None,
        });
    }

    pub(super) fn resolve_unlocked_encrypted_note(
        &mut self,
        norm: &str,
    ) -> Result<Option<(String, String)>, RpcError> {
        self.open_notes()?.unlocked_text(norm)
    }

    pub(super) fn unlocked_flashcard_overlays(
        &mut self,
    ) -> Result<Vec<(String, String)>, RpcError> {
        let Some(open) = self.open.as_ref() else {
            return Err(RpcError::vault_not_open());
        };
        let enc_paths: Vec<String> = open
            .vault
            .markdown_files()
            .into_iter()
            .filter(|f| {
                is_encrypted_note_path(&f.path) && self.security.unlocked_note(&f.path).is_some()
            })
            .map(|f| f.path)
            .collect();
        let mut out = Vec::with_capacity(enc_paths.len());
        for path in enc_paths {
            if let Some((plaintext, _)) = self.resolve_unlocked_encrypted_note(&path)? {
                out.push((path, plaintext));
            }
        }
        Ok(out)
    }

    pub(super) fn encrypted_text_to_change(&mut self, norm: &str) -> Result<String, RpcError> {
        self.open_notes()?.encrypted_text_to_change(norm)
    }

    /// Refuses a text for the whole note that does not say what it was made of, once the note's
    /// time is over: a window has the empty page of a locked note by then, and a text made of that
    /// one (a dictation, a template) would replace all the note holds.
    pub(super) fn refuse_whole_text_when_locked(&self, norm: &str) -> Result<(), RpcError> {
        match self.security.unlocked_note(norm) {
            Some(_) => Ok(()),
            None => Err(self.note_locked(norm)),
        }
    }

    pub(super) fn encrypt_and_write_unlocked_note(
        &mut self,
        norm: &str,
        markdown: &str,
    ) -> Result<String, RpcError> {
        self.open_notes()?.write_encrypted(norm, markdown)
    }

    pub(super) fn mono_now(&self) -> i64 {
        i64::try_from(self.clock.monotonic_ms()).unwrap_or(i64::MAX)
    }

    pub(super) fn wall_now(&self) -> i64 {
        self.clock.now_utc_ms()
    }

    pub(super) fn moment(&self) -> Moment {
        Moment {
            mono: self.mono_now(),
            wall: self.wall_now(),
        }
    }

    /// Locks the encrypted notes whose time is over and says so (`encryption.locked`). Their
    /// editor sessions stay for the last saves, whose blocks are named by them, and go with the
    /// keys kept for those. Returns whether it locked them now.
    pub(super) fn expire_secrets(&mut self) -> bool {
        let now = self.moment();
        match self.security.expire_secrets(now) {
            Expired::Nothing => false,
            Expired::Locked => {
                self.encrypted_notes_time_over();
                true
            }
            Expired::Closed(paths) => {
                for path in paths {
                    self.sessions.remove(&path);
                }
                // What a key without a page brought since the lock. (With a note open again, the
                // text goes with the next lock.)
                if !self.security.holds_secrets() {
                    self.forget_vim_text();
                }
                false
            }
        }
    }

    /// The answer to a changed property of an encrypted note: none of them when the change came
    /// after its time was over.
    pub(super) fn encrypted_note_properties(
        &self,
        norm: &str,
        properties: Vec<crate::protocol::PageProperty>,
    ) -> PagePropertiesResult {
        let locked = self.security.unlocked_note(norm).is_none();
        PagePropertiesResult {
            properties: if locked { Vec::new() } else { properties },
            locked,
        }
    }

    /// A refused save tells the text the note has now, for the two to be joined; but not that of
    /// a locked note, into which a save on its way still comes for a moment.
    pub(super) fn without_locked_text(&self, err: RpcError) -> RpcError {
        let locked = err.conflict.as_ref().and_then(|conflict| {
            normalize_page_id(&conflict.page_id).ok().filter(|norm| {
                is_encrypted_note_path(norm) && self.security.unlocked_note(norm).is_none()
            })
        });
        match locked {
            Some(norm) => self.note_locked(&norm),
            None => err,
        }
    }

    pub(super) fn note_locked(&self, norm: &str) -> RpcError {
        note_locked_error(&note_display_title(norm), self.settings.language)
    }

    /// Every encrypted note was just locked; the windows are told when they had something to drop
    /// (`held`, `SecurityState::windows_hold_secrets` before the lock).
    pub(super) fn encrypted_notes_locked(&mut self, held: bool, by_hand: bool) {
        self.drop_encrypted_sessions();
        self.spell.on_secrets_locked();
        self.forget_vim_text();
        if held {
            self.security.windows_told_of_lock(by_hand);
            self.emit(ShellEvent::EncryptionLocked {
                page_id: None,
                time_over: false,
                by_hand,
            });
        }
    }

    /// Another notebook was opened, or this one closed: its open notes went with it, and every
    /// window drops what it keeps of them. (The same notebook opened again keeps them open.)
    pub(super) fn notebook_secrets_gone(&mut self, held: bool) {
        if held && !self.security.windows_hold_secrets() {
            self.encrypted_notes_locked(true, false);
        }
    }

    pub(super) fn encrypted_notes_time_over(&mut self) {
        self.forget_vim_text();
        self.spell.on_secrets_locked();
        self.emit(ShellEvent::EncryptionLocked {
            page_id: None,
            time_over: true,
            by_hand: false,
        });
    }

    pub(super) fn drop_encrypted_sessions(&mut self) {
        self.sessions
            .retain(|path, _| !is_encrypted_note_path(path));
    }

    pub(super) fn dispatch_security(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "lock.status" => reply::<rpc_method::LockStatus>(method, self.lock_status()),
            "lock.unlock" => {
                let p: LockUnlockParams = parse_params::<rpc_method::LockUnlock>(method, params)?;
                reply::<rpc_method::LockUnlock>(method, self.lock_unlock(&p))
            }
            "lock.lock" => reply::<rpc_method::LockLock>(method, self.lock_now()),
            "lock.configure" => {
                let p: LockConfigureParams =
                    parse_optional_params::<rpc_method::LockConfigure>(method, params)?;
                reply::<rpc_method::LockConfigure>(method, self.lock_configure(&p)?)
            }
            "lock.activity" => {
                let p: LockActivityParams =
                    parse_params::<rpc_method::LockActivity>(method, params)?;
                reply::<rpc_method::LockActivity>(method, self.lock_activity(&p))
            }
            "encryption.status" => {
                let p: PageIdParams = parse_params::<rpc_method::EncryptionStatus>(method, params)?;
                reply::<rpc_method::EncryptionStatus>(method, self.encryption_status(&p.page_id)?)
            }
            "encryption.unlockNote" => {
                let p: EncryptionUnlockNoteParams =
                    parse_params::<rpc_method::EncryptionUnlockNote>(method, params)?;
                reply::<rpc_method::EncryptionUnlockNote>(method, self.encryption_unlock_note(&p)?)
            }
            "encryption.lockNote" => {
                let p: EncryptionLockNoteParams =
                    parse_optional_params::<rpc_method::EncryptionLockNote>(method, params)?;
                reply::<rpc_method::EncryptionLockNote>(method, self.encryption_lock_note(&p)?)
            }
            "encryption.encryptNote" => {
                let p: EncryptionEncryptNoteParams =
                    parse_params::<rpc_method::EncryptionEncryptNote>(method, params)?;
                let result = self.encryption_encrypt_note(&p)?;
                self.forget_replaced_text(&p.page_id);
                reply::<rpc_method::EncryptionEncryptNote>(method, result)
            }
            "encryption.decryptNotePermanently" => {
                let p: EncryptionDecryptNoteParams =
                    parse_params::<rpc_method::EncryptionDecryptNotePermanently>(method, params)?;
                reply::<rpc_method::EncryptionDecryptNotePermanently>(
                    method,
                    self.encryption_decrypt_note_permanently(&p)?,
                )
            }
            "encryption.encryptInline" => {
                let p: EncryptionEncryptInlineParams =
                    parse_params::<rpc_method::EncryptionEncryptInline>(method, params)?;
                let result = self.encryption_encrypt_inline(&p)?;
                self.forget_replaced_text(&p.page_id);
                reply::<rpc_method::EncryptionEncryptInline>(method, result)
            }
            "encryption.decryptInline" => {
                let p: EncryptionDecryptInlineParams =
                    parse_params::<rpc_method::EncryptionDecryptInline>(method, params)?;
                reply::<rpc_method::EncryptionDecryptInline>(
                    method,
                    self.encryption_decrypt_inline(&p)?,
                )
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}

#[cfg(test)]
mod encrypt_inline_range_tests {
    use super::exact_utf16_to_byte_offset;

    #[test]
    fn exact_utf16_offsets_map_only_to_character_boundaries() {
        let text = "🔐 Łódź";
        assert_eq!(exact_utf16_to_byte_offset(text, 0), Some(0));
        assert_eq!(exact_utf16_to_byte_offset(text, 1), None, "inside 🔐");
        assert_eq!(exact_utf16_to_byte_offset(text, 2), Some(4));
        assert_eq!(exact_utf16_to_byte_offset(text, 3), Some(5));
        assert_eq!(exact_utf16_to_byte_offset(text, 4), Some(7), "after Ł");
        assert_eq!(exact_utf16_to_byte_offset(text, 7), Some(text.len()));
        assert_eq!(exact_utf16_to_byte_offset(text, 8), None, "past the end");
        assert_eq!(exact_utf16_to_byte_offset("", 0), Some(0));
        assert_eq!(exact_utf16_to_byte_offset("", 1), None);
    }
}
