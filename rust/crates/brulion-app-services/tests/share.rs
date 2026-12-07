//! Port of `tests/app/shell/tst_share.cpp` + property tests.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use brulion_app_services::appshare::{
    SaveShareChoice, ShareAction, ShareFs, ShareManager, ShareWorkspace, notebook_page_of,
    preview_of, remove_share_copies,
};
use brulion_notebook::share::{SHARED_FILE_MAX_BYTES, SHARED_FILES_MAX};
use brulion_qt::clean_path;
use brulion_qtjson::{Object, Value};
use brulion_util::strings::utf16_len;
use brulion_vault::{ChangeSource, MemFs, SystemClock, Vault, VaultClock, VaultFs};
use proptest::prelude::*;

#[derive(Debug, Default)]
struct FakeShareFs {
    files: HashMap<String, Vec<u8>>,
    symlinks: HashMap<String, String>,
    mimes: HashMap<String, String>,
}

impl FakeShareFs {
    fn add_file(&mut self, path: &str, bytes: impl Into<Vec<u8>>) {
        self.files
            .insert(clean_path(&path.replace('\\', "/")), bytes.into());
    }

    fn add_symlink(&mut self, path: &str, target: &str) {
        self.symlinks.insert(
            clean_path(&path.replace('\\', "/")),
            clean_path(&target.replace('\\', "/")),
        );
    }
}

impl ShareFs for FakeShareFs {
    fn is_file(&self, path: &str) -> bool {
        let p = clean_path(&path.replace('\\', "/"));
        self.files.contains_key(&p)
    }

    fn is_symlink(&self, path: &str) -> bool {
        let p = clean_path(&path.replace('\\', "/"));
        self.symlinks.contains_key(&p)
    }

    fn file_size(&self, path: &str) -> Option<i64> {
        let p = clean_path(&path.replace('\\', "/"));
        self.files.get(&p).map(|b| b.len() as i64)
    }

    fn canonical_path(&self, path: &str) -> String {
        let p = clean_path(&path.replace('\\', "/"));
        self.symlinks.get(&p).cloned().unwrap_or(p)
    }

    fn read_bounded(&self, path: &str, max_bytes: usize) -> io::Result<Vec<u8>> {
        let p = clean_path(&path.replace('\\', "/"));
        let bytes = self
            .files
            .get(&p)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing"))?;
        let end = bytes.len().min(max_bytes);
        Ok(bytes[..end].to_vec())
    }

    fn remove_dir_all(&self, _path: &str) -> io::Result<()> {
        Ok(())
    }

    fn guess_mime(&self, path: &str) -> String {
        let p = clean_path(&path.replace('\\', "/"));
        if let Some(m) = self.mimes.get(&p) {
            return m.clone();
        }
        if p.ends_with(".png") {
            return "image/png".to_owned();
        }
        if let Some(bytes) = self.files.get(&p) {
            if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
                "image/png".to_owned()
            } else if bytes.contains(&0) {
                "application/octet-stream".to_owned()
            } else {
                "text/plain".to_owned()
            }
        } else {
            String::new()
        }
    }
}

#[derive(Debug)]
struct RecordingRemoveFs {
    inner: FakeShareFs,
    removed: std::cell::RefCell<Vec<String>>,
}

impl ShareFs for RecordingRemoveFs {
    fn is_file(&self, path: &str) -> bool {
        self.inner.is_file(path)
    }
    fn is_symlink(&self, path: &str) -> bool {
        self.inner.is_symlink(path)
    }
    fn file_size(&self, path: &str) -> Option<i64> {
        self.inner.file_size(path)
    }
    fn canonical_path(&self, path: &str) -> String {
        self.inner.canonical_path(path)
    }
    fn read_bounded(&self, path: &str, max_bytes: usize) -> io::Result<Vec<u8>> {
        self.inner.read_bounded(path, max_bytes)
    }
    fn remove_dir_all(&self, path: &str) -> io::Result<()> {
        self.removed.borrow_mut().push(path.to_owned());
        Ok(())
    }
    fn guess_mime(&self, path: &str) -> String {
        self.inner.guess_mime(path)
    }
}

struct FakeWorkspace {
    status: String,
    in_docs: bool,
    last_user: String,
    opened_recent: Option<String>,
    journal_blocks: Vec<String>,
    captures: Vec<String>,
    vault: Option<Vault>,
}

impl FakeWorkspace {
    fn ready_with_vault(root: &str) -> Self {
        let fs = Arc::new(MemFs::new());
        let mut vault = Vault::new(
            root,
            "",
            Arc::clone(&fs) as Arc<dyn VaultFs>,
            Arc::new(SystemClock) as Arc<dyn VaultClock>,
        );
        vault.open().expect("open mem vault");
        Self {
            status: "ready".to_owned(),
            in_docs: false,
            last_user: String::new(),
            opened_recent: None,
            journal_blocks: Vec::new(),
            captures: Vec::new(),
            vault: Some(vault),
        }
    }
}

impl ShareWorkspace for FakeWorkspace {
    fn status(&self) -> &str {
        &self.status
    }
    fn is_open(&self) -> bool {
        self.vault.is_some()
    }
    fn in_docs_vault(&self) -> bool {
        self.in_docs
    }
    fn last_user_vault(&self) -> String {
        self.last_user.clone()
    }
    fn open_recent_vault(&mut self, path: &str) -> bool {
        self.opened_recent = Some(path.to_owned());
        true
    }
    fn append_journal_blocks(&mut self, markdown: &str) -> String {
        self.journal_blocks.push(markdown.to_owned());
        "Dziennik/2026-11-10.md".to_owned()
    }
    fn capture_to_journal(&mut self, text: &str) -> String {
        self.captures.push(text.to_owned());
        "Dziennik/2026-11-10.md".to_owned()
    }
    fn vault_mut(&mut self) -> Option<&mut Vault> {
        self.vault.as_mut()
    }
}

#[test]
fn preview_truncates_by_lines_and_utf16_chars_preserving_surrogates() {
    let many_lines = (1..=20)
        .map(|i| format!("Linia {i}"))
        .collect::<Vec<_>>()
        .join("\r\n");
    let p = preview_of(&many_lines);
    assert!(p.ends_with("\n…"));
    assert!(p.contains("Linia 12"));
    assert!(!p.contains("Linia 13"));
    assert!(!p.contains('\r'));

    let emojis = "ą".repeat(599) + "😀😀";
    let p2 = preview_of(&emojis);
    assert!(p2.ends_with('…'));
    assert!(utf16_len(&p2) <= 601);
}

#[test]
fn remove_share_copies_only_deletes_inside_inbox() {
    let fs = RecordingRemoveFs {
        inner: FakeShareFs::default(),
        removed: std::cell::RefCell::new(Vec::new()),
    };
    let inbox = "/app/data/share-in";

    // Rejects empty, relative, traversal, inbox itself, and outside dirs.
    assert!(!remove_share_copies(&fs, "", inbox));
    assert!(!remove_share_copies(&fs, "share-in/123", inbox));
    assert!(!remove_share_copies(&fs, "/app/data/share-in", inbox));
    assert!(!remove_share_copies(
        &fs,
        "/app/data/share-in/../notes",
        inbox
    ));
    assert!(!remove_share_copies(&fs, "/etc", inbox));
    assert!(fs.removed.borrow().is_empty());

    // Accepts a subfolder strictly inside inbox.
    assert!(remove_share_copies(
        &fs,
        "/app/data/share-in/stamp-1",
        inbox
    ));
    assert_eq!(
        fs.removed.borrow().as_slice(),
        &["/app/data/share-in/stamp-1"]
    );
}

#[test]
fn share_text_saves_to_journal_and_page() {
    let fs = FakeShareFs::default();
    let mut ws = FakeWorkspace::ready_with_vault("/vault");
    let mut mgr = ShareManager::new("/app/data");

    // Empty share shows "Nothing to save." toast and stays empty.
    mgr.receive_share_json(&fs, &mut ws, b"{}");
    assert!(!mgr.has_pending_share());
    assert!(mgr.take_actions().iter().any(|a| matches!(
        a,
        ShareAction::Toast { message, .. } if message == "Nothing to save."
    )));

    // Query share (web share target) with Polish title and URL.
    mgr.receive_share_query(
        &fs,
        &mut ws,
        "share-title=Artyku%C5%82%20o%20%C5%BC%C3%B3%C5%82wiach&share-url=https://example.org/zolw",
    );
    let view = mgr.pending_share().expect("pending share");
    assert_eq!(view.kind, "text");
    assert_eq!(view.target, "journal");
    assert_eq!(view.text, "[Artykuł o żółwiach](https://example.org/zolw)");

    // Save to journal.
    let res = mgr.save_share(
        &fs,
        &mut ws,
        &SaveShareChoice {
            target: "journal".to_owned(),
            title: String::new(),
            text: view.text.clone(),
        },
    );
    assert!(res.ok);
    assert_eq!(res.count, 1);
    assert_eq!(ws.captures.len(), 1);
    assert!(ws.journal_blocks.is_empty());
    assert!(!mgr.has_pending_share());
}

#[test]
fn share_files_validation_errors_and_saving_multiple_pages() {
    let mut fs = FakeShareFs::default();
    fs.add_file(
        "/tmp/Lista zakupów.md",
        "# Zakupy\n- Mleko\n- Chleb".as_bytes(),
    );
    fs.add_file(
        "/tmp/notatka",
        "Bez rozszerzenia, ale tekst z ąćęłńóśźż".as_bytes(),
    );
    fs.add_file("/tmp/binarny.txt", b"abc\0def".to_vec());
    fs.add_file("/tmp/zdjecie.png", b"\x89PNG\r\n\x1a\n".to_vec());
    fs.add_file(
        "/tmp/wielki.md",
        vec![b'a'; (SHARED_FILE_MAX_BYTES + 5) as usize],
    );

    let mut ws = FakeWorkspace::ready_with_vault("/vault");
    // Pre-create a letter-case twin to test duplicate skipping (same case auto-numbers).
    ws.vault
        .as_mut()
        .expect("vault")
        .create("Notatka.md", "Stara treść\n", ChangeSource::User);

    let mut mgr = ShareManager::new("/app/data");

    let make_entry = |path: &str, name: &str| {
        let mut o = Object::new();
        o.insert("path", path);
        o.insert("name", name);
        Value::Object(o)
    };
    let mut payload = Object::new();
    payload.insert(
        "files",
        Value::Array(vec![
            make_entry("/tmp/Lista zakupów.md", "Lista zakupów.md"),
            make_entry("/tmp/notatka", "notatka"),
            make_entry("/tmp/binarny.txt", "binarny.txt"),
            make_entry("/tmp/zdjecie.png", "zdjecie.png"),
            make_entry("/tmp/wielki.md", "wielki.md"),
            make_entry("/tmp/brak.md", "brak.md"),
            make_entry("/tmp/folder_bez_rozszerzenia", "folder_bez_rozszerzenia"),
        ]),
    );
    mgr.receive_share(&fs, &mut ws, &payload);
    let view = mgr.pending_share().expect("pending");
    assert_eq!(view.kind, "files");
    assert_eq!(view.readable, 2);
    assert_eq!(view.files[2].error, "Not a text file");
    assert_eq!(view.files[3].error, "Not a text file");
    assert!(view.files[4].error.contains("Too large"));
    // Missing .md file -> "Could not be read"; missing non-text path -> "Not a text file".
    assert_eq!(view.files[5].error, "Could not be read");
    assert_eq!(view.files[6].error, "Not a text file");

    // Extensions view exposes only readable files.
    let ext = mgr.shared_for_extensions("");
    assert_eq!(ext.value("files").as_array().expect("files").len(), 2);

    // Save as pages: "Lista zakupów" created, "notatka" skipped (already exists).
    let res = mgr.save_share(
        &fs,
        &mut ws,
        &SaveShareChoice {
            target: "page".to_owned(),
            title: String::new(),
            text: String::new(),
        },
    );
    assert!(res.ok);
    assert_eq!(res.count, 1);
    assert_eq!(res.path, "Lista zakupów.md");
    assert_eq!(res.skipped, vec!["notatka"]);
}

#[test]
fn open_share_merges_and_opens_existing_notebook_page_directly() {
    let mut fs = FakeShareFs::default();
    fs.add_file("/vault/Projekty/Plan.md", "# Plan\n".as_bytes());
    fs.add_file("/outside/Obcy.md", "# Obcy\n".as_bytes());
    fs.add_symlink("/vault/Link.md", "/vault/Projekty/Plan.md");

    let mut ws = FakeWorkspace::ready_with_vault("/vault");
    ws.vault
        .as_mut()
        .expect("vault")
        .create("Projekty/Plan.md", "# Plan\n", ChangeSource::User);

    // Symlink to a file is never treated as a vault page.
    assert_eq!(
        notebook_page_of(&fs, "/vault/Link.md", ws.vault.as_mut().expect("v")),
        ""
    );
    assert_eq!(
        notebook_page_of(
            &fs,
            "/vault/Projekty/Plan.md",
            ws.vault.as_mut().expect("v")
        ),
        "Projekty/Plan.md"
    );

    let mut mgr = ShareManager::new("/app/data");
    let mut f1 = Object::new();
    f1.insert("path", "/vault/Projekty/Plan.md");
    f1.insert("name", "Plan.md");
    let mut f2 = Object::new();
    f2.insert("path", "/outside/Obcy.md");
    f2.insert("name", "Obcy.md");
    let mut payload = Object::new();
    payload.insert("source", "open");
    payload.insert(
        "files",
        Value::Array(vec![Value::Object(f1), Value::Object(f2)]),
    );

    mgr.receive_share(&fs, &mut ws, &payload);
    let actions = mgr.take_actions();
    // Vault page opened directly; outside file remains pending for the share dialog.
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, ShareAction::OpenPage(p) if p == "Projekty/Plan.md"))
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, ShareAction::RequestUiAction(u) if u == "share"))
    );
    let pending = mgr.pending_share().expect("outside file still pending");
    assert_eq!(pending.files.len(), 1);
    assert_eq!(pending.files[0].name, "Obcy.md");
}

#[test]
fn docs_vault_redirects_share_to_last_user_vault() {
    let fs = FakeShareFs::default();
    let mut ws = FakeWorkspace::ready_with_vault("/docs");
    ws.in_docs = true;
    ws.last_user = "/user/notes".to_owned();
    let mut mgr = ShareManager::new("/app/data");

    let mut payload = Object::new();
    payload.insert("text", "Notatka udostępniona");
    mgr.receive_share(&fs, &mut ws, &payload);
    assert_eq!(ws.opened_recent.as_deref(), Some("/user/notes"));
    // Saving directly while still in docs vault is refused.
    let res = mgr.save_share(
        &fs,
        &mut ws,
        &SaveShareChoice {
            target: "journal".to_owned(),
            title: String::new(),
            text: "Notatka udostępniona".to_owned(),
        },
    );
    assert!(!res.ok);
    assert_eq!(SHARED_FILES_MAX, 20);
}

proptest! {
    #[test]
    fn prop_preview_never_exceeds_char_or_line_bounds(s in "\\PC{0,1500}") {
        let p = preview_of(&s);
        prop_assert!(!p.contains('\r'));
        prop_assert!(utf16_len(&p) <= 602);
        prop_assert!(p.lines().count() <= 13);
    }

    #[test]
    fn prop_remove_share_copies_never_deletes_outside_inbox(
        sub in "[a-zA-Z0-9._/-]{0,60}",
    ) {
        let fs = RecordingRemoveFs {
            inner: FakeShareFs::default(),
            removed: std::cell::RefCell::new(Vec::new()),
        };
        let inbox = "/app/data/share-in";
        let _ = remove_share_copies(&fs, &sub, inbox);
        for deleted in fs.removed.borrow().iter() {
            prop_assert!(deleted.starts_with("/app/data/share-in/"));
        }
    }
}
