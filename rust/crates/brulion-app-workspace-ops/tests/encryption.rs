//! Port of all 6 tests from `tests/app/shell/tst_workspace_encryption.cpp` using the exact Meld
//! Encrypt fixtures from `tests/core/encryption/meldfixtures.h`, including byte-for-byte UTF-8 and
//! UTF-16 plaintext-nowhere-on-disk verification.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_app_workspace_ops::encryptedpagehost::{EncryptedPageHost, PageFileHost};
use brulion_app_workspace_ops::workspaceencryption::{
    EncryptionEvent, EncryptionHost, EncryptionSettings, PageWriteResult, WorkspaceEncryption,
};
use brulion_crypto::SecureBytes;
use brulion_encryption::{
    DEFAULT_ITERATIONS, Failure, decrypt_fragment, decrypt_note, encrypt_fragment, read_note_file,
    write_note_file,
};
use brulion_markdown::{encrypted_fragment_at, find_encrypted_fragments};
use brulion_notebook::pages::relocate;
use brulion_notebook::session::{Notebook, NotebookOptions};
use brulion_vault::{ChangeSource, StdFs, SystemClock, WriteOutcome};

const TEXT: &str = "Zażółć gęślą jaźń 🥑\nDruga linia — [[Tajny projekt]] #sekret";
const PASSWORD: &str = "hasło-żółw 🔑";
const FILE_V3: &str = "{\n  \"version\": \"3.0\",\n  \"hint\": \"Podpowiedź: zwierzę\",\n  \"encodedData\": \"p0wpuW/0QcTXi8hsOjrSzOpy0DytLlbc8PLiNvtALLnm1b1nvQLvTkWicCP2xWvCdJbC/Q6obAw4Hl9iAsHsAbEmpTVdHp0DMYjaMoWHosXytPnYI35gS0Q=\",\n  \"kdf\": {\n    \"name\": \"PBKDF2\",\n    \"hash\": \"SHA-512\",\n    \"iterations\": 220000,\n    \"salt\": \"40ShtIjS+ZA7VMyYOnQgdw==\"\n  },\n  \"cipher\": {\n    \"name\": \"AES-GCM\",\n    \"keyLength\": 256,\n    \"iv\": \"y4JctzsdfbNkPWIr\",\n    \"tagLength\": 128\n  }\n}";
const FILE_V2: &str = "{\"version\":\"2.0\",\"hint\":\"stara\",\"encodedData\":\"yGbGtR/Go7PBQBOR/W69RLIPWpWy6TBQkShP+g7NT9wC3T1BAiEwSSbXs9M5WXp3Y7gZSX64SeVD0WsYAAPhjixP/S0eJYS3S3us+idQKxgrRsD3I5keVImUXikf9qyjdSuRycsm8F6OlF6TcIAj90uQKJqeffjotg==\"}";

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "brulion-app-workspace-ops-enc-{}-{}-{id}",
            std::process::id(),
            tag
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path_str(&self, rel: &str) -> String {
        self.0.join(rel).to_string_lossy().replace('\\', "/")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_raw(file: &str, bytes: &[u8]) {
    if let Some(parent) = Path::new(file).parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(file, bytes).unwrap();
}

fn read_raw(file: &str) -> Vec<u8> {
    std::fs::read(file).unwrap_or_default()
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

fn files_holding(dir: &str, secret: &str) -> Vec<String> {
    let utf8 = secret.as_bytes();
    let utf16_le: Vec<u8> = secret.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let utf16_be: Vec<u8> = secret.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let mut files = Vec::new();
    collect_files(Path::new(dir), &mut files);
    let mut found = Vec::new();
    for file in files {
        let bytes = std::fs::read(&file).unwrap_or_default();
        if contains_subslice(&bytes, utf8)
            || contains_subslice(&bytes, &utf16_le)
            || contains_subslice(&bytes, &utf16_be)
        {
            found.push(file.to_string_lossy().into_owned());
        }
    }
    found
}

fn nowhere(root: &str, state: &str, secret: &str) -> Vec<String> {
    let mut found = files_holding(root, secret);
    found.extend(files_holding(state, secret));
    found
}

#[derive(Default)]
struct FakeSettings {
    lock_minutes: Option<i32>,
    remember: Option<bool>,
}

impl EncryptionSettings for FakeSettings {
    fn lock_minutes(&self) -> Option<i32> {
        self.lock_minutes
    }

    fn set_lock_minutes(&mut self, minutes: i32) {
        self.lock_minutes = Some(minutes);
    }

    fn remember_passwords(&self) -> Option<bool> {
        self.remember
    }

    fn set_remember_passwords(&mut self, on: bool) {
        self.remember = Some(on);
    }
}

struct NotebookHost {
    nb: Notebook,
}

impl NotebookHost {
    fn open(tmp: &TempDir, name: &str, files: &[(&str, &[u8])]) -> (Self, String, String) {
        let root = tmp.path_str(name);
        let state = format!("{root}-state");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        for (path, bytes) in files {
            write_raw(&format!("{root}/{path}"), bytes);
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
        (Self { nb }, root, state)
    }
}

impl EncryptionHost for NotebookHost {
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
        if res.path.is_empty() {
            None
        } else {
            Some(res.path)
        }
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

impl PageFileHost for NotebookHost {
    fn read(&mut self, path: &str) -> Option<String> {
        self.nb.vault().read_text(path)
    }

    fn write(&mut self, path: &str, content: &str) -> bool {
        let ok = self
            .nb
            .vault()
            .write_text(path, content, ChangeSource::User);
        self.nb.sync();
        ok
    }

    fn write_if_unchanged(&mut self, path: &str, content: &str, expected: &str) -> PageWriteResult {
        EncryptionHost::write_if_unchanged(self, path, content, expected)
    }

    fn wait_for_writes(&mut self) {}

    fn holds_text(&self, _path: &str, _text: &str) -> bool {
        false
    }

    fn ensure_block_id(&mut self, _path: &str, _line: usize) -> String {
        String::new()
    }

    fn set_task_status(&mut self, _path: &str, _line: usize, _status: &str) -> bool {
        false
    }
}

fn unlock_sync(
    enc: &mut WorkspaceEncryption,
    host: &mut NotebookHost,
    path: &str,
    password: &str,
) -> (bool, String) {
    let id = enc.unlock_page(host, path, password, true);
    enc.run_pending_sync(host);
    for ev in enc.take_events() {
        if let EncryptionEvent::PageUnlocked { id: eid, ok, error } = ev
            && eid == id
        {
            return (ok, error);
        }
    }
    (false, "no PageUnlocked event".to_owned())
}

fn converted_sync(
    enc: &mut WorkspaceEncryption,
    host: &mut NotebookHost,
    id: i32,
) -> (String, String) {
    enc.run_pending_sync(host);
    for ev in enc.take_events() {
        if let EncryptionEvent::PageConverted {
            id: eid,
            path,
            error,
        } = ev
            && eid == id
        {
            return (path, error);
        }
    }
    (String::new(), "no PageConverted event".to_owned())
}

#[test]
fn a_meld_note_opens_edits_and_saves_encrypted() {
    let tmp = TempDir::new("meld");
    let (mut host, root, state) = NotebookHost::open(
        &tmp,
        "notes",
        &[
            ("Sejf.mdenc", FILE_V3.as_bytes()),
            ("Inna.md", "- zwykła strona\n".as_bytes()),
        ],
    );
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));
    assert!(enc.is_encrypted_path("Sejf.mdenc"));
    let info = enc.page_info(&mut host, "Sejf.mdenc");
    assert!(info.ok);
    assert_eq!(info.hint, "Podpowiedź: zwierzę");

    let mut page_host = EncryptedPageHost::new();
    // Locked: editor sees no page and cannot write one.
    assert!(page_host.read(&mut host, &mut enc, "Sejf.mdenc").is_none());
    assert!(!page_host.write(&mut host, &mut enc, "Sejf.mdenc", "- nadpisane\n"));

    let (ok, err) = unlock_sync(&mut enc, &mut host, "Sejf.mdenc", "złe hasło");
    assert!(!ok);
    assert_eq!(err, "Wrong password.");
    let (ok, _) = unlock_sync(&mut enc, &mut host, "Sejf.mdenc", PASSWORD);
    assert!(ok);
    assert!(enc.is_page_unlocked("Sejf.mdenc"));

    assert_eq!(
        page_host.read(&mut host, &mut enc, "Sejf.mdenc").as_deref(),
        Some(TEXT)
    );
    // Plain pages pass through unchanged.
    assert_eq!(
        page_host.read(&mut host, &mut enc, "Inna.md").as_deref(),
        Some("- zwykła strona\n")
    );

    let secret = "Szyfr do sejfu: 7319 żółty";
    let edited = format!("- {secret}\n");
    assert!(page_host.write(&mut host, &mut enc, "Sejf.mdenc", &edited));

    // On disk: v3 JSON with the same salt, readable with the password.
    let on_disk = String::from_utf8(read_raw(&format!("{root}/Sejf.mdenc"))).unwrap();
    let parsed = read_note_file(&on_disk).expect("valid v3 note");
    assert_eq!(parsed.version, "3.0");
    assert_eq!(parsed.hint, "Podpowiedź: zwierzę");
    assert!(on_disk.contains("\"salt\": \"40ShtIjS+ZA7VMyYOnQgdw==\""));
    let back = decrypt_note(&on_disk, &SecureBytes::from_utf8(PASSWORD)).expect("decrypt note");
    assert!(back.contains(secret));

    // Nowhere on disk (neither notebook nor device state) in UTF-8 or UTF-16.
    let found = nowhere(&root, &state, "7319 żółty");
    assert!(found.is_empty(), "plaintext leaked to: {found:?}");
    assert!(
        host.nb
            .index()
            .content("Sejf.mdenc")
            .is_none_or(|s| s.is_empty())
    );

    // Simulate editing before lock_all(): save then lock -> unreadable after lock.
    let later = "Dopisane przed blokadą";
    let later_doc = format!("- {later}\n");
    assert!(page_host.write(&mut host, &mut enc, "Sejf.mdenc", &later_doc));
    let _ = enc.take_events();
    enc.lock_all(&mut host);
    let events = enc.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EncryptionEvent::PageLocked { path, .. } if path == "Sejf.mdenc"))
    );
    assert!(!enc.is_page_unlocked("Sejf.mdenc"));
    let after_lock = decrypt_note(
        &String::from_utf8(read_raw(&format!("{root}/Sejf.mdenc"))).unwrap(),
        &SecureBytes::from_utf8(PASSWORD),
    )
    .expect("decrypt after lock");
    assert!(after_lock.contains(later));
    assert!(page_host.read(&mut host, &mut enc, "Sejf.mdenc").is_none());
    let found = nowhere(&root, &state, later);
    assert!(found.is_empty(), "plaintext leaked to: {found:?}");
}

#[test]
fn remembered_password_and_timeout() {
    let tmp = TempDir::new("timeout");
    let (mut host, _, _) = NotebookHost::open(
        &tmp,
        "notes",
        &[
            ("A.mdenc", FILE_V3.as_bytes()),
            ("B.mdenc", FILE_V2.as_bytes()),
        ],
    );
    let clock = Rc::new(Cell::new(1000_i64));
    let clock_ref = clock.clone();
    let mut enc = WorkspaceEncryption::new(Box::new(move || clock_ref.get()));

    let (ok, _) = unlock_sync(&mut enc, &mut host, "A.mdenc", PASSWORD);
    assert!(ok);
    // Next page uses remembered password without prompting.
    let (ok, _) = unlock_sync(&mut enc, &mut host, "B.mdenc", "");
    assert!(ok);
    assert!(enc.unlocked());

    // Advance clock past inactivity timeout.
    clock.set(clock.get() + i64::from(enc.lock_minutes()) * 60 * 1000 + 1);
    let _ = enc.take_events();
    enc.touch(&mut host);
    assert!(enc.take_events().contains(&EncryptionEvent::AllLocked));
    assert!(!enc.unlocked());
    assert!(!enc.is_page_unlocked("A.mdenc"));

    let (ok, err) = unlock_sync(&mut enc, &mut host, "B.mdenc", "");
    assert!(!ok);
    assert!(err.is_empty(), "expected prompt without error, got {err:?}");
}

#[test]
fn a_password_changed_elsewhere_locks_the_page() {
    let tmp = TempDir::new("elsewhere");
    let (mut host, root, _) = NotebookHost::open(&tmp, "notes", &[("S.mdenc", FILE_V3.as_bytes())]);
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));
    let mut page_host = EncryptedPageHost::new();

    let (ok, _) = unlock_sync(&mut enc, &mut host, "S.mdenc", PASSWORD);
    assert!(ok);
    assert_eq!(
        page_host.read(&mut host, &mut enc, "S.mdenc").as_deref(),
        Some(TEXT)
    );

    // Another device saved under another password and salt.
    let other = write_note_file(
        "Z innego urządzenia",
        &SecureBytes::from_utf8("inne"),
        "",
        None,
        DEFAULT_ITERATIONS,
    );
    write_raw(&format!("{root}/S.mdenc"), other.as_bytes());
    let _ = host.nb.vault().rescan();

    // What editor had stays on screen; write is refused; lockout queued and flushed.
    assert_eq!(
        page_host.read(&mut host, &mut enc, "S.mdenc").as_deref(),
        Some(TEXT)
    );
    assert!(!page_host.write(&mut host, &mut enc, "S.mdenc", "nadpisane"));
    assert!(page_host.has_pending_lockouts());
    let _ = enc.take_events();
    page_host.flush_lockouts(&mut enc);
    let locked_reason = enc
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            EncryptionEvent::PageLocked { path, reason } if path == "S.mdenc" => Some(reason),
            _ => None,
        })
        .unwrap_or_default();
    assert!(!locked_reason.is_empty());
    assert_eq!(
        String::from_utf8(read_raw(&format!("{root}/S.mdenc"))).unwrap(),
        other
    );

    // Re-saved elsewhere under the SAME password (new salt): reads transparently with the password.
    let (ok, _) = unlock_sync(&mut enc, &mut host, "S.mdenc", "inne");
    assert!(ok);
    let again = write_note_file(
        "Jeszcze raz",
        &SecureBytes::from_utf8("inne"),
        "",
        None,
        DEFAULT_ITERATIONS,
    );
    write_raw(&format!("{root}/S.mdenc"), again.as_bytes());
    let _ = host.nb.vault().rescan();
    assert_eq!(
        page_host.read(&mut host, &mut enc, "S.mdenc").as_deref(),
        Some("Jeszcze raz")
    );
}

#[test]
fn encrypt_and_decrypt_a_page() {
    let tmp = TempDir::new("convert");
    let secret = "Hasło do banku: kołowrotek-42";
    let (mut host, root, state) = NotebookHost::open(
        &tmp,
        "notes",
        &[
            ("Prywatne.md", format!("- {secret}\n").as_bytes()),
            ("Spis.md", b"- zobacz [[Prywatne]]\n"),
        ],
    );
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));

    // Write once more so History holds plaintext.
    assert!(host.nb.vault().write_text(
        "Prywatne.md",
        &format!("- {secret} (poprawione)\n"),
        ChangeSource::User,
    ));
    host.nb.sync();
    assert!(
        !host
            .nb
            .vault()
            .history()
            .unwrap()
            .list("Prywatne.md")
            .is_empty()
    );
    assert_eq!(
        enc.encrypted_path_for(&mut host, "Prywatne.md"),
        "Prywatne.mdenc"
    );

    let id = enc.encrypt_page(&mut host, "Prywatne.md", "tajne hasło", "bank", true);
    let (moved, err) = converted_sync(&mut enc, &mut host, id);
    assert_eq!(moved, "Prywatne.mdenc", "{err}");
    assert!(!Path::new(&format!("{root}/Prywatne.md")).exists());
    assert!(enc.is_page_unlocked(&moved));
    assert!(
        String::from_utf8(read_raw(&format!("{root}/Spis.md")))
            .unwrap()
            .contains("[[Prywatne.mdenc]]")
    );
    assert!(host.nb.vault().history().unwrap().list(&moved).is_empty());
    assert!(
        host.nb
            .vault()
            .history()
            .unwrap()
            .list("Prywatne.md")
            .is_empty()
    );
    let file = String::from_utf8(read_raw(&format!("{root}/Prywatne.mdenc"))).unwrap();
    assert_eq!(read_note_file(&file).unwrap().hint, "bank");
    assert!(
        decrypt_note(&file, &SecureBytes::from_utf8("tajne hasło"))
            .unwrap()
            .contains(secret)
    );
    let found = nowhere(&root, &state, "kołowrotek-42");
    assert!(found.is_empty(), "plaintext leaked to: {found:?}");

    // Change password: old password fails, history stays empty.
    let id2 = enc.change_page_password(&mut host, &moved, "nowe hasło", "nowa", true);
    let (moved2, err2) = converted_sync(&mut enc, &mut host, id2);
    assert_eq!(moved2, moved, "{err2}");
    let file2 = String::from_utf8(read_raw(&format!("{root}/Prywatne.mdenc"))).unwrap();
    assert!(decrypt_note(&file2, &SecureBytes::from_utf8("nowe hasło")).is_ok());
    assert_eq!(
        decrypt_note(&file2, &SecureBytes::from_utf8("tajne hasło")).unwrap_err(),
        Failure::WrongPassword
    );
    assert!(host.nb.vault().history().unwrap().list(&moved).is_empty());

    // Decrypt permanently: Markdown page again, link updated back.
    let id3 = enc.decrypt_page(&mut host, &moved);
    let (plain, err3) = converted_sync(&mut enc, &mut host, id3);
    assert_eq!(plain, "Prywatne.md", "{err3}");
    assert!(
        String::from_utf8(read_raw(&format!("{root}/Prywatne.md")))
            .unwrap()
            .contains(secret)
    );
    assert!(!Path::new(&format!("{root}/Prywatne.mdenc")).exists());
    assert!(!enc.is_page_unlocked(&moved));
    assert!(
        String::from_utf8(read_raw(&format!("{root}/Spis.md")))
            .unwrap()
            .contains("[[Prywatne]]")
    );
}

#[test]
fn create_a_new_encrypted_page() {
    let tmp = TempDir::new("create");
    let (mut host, root, state) = NotebookHost::open(&tmp, "notes", &[]);
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));
    let mut page_host = EncryptedPageHost::new();

    let id = enc.create_page(&host, "Dziennik prywatny", "", "hasło", "");
    let (path, err) = converted_sync(&mut enc, &mut host, id);
    assert!(path.ends_with("Dziennik prywatny.mdenc"), "{err} {path}");
    assert!(enc.is_page_unlocked(&path));

    assert_eq!(
        page_host.read(&mut host, &mut enc, &path).as_deref(),
        Some("")
    );
    assert!(page_host.write(&mut host, &mut enc, &path, "- Pierwszy wpis: źdźbło\n"));
    let file = String::from_utf8(read_raw(&format!("{root}/{path}"))).unwrap();
    assert!(
        decrypt_note(&file, &SecureBytes::from_utf8("hasło"))
            .unwrap()
            .contains("źdźbło")
    );
    let found = nowhere(&root, &state, "źdźbło");
    assert!(found.is_empty(), "plaintext leaked to: {found:?}");

    // Blank .mdenc file: first typed password sets its key.
    write_raw(&format!("{root}/Pusta.mdenc"), b"");
    let _ = host.nb.vault().rescan();
    assert!(enc.page_info(&mut host, "Pusta.mdenc").blank);
    let (ok, _) = unlock_sync(&mut enc, &mut host, "Pusta.mdenc", "pierwsze");
    assert!(ok);
}

#[test]
fn fragments_open_save_and_remember() {
    let tmp = TempDir::new("fragments");
    let frag = encrypt_fragment(
        "PIN 4711, żółw",
        &SecureBytes::from_utf8("p1"),
        "bank",
        true,
        None,
    )
    .unwrap();
    let note = format!("- Konto: {frag}\n");
    let (mut host, root, state) =
        NotebookHost::open(&tmp, "notes", &[("Konta.md", note.as_bytes())]);
    let mut settings = FakeSettings::default();
    let mut enc = WorkspaceEncryption::new(Box::new(|| 1000));

    let span = &find_encrypted_fragments(&note)[0];
    let fragment = &note[span.from..span.to];
    assert_eq!(enc.fragment_info(fragment).hint, "bank");

    let open_frag = |enc: &mut WorkspaceEncryption,
                     host: &mut NotebookHost,
                     path: &str,
                     frag_text: &str,
                     pass: &str|
     -> (i32, String, String) {
        let id = enc.open_fragment(host, path, frag_text, pass, true);
        enc.run_pending_sync(host);
        for ev in enc.take_events() {
            if let EncryptionEvent::FragmentOpened {
                id: eid,
                session,
                text,
                error,
            } = ev
                && eid == id
            {
                return (session, text, error);
            }
        }
        (0, String::new(), "missing event".to_owned())
    };

    // Nothing remembered yet: asks without error.
    let (sess, _, err) = open_frag(&mut enc, &mut host, "Konta.md", fragment, "");
    assert_eq!(sess, 0);
    assert!(err.is_empty());

    // Wrong password.
    let (sess, _, err) = open_frag(&mut enc, &mut host, "Konta.md", fragment, "złe");
    assert_eq!(sess, 0);
    assert_eq!(err, "Wrong password.");

    // Right password.
    let (session, text, err) = open_frag(&mut enc, &mut host, "Konta.md", fragment, "p1");
    assert!(session > 0, "{err}");
    assert_eq!(text, "PIN 4711, żółw");

    // Re-seal fragment: preserves password, hint, and hidden flag.
    let id = enc.seal_fragment(&mut host, session, "PIN 1234, żółw");
    enc.run_pending_sync(&mut host);
    let sealed = enc
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            EncryptionEvent::TextReady {
                id: eid,
                text,
                error,
            } if eid == id => {
                assert!(error.is_empty(), "{error}");
                Some(text)
            }
            _ => None,
        })
        .expect("TextReady");
    let again = encrypted_fragment_at(&sealed, 0, sealed.len()).expect("valid fragment");
    assert_eq!(again.hint, "bank");
    assert!(again.hidden);
    assert_eq!(
        decrypt_fragment(&sealed, &again, &SecureBytes::from_utf8("p1"))
            .unwrap()
            .as_str(),
        "PIN 1234, żółw"
    );
    enc.close_fragment(session);

    // Password remembered: another fragment opens without asking.
    let (sess2, _, _) = open_frag(&mut enc, &mut host, "Inne.md", &sealed, "");
    assert!(sess2 > 0);

    // Remembering turned off: forgotten immediately.
    enc.set_remember_passwords(Some(&mut settings), false);
    let (sess3, _, _) = open_frag(&mut enc, &mut host, "Konta.md", &sealed, "");
    assert_eq!(sess3, 0);
    enc.set_remember_passwords(Some(&mut settings), true);

    // New fragment: invalid hint rejected; valid visible fragment uses γ prefix.
    let id_bad = enc.encrypt_fragment("Konta.md", "nowy sekret", "p2", "zły 💡", true, false);
    enc.run_pending_sync(&mut host);
    let bad_err = enc
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            EncryptionEvent::TextReady { id: eid, error, .. } if eid == id_bad => Some(error),
            _ => None,
        })
        .unwrap_or_default();
    assert!(!bad_err.is_empty());

    let id_ok = enc.encrypt_fragment("Konta.md", "nowy sekret", "p2", "", false, false);
    enc.run_pending_sync(&mut host);
    let vis = enc
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            EncryptionEvent::TextReady { id: eid, text, .. } if eid == id_ok => Some(text),
            _ => None,
        })
        .unwrap_or_default();
    assert!(vis.starts_with("🔐γ "), "{vis}");

    let found = nowhere(&root, &state, "PIN 4711");
    assert!(found.is_empty(), "plaintext leaked to: {found:?}");
}
