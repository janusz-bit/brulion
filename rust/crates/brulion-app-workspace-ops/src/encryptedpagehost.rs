//! Transparent encrypting/decrypting wrapper around a page file host
//! (`src/app/shell/encryptedpagehost.h/.cpp`): forwards ordinary pages unchanged while
//! transparently decrypting unlocked `.mdenc` pages on read and re-encrypting them (v3 JSON,
//! same salt, fresh IV) on write with exact compare-and-swap on ciphertext.

use brulion_encryption::{
    Failure, Plaintext, open_note, open_note_with_key, write_note_file_with_key,
};
use brulion_markdown::is_encrypted_note_path;

use crate::workspaceencryption::{PageWriteResult, WorkspaceEncryption};

/// Narrow file-and-task host interface wrapped by [`EncryptedPageHost`].
pub trait PageFileHost {
    fn read(&mut self, path: &str) -> Option<String>;
    fn write(&mut self, path: &str, content: &str) -> bool;
    fn write_if_unchanged(&mut self, path: &str, content: &str, expected: &str) -> PageWriteResult;
    fn request_save_open_editors(&mut self) {}
    fn wait_for_writes(&mut self);
    fn holds_text(&self, path: &str, text: &str) -> bool;
    fn ensure_block_id(&mut self, path: &str, line: usize) -> String;
    fn set_task_status(&mut self, path: &str, line: usize, status: &str) -> bool;
}

/// Transparent encryption layer for page editors (`brulion::shell::EncryptedPageHost`).
///
/// When an unlocked `.mdenc` file is overwritten elsewhere under another password, [`Self::read`]
/// returns the previously displayed Markdown, marks the session foreign so no write can overwrite
/// the remote file, and queues a deferred lockout applied by [`Self::flush_lockouts`] (matching
/// C++'s `QTimer::singleShot(0, ..., pageLockedOut)`).
#[derive(Debug, Default)]
pub struct EncryptedPageHost {
    pending_lockouts: Vec<String>,
}

impl EncryptedPageHost {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_encrypted(&self, path: &str) -> bool {
        is_encrypted_note_path(path)
    }

    /// Reads `path`, decrypting it if it is an unlocked `.mdenc` page; returns `None` for locked
    /// encrypted pages or missing files.
    pub fn read(
        &mut self,
        inner: &mut dyn PageFileHost,
        encryption: &mut WorkspaceEncryption,
        path: &str,
    ) -> Option<String> {
        if !self.is_encrypted(path) {
            return inner.read(path);
        }
        let session = encryption.page_session_mut_with_flush(path, || {
            inner.request_save_open_editors();
            inner.wait_for_writes();
        })?;
        let file = inner.read(path)?;
        if file == session.last_file {
            return Some((*session.last_text).clone());
        }
        let mut note = open_note_with_key(&file, &session.key);
        if note.failure == Some(Failure::WrongPassword) {
            note = open_note(&file, &session.password, None);
        }
        if !note.ok() {
            session.foreign = true;
            self.pending_lockouts.push(path.to_owned());
            return Some((*session.last_text).clone());
        }
        session.key = note.key;
        session.hint = note.hint;
        session.last_file = file;
        session.last_text = note.text;
        Some((*session.last_text).clone())
    }

    /// Writes `content` to `path`, encrypting it if `path` is an unlocked `.mdenc` page.
    pub fn write(
        &mut self,
        inner: &mut dyn PageFileHost,
        encryption: &mut WorkspaceEncryption,
        path: &str,
        content: &str,
    ) -> bool {
        if !self.is_encrypted(path) {
            return inner.write(path, content);
        }
        let sealed = {
            let Some(session) = encryption.page_session_mut_with_flush(path, || {
                inner.request_save_open_editors();
                inner.wait_for_writes();
            }) else {
                return false;
            };
            if session.foreign {
                return false;
            }
            match write_note_file_with_key(content, &session.key, &session.hint, None) {
                Some(file) if !file.is_empty() => file,
                _ => return false,
            }
        };
        if !inner.write(path, &sealed) {
            return false;
        }
        if let Some(session) = encryption.page_session_mut_with_flush(path, || {
            inner.request_save_open_editors();
            inner.wait_for_writes();
        }) {
            session.last_file = sealed;
            session.last_text = Plaintext::from(content.to_owned());
        }
        true
    }

    /// Compare-and-swap write: compares the expected plaintext against the session's last Markdown
    /// and performs CAS against the ciphertext on disk.
    pub fn write_if_unchanged(
        &mut self,
        inner: &mut dyn PageFileHost,
        encryption: &mut WorkspaceEncryption,
        path: &str,
        content: &str,
        expected: &str,
    ) -> PageWriteResult {
        if !self.is_encrypted(path) {
            return inner.write_if_unchanged(path, content, expected);
        }
        let (sealed, expected_file) = {
            let Some(session) = encryption.page_session_mut_with_flush(path, || {
                inner.request_save_open_editors();
                inner.wait_for_writes();
            }) else {
                return PageWriteResult::Failed;
            };
            if session.foreign {
                return PageWriteResult::Failed;
            }
            if expected != session.last_text.as_str() {
                return PageWriteResult::Changed;
            }
            let Some(file) = write_note_file_with_key(content, &session.key, &session.hint, None)
            else {
                return PageWriteResult::Failed;
            };
            (file, session.last_file.clone())
        };
        let result = inner.write_if_unchanged(path, &sealed, &expected_file);
        if result == PageWriteResult::Written
            && let Some(session) = encryption.page_session_mut_with_flush(path, || {
                inner.request_save_open_editors();
                inner.wait_for_writes();
            })
        {
            session.last_file = sealed;
            session.last_text = Plaintext::from(content.to_owned());
        }
        result
    }

    /// Checks whether `path` currently holds `text` (for encrypted pages, checks both the session
    /// plaintext and the underlying ciphertext).
    pub fn holds_text(
        &self,
        inner: &dyn PageFileHost,
        encryption: &WorkspaceEncryption,
        path: &str,
        text: &str,
    ) -> bool {
        if !self.is_encrypted(path) {
            return inner.holds_text(path, text);
        }
        let Some(session) = encryption.page_session(path) else {
            return false;
        };
        !session.foreign
            && text == session.last_text.as_str()
            && inner.holds_text(path, &session.last_file)
    }

    /// Ensures a block id (never on encrypted pages, which are absent from the index).
    pub fn ensure_block_id(&self, inner: &mut dyn PageFileHost, path: &str, line: usize) -> String {
        if self.is_encrypted(path) {
            String::new()
        } else {
            inner.ensure_block_id(path, line)
        }
    }

    /// Sets task status from a query result (never on encrypted pages).
    pub fn set_task_status(
        &self,
        inner: &mut dyn PageFileHost,
        path: &str,
        line: usize,
        status: &str,
    ) -> bool {
        !self.is_encrypted(path) && inner.set_task_status(path, line, status)
    }

    /// Delivers any lockouts deferred during [`Self::read`] (`QTimer::singleShot(0)` in C++).
    pub fn flush_lockouts(&mut self, encryption: &mut WorkspaceEncryption) {
        for path in std::mem::take(&mut self.pending_lockouts) {
            encryption.page_locked_out(&path);
        }
    }

    /// Whether any deferred lockouts are waiting for [`Self::flush_lockouts`].
    pub fn has_pending_lockouts(&self) -> bool {
        !self.pending_lockouts.is_empty()
    }
}
