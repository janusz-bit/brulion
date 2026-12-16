//! End-to-end lifecycle of encrypted pages through [`WorkspaceEncryption`] on a real notebook:
//! encrypt → rename → a wrong password (nothing changes) → the right Polish password → decrypt
//! back to the very same bytes (CRLF, no final newline). Also a mixed workspace's refusals, an
//! edit between queuing and finishing a conversion, a page rewritten elsewhere under another
//! password, and a password change.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_app_workspace_ops::workspaceencryption::{
    EncryptionEvent, EncryptionHost, PageWriteResult, WorkspaceEncryption,
};
use brulion_crypto::SecureBytes;
use brulion_encryption::{DEFAULT_ITERATIONS, Failure, decrypt_note, write_note_file};
use brulion_notebook::pages::relocate;
use brulion_notebook::session::{Notebook, NotebookOptions};
use brulion_vault::{ChangeSource, StdFs, SystemClock, WriteOutcome};

const PASSWORD: &str = "Źdźbło trawy ąćęłńóśźż";
const SECRET: &str = "kołowrotek-ąćęłńóśźż-42";

/// CRLF lines, a tab, trailing spaces, an emoji, no final newline.
fn note_bytes() -> String {
    format!("# Notatka żółw\r\n- PIN: {SECRET}\t \r\n\r\n- [[Spis]] 🐢\r\nostatnia linia bez końca")
}

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "brulion-app-workspace-ops-enc-life-{}-{tag}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Host {
    nb: Notebook,
    root: String,
    state: String,
}

impl Host {
    fn open(tmp: &TempDir, files: &[(&str, &[u8])]) -> Self {
        let root = tmp.0.join("notatnik").to_string_lossy().replace('\\', "/");
        let state = format!("{root}-state");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        for (path, bytes) in files {
            let file = format!("{root}/{path}");
            std::fs::create_dir_all(Path::new(&file).parent().unwrap()).unwrap();
            std::fs::write(&file, bytes).unwrap();
        }
        let mut nb = Notebook::open(
            &root,
            NotebookOptions {
                state_dir: state.clone(),
                ..NotebookOptions::default()
            },
            Arc::new(StdFs::new()),
            Arc::new(SystemClock),
        )
        .expect("open notebook");
        let _ = nb.index();
        Self { nb, root, state }
    }

    fn raw(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(format!("{}/{path}", self.root)).ok()
    }

    fn there(&self, path: &str) -> bool {
        Path::new(&format!("{}/{path}", self.root)).exists()
    }

    /// Every file of the notebook (not its state folder) with its bytes.
    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut stack = vec![PathBuf::from(&self.root)];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    let rel = path
                        .strip_prefix(&self.root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.insert(rel, std::fs::read(&path).unwrap());
                }
            }
        }
        out
    }

    /// Files under the notebook and its state folder holding `secret` (UTF-8 or UTF-16).
    fn leaks(&self, secret: &str) -> Vec<String> {
        let needles = [
            secret.as_bytes().to_vec(),
            secret
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<u8>>(),
            secret
                .encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<u8>>(),
        ];
        let mut found = Vec::new();
        let mut stack = vec![PathBuf::from(&self.root), PathBuf::from(&self.state)];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let bytes = std::fs::read(&path).unwrap_or_default();
                if needles
                    .iter()
                    .any(|n| bytes.windows(n.len()).any(|w| w == n.as_slice()))
                {
                    found.push(path.to_string_lossy().into_owned());
                }
            }
        }
        found
    }

    fn rename(&mut self, from: &str, to: &str) -> String {
        let moved = EncryptionHost::relocate(self, from, to).expect("rename");
        assert_eq!(moved, to);
        moved
    }
}

impl EncryptionHost for Host {
    fn is_open(&self) -> bool {
        true
    }

    fn exists(&mut self, path: &str) -> bool {
        self.nb.vault().exists(path)
    }

    fn existing_case(&mut self, path: &str) -> String {
        self.nb.vault().existing_case(path)
    }

    fn read(&mut self, path: &str) -> Option<String> {
        self.nb.vault().read_text(path)
    }

    fn write_if_unchanged(&mut self, path: &str, content: &str, expected: &str) -> PageWriteResult {
        let outcome =
            self.nb
                .vault()
                .write_text_if_unchanged(path, content, expected, ChangeSource::User);
        self.nb.sync();
        match outcome {
            WriteOutcome::Written => PageWriteResult::Written,
            WriteOutcome::Changed => PageWriteResult::Changed,
            WriteOutcome::Failed => PageWriteResult::Failed,
        }
    }

    fn relocate(&mut self, from: &str, to: &str) -> Option<String> {
        let (vault, index) = self.nb.vault_and_index();
        let res = relocate(vault, Some(index), from, to, ChangeSource::User, None);
        self.nb.sync();
        (!res.path.is_empty()).then_some(res.path)
    }

    fn create_binary(&mut self, path: &str, bytes: &[u8]) -> Result<String, String> {
        let created = self
            .nb
            .vault()
            .create_binary(path, bytes, ChangeSource::User);
        self.nb.sync();
        if created.is_empty() {
            Err("could not create file".to_owned())
        } else {
            Ok(created)
        }
    }

    fn new_pages_folder(&self) -> String {
        String::new()
    }

    fn remove_history(&mut self, path: &str) {
        if let Some(history) = self.nb.vault().history() {
            history.remove(path);
        }
    }

    fn save_index_cache_if_dirty(&mut self) {}

    fn request_save_open_editors(&mut self) {}

    fn wait_for_writes(&mut self) {}

    fn copy_sensitive_text(&mut self, _text: &str) -> bool {
        true
    }
}

fn unlock(enc: &mut WorkspaceEncryption, host: &mut Host, path: &str, pw: &str) -> (bool, String) {
    let id = enc.unlock_page(host, path, pw, false);
    enc.run_pending_sync(host);
    enc.take_events()
        .into_iter()
        .find_map(|ev| match ev {
            EncryptionEvent::PageUnlocked { id: e, ok, error } if e == id => Some((ok, error)),
            _ => None,
        })
        .expect("PageUnlocked event")
}

fn converted(enc: &mut WorkspaceEncryption, host: &mut Host, id: i32) -> (String, String) {
    enc.run_pending_sync(host);
    enc.take_events()
        .into_iter()
        .find_map(|ev| match ev {
            EncryptionEvent::PageConverted { id: e, path, error } if e == id => Some((path, error)),
            _ => None,
        })
        .expect("PageConverted event")
}

fn encrypt(enc: &mut WorkspaceEncryption, host: &mut Host, path: &str, pw: &str) -> String {
    let id = enc.encrypt_page(host, path, pw, "źdźbło", true);
    let (moved, error) = converted(enc, host, id);
    assert_eq!(error, "");
    assert!(!moved.is_empty());
    moved
}

// ---- The whole lifecycle ------------------------------------------------------------------------

#[test]
fn encrypt_rename_wrong_password_then_right_password_decrypts_to_the_same_bytes() {
    let tmp = TempDir::new("life");
    let original = note_bytes();
    let spis = "- zobacz [[Notatka żółw]]\r\n";
    let mut host = Host::open(
        &tmp,
        &[
            ("Sejf/Notatka żółw.md", original.as_bytes()),
            ("Spis.md", spis.as_bytes()),
        ],
    );
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));

    let encrypted = encrypt(&mut enc, &mut host, "Sejf/Notatka żółw.md", PASSWORD);
    assert_eq!(encrypted, "Sejf/Notatka żółw.mdenc");
    assert!(!host.there("Sejf/Notatka żółw.md"));
    assert!(host.leaks(SECRET).is_empty(), "{:?}", host.leaks(SECRET));
    let info = enc.page_info(&mut host, &encrypted);
    assert!(info.ok && info.exists && !info.blank, "{info:?}");
    assert_eq!(info.hint, "źdźbło");
    // The ciphertext itself holds the exact plaintext bytes.
    let file = String::from_utf8(host.raw(&encrypted).unwrap()).unwrap();
    assert_eq!(
        *decrypt_note(&file, &SecureBytes::from_utf8(PASSWORD)).unwrap(),
        original
    );

    // Lock, then rename the locked page into another folder with a Polish name.
    enc.lock_all(&mut host);
    assert!(!enc.is_page_unlocked(&encrypted));
    let renamed = host.rename(&encrypted, "Skarbiec/Żółw ąćęłńóśźż.mdenc");
    enc.on_path_renamed(&encrypted, &renamed);
    let ciphertext = host.raw(&renamed).expect("renamed file");
    assert_eq!(
        ciphertext,
        file.as_bytes(),
        "a rename never rewrites ciphertext"
    );
    assert!(
        String::from_utf8(host.raw("Spis.md").unwrap())
            .unwrap()
            .contains("Żółw ąćęłńóśźż"),
        "links follow the rename"
    );

    // Decrypting a locked page is refused and changes nothing.
    let before = host.snapshot();
    let id = enc.decrypt_page(&mut host, &renamed);
    let (path, error) = converted(&mut enc, &mut host, id);
    assert_eq!(path, "");
    assert!(!error.is_empty());
    assert_eq!(host.snapshot(), before);

    // Wrong passwords: no session, no plaintext, every byte as it was.
    for wrong in [
        "zdzblo trawy acelnoszz",  // the same without diacritics
        "źdźbło trawy ąćęłńóśźż",  // a lower-case first letter
        "Źdźbło trawy ąćęłńóśźż ", // a trailing space
        "Źdźbło trawy ĄĆĘŁŃÓŚŹŻ",  // capitals
    ] {
        let (ok, error) = unlock(&mut enc, &mut host, &renamed, wrong);
        assert!(!ok, "{wrong:?} must not unlock");
        assert!(!error.is_empty(), "a typed wrong password is told");
        assert!(!enc.is_page_unlocked(&renamed));
        assert!(!enc.unlocked());
        assert_eq!(host.snapshot(), before, "after {wrong:?}");
        assert!(host.leaks(SECRET).is_empty());
    }
    // Nothing to decrypt with after the wrong passwords either.
    let id = enc.decrypt_page(&mut host, &renamed);
    assert_eq!(converted(&mut enc, &mut host, id).0, "");
    assert_eq!(host.snapshot(), before);

    // The right password unlocks the renamed page; decrypting gives back the very same bytes.
    let (ok, error) = unlock(&mut enc, &mut host, &renamed, PASSWORD);
    assert!(ok, "{error}");
    assert!(enc.is_page_unlocked(&renamed));
    assert_eq!(*enc.page_session(&renamed).unwrap().last_text, original);
    let id = enc.decrypt_page(&mut host, &renamed);
    let (plain, error) = converted(&mut enc, &mut host, id);
    assert_eq!(plain, "Skarbiec/Żółw ąćęłńóśźż.md", "{error}");
    assert_eq!(host.raw(&plain).unwrap(), original.as_bytes());
    assert!(!host.there(&renamed));
    assert!(!enc.is_page_unlocked(&renamed));
    assert!(!enc.is_page_unlocked(&plain));
    assert!(
        String::from_utf8(host.raw("Spis.md").unwrap())
            .unwrap()
            .ends_with("]]\r\n"),
        "the link note keeps its CRLF"
    );
}

#[test]
fn renaming_an_unlocked_page_or_its_folder_moves_its_session() {
    let tmp = TempDir::new("rename-unlocked");
    let original = note_bytes();
    let mut host = Host::open(&tmp, &[("Sejf/Notatka żółw.md", original.as_bytes())]);
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));
    let encrypted = encrypt(&mut enc, &mut host, "Sejf/Notatka żółw.md", PASSWORD);
    assert!(enc.is_page_unlocked(&encrypted));

    // A file rename while unlocked: the session follows; decrypting at the new path works.
    let renamed = host.rename(&encrypted, "Sejf/Łódź.mdenc");
    enc.on_path_renamed(&encrypted, &renamed);
    assert!(!enc.is_page_unlocked(&encrypted));
    assert!(enc.is_page_unlocked(&renamed));

    // A folder rename moves sessions beneath it (and only those).
    enc.on_path_renamed("Sejf", "Skrytka ż");
    assert!(enc.is_page_unlocked("Skrytka ż/Łódź.mdenc"));
    enc.on_path_renamed("Skrytka ż", "Sejf");
    assert!(enc.is_page_unlocked(&renamed));
    enc.on_path_renamed("Se", "Inne");
    assert!(enc.is_page_unlocked(&renamed), "a name prefix is no folder");

    let id = enc.decrypt_page(&mut host, &renamed);
    let (plain, error) = converted(&mut enc, &mut host, id);
    assert_eq!(plain, "Sejf/Łódź.md", "{error}");
    assert_eq!(host.raw(&plain).unwrap(), original.as_bytes());

    // A rename to something that is no encrypted page drops the session instead.
    let again = encrypt(&mut enc, &mut host, &plain, PASSWORD);
    enc.on_path_renamed(&again, "Sejf/Łódź.txt");
    assert!(!enc.is_page_unlocked(&again));
    assert!(!enc.is_page_unlocked("Sejf/Łódź.txt"));
}

// ---- A mixed workspace: refusals change nothing --------------------------------------------------

#[test]
fn refusals_in_a_mixed_workspace_leave_every_byte_alone() {
    let tmp = TempDir::new("mixed");
    let plain = "- jawna ąę\r\n";
    let other_cipher = write_note_file(
        "- inna tajemnica\r\n",
        &SecureBytes::from_utf8("inne"),
        "",
        None,
        DEFAULT_ITERATIONS,
    );
    let mut host = Host::open(
        &tmp,
        &[
            ("Jawna.md", plain.as_bytes()),
            ("Para.md", b"- para\n"),
            ("Para.mdenc", other_cipher.as_bytes()),
            ("Obraz.txt", b"nie notatka"),
            ("Sejf/Notatka żółw.md", note_bytes().as_bytes()),
        ],
    );
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));
    let before = host.snapshot();

    let refuse = |enc: &mut WorkspaceEncryption, host: &mut Host, id: i32, what: &str| {
        let (path, error) = converted(enc, host, id);
        assert_eq!(path, "", "{what}");
        assert!(!error.is_empty(), "{what}");
        error
    };
    let id = enc.encrypt_page(&mut host, "Para.mdenc", PASSWORD, "", false);
    refuse(&mut enc, &mut host, id, "already encrypted");
    let id = enc.encrypt_page(&mut host, "Para.md", PASSWORD, "", false);
    let error = refuse(&mut enc, &mut host, id, "target exists");
    assert!(error.contains("Para.mdenc"), "{error}");
    let id = enc.encrypt_page(&mut host, "Obraz.txt", PASSWORD, "", false);
    refuse(&mut enc, &mut host, id, "not Markdown");
    let id = enc.encrypt_page(&mut host, "Brak żadnej.md", PASSWORD, "", false);
    refuse(&mut enc, &mut host, id, "missing");
    let id = enc.encrypt_page(&mut host, "Jawna.md", "", "", false);
    refuse(&mut enc, &mut host, id, "empty password");
    for hint in ["z 🔐", "z 💡", "dwie\nlinie", "dwie\r\nlinie"] {
        let id = enc.encrypt_page(&mut host, "Jawna.md", PASSWORD, hint, false);
        refuse(&mut enc, &mut host, id, hint);
    }
    let id = enc.change_page_password(&mut host, "Para.mdenc", "nowe", "", false);
    refuse(&mut enc, &mut host, id, "change while locked");
    assert!(enc.take_jobs().is_empty(), "no crypto work was queued");
    assert_eq!(host.snapshot(), before);

    // An unlocked page whose Markdown name is taken is not decrypted, and stays unlocked.
    let (ok, error) = unlock(&mut enc, &mut host, "Para.mdenc", "inne");
    assert!(ok, "{error}");
    let id = enc.decrypt_page(&mut host, "Para.mdenc");
    let error = refuse(&mut enc, &mut host, id, "decrypt target exists");
    assert!(error.contains("Para.md"), "{error}");
    assert!(enc.is_page_unlocked("Para.mdenc"));
    assert_eq!(host.snapshot(), before);

    // The plain notes beside encrypted ones convert fine, and only they change.
    let moved = encrypt(&mut enc, &mut host, "Jawna.md", PASSWORD);
    let after = host.snapshot();
    for (path, bytes) in &before {
        if path != "Jawna.md" {
            assert_eq!(after.get(path), Some(bytes), "{path}");
        }
    }
    assert!(after.contains_key(&moved) && !after.contains_key("Jawna.md"));
}

// ---- Edits and other passwords meanwhile ---------------------------------------------------------

#[test]
fn an_edit_while_the_key_is_derived_is_never_overwritten() {
    let tmp = TempDir::new("edit-meanwhile");
    let mut host = Host::open(&tmp, &[("Sejf/Notatka żółw.md", note_bytes().as_bytes())]);
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));

    let id = enc.encrypt_page(&mut host, "Sejf/Notatka żółw.md", PASSWORD, "", true);
    assert!(enc.busy());
    let jobs = enc.take_jobs();
    assert_eq!(jobs.len(), 1);
    // The job runs (on a worker) while the note is edited elsewhere.
    let result = jobs.into_iter().next().unwrap().run();
    let edited = "- dopisane z telefonu: źdźbło\r\n";
    assert!(
        host.nb
            .vault()
            .write_text("Sejf/Notatka żółw.md", edited, ChangeSource::External)
    );
    enc.finish_job(&mut host, result);
    assert!(!enc.busy());
    let (path, error) = enc
        .take_events()
        .into_iter()
        .find_map(|ev| match ev {
            EncryptionEvent::PageConverted { id: e, path, error } if e == id => Some((path, error)),
            _ => None,
        })
        .expect("PageConverted");
    assert_eq!(path, "");
    assert!(!error.is_empty());
    assert_eq!(host.raw("Sejf/Notatka żółw.md").unwrap(), edited.as_bytes());
    assert!(!host.there("Sejf/Notatka żółw.mdenc"));
    assert!(!enc.unlocked());
}

#[test]
fn a_page_rewritten_under_another_password_is_not_decrypted() {
    let tmp = TempDir::new("foreign");
    let mut host = Host::open(&tmp, &[("Sejf/Notatka żółw.md", note_bytes().as_bytes())]);
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));
    let encrypted = encrypt(&mut enc, &mut host, "Sejf/Notatka żółw.md", PASSWORD);

    // Another device saves the page under another password while it is unlocked here.
    let foreign = write_note_file(
        "- obcy tekst\r\n",
        &SecureBytes::from_utf8("cudze hasło"),
        "",
        None,
        DEFAULT_ITERATIONS,
    );
    std::fs::write(format!("{}/{encrypted}", host.root), &foreign).unwrap();
    let _ = host.nb.vault().rescan();
    host.nb.sync();

    let before = host.snapshot();
    let id = enc.decrypt_page(&mut host, &encrypted);
    let (path, error) = converted(&mut enc, &mut host, id);
    assert_eq!(path, "");
    assert!(!error.is_empty());
    assert_eq!(host.snapshot(), before, "no rename, no plaintext written");
    assert!(!host.there("Sejf/Notatka żółw.md"));
    assert_eq!(
        decrypt_note(&foreign, &SecureBytes::from_utf8(PASSWORD)).unwrap_err(),
        Failure::WrongPassword
    );
}

#[test]
fn changing_to_a_polish_password_retires_the_old_one() {
    let tmp = TempDir::new("change");
    let original = note_bytes();
    let mut host = Host::open(&tmp, &[("Notatka żółw.md", original.as_bytes())]);
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));
    let encrypted = encrypt(&mut enc, &mut host, "Notatka żółw.md", "stare hasło");

    let id = enc.change_page_password(&mut host, &encrypted, PASSWORD, "trawa 🌱", true);
    let (path, error) = converted(&mut enc, &mut host, id);
    assert_eq!(path, encrypted, "{error}");
    assert_eq!(enc.page_info(&mut host, &encrypted).hint, "trawa 🌱");
    enc.lock_all(&mut host);
    let before = host.snapshot();

    let (ok, _) = unlock(&mut enc, &mut host, &encrypted, "stare hasło");
    assert!(!ok, "the old password is retired");
    assert_eq!(host.snapshot(), before);
    let (ok, error) = unlock(&mut enc, &mut host, &encrypted, PASSWORD);
    assert!(ok, "{error}");
    let id = enc.decrypt_page(&mut host, &encrypted);
    let (plain, error) = converted(&mut enc, &mut host, id);
    assert_eq!(plain, "Notatka żółw.md", "{error}");
    assert_eq!(host.raw(&plain).unwrap(), original.as_bytes());
}
