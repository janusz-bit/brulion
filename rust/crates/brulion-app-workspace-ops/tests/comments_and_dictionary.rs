//! Port of `tests/app/shell/tst_workspace_comments.cpp` (3 tests) and
//! `tests/app/shell/tst_notebook_dictionary.cpp` (5 tests).

use std::sync::Arc;

use brulion_app_workspace_ops::notebookdictionary::{
    DictionaryEvent, DictionarySettings, NotebookDictionary,
};
use brulion_app_workspace_ops::workspacecomments::{
    CommentsEvent, CommentsSettings, WorkspaceComments,
};
use brulion_comments::{Comment, serialize_comment};
use brulion_dates::TimeZone;
use brulion_vault::config::VAULT_DICTIONARY_PATH;
use brulion_vault::{ChangeSource, MemFs, SystemClock, Vault, VaultChange, VaultEvent, VaultFs};
use jiff::civil::DateTime;

fn open_mem_vault(name: &str) -> (Arc<MemFs>, Vault) {
    let fs = Arc::new(MemFs::new());
    let root = format!("/{name}");
    let state = format!("/{name}-state");
    fs.mkdir_p(&root);
    let mut vault = Vault::new(&root, &state, fs.clone(), Arc::new(SystemClock));
    vault.open().expect("open vault");
    let _ = vault.take_events();
    (fs, vault)
}

fn drain_changes(vault: &mut Vault) -> Vec<VaultChange> {
    let mut out = Vec::new();
    for ev in vault.take_events() {
        if let VaultEvent::Changed { changes, .. } = ev {
            out.extend(changes);
        }
    }
    out
}

#[derive(Default)]
struct FakeCommentsSettings {
    author: Option<String>,
    user: Option<String>,
}

impl CommentsSettings for FakeCommentsSettings {
    fn get_author(&self) -> Option<String> {
        self.author.clone()
    }

    fn set_author(&mut self, author: &str) {
        self.author = Some(author.to_owned());
    }

    fn system_user(&self) -> Option<String> {
        self.user.clone()
    }
}

#[derive(Default)]
struct FakeDictionarySettings {
    words: Vec<String>,
}

impl DictionarySettings for FakeDictionarySettings {
    fn spelling_words(&self) -> Vec<String> {
        self.words.clone()
    }

    fn set_spelling_words(&mut self, words: &[String]) {
        self.words = words.to_vec();
    }
}

// ---- WorkspaceComments (tst_workspace_comments.cpp) -------------------------------------------

#[test]
fn comments_of_a_page() {
    let (fs, mut vault) = open_mem_vault("wspólny");
    let mut settings = FakeCommentsSettings::default();
    let now = DateTime::new(2026, 11, 29, 10, 12, 0, 0).unwrap();
    let mut c = WorkspaceComments::new(Box::new(move || now), TimeZone::UTC);
    c.set_language("en");

    assert!(vault.write_text("Projekty/Dom.md", "- parter ^k3f9ab\n", ChangeSource::User));
    let _ = vault.take_events();

    c.set_author(&mut settings, "Ania");
    assert_eq!(settings.author.as_deref(), Some("Ania"));
    let _ = c.take_events();

    assert!(c.add(
        Some(&mut vault),
        &settings,
        "Projekty/Dom.md",
        "Czy parter zostaje?",
        "k3f9ab",
        ""
    ));
    let changes = drain_changes(&mut vault);
    c.on_vault_changed(Some(&mut vault), &changes);
    assert!(c.take_events().contains(&CommentsEvent::Changed));
    assert_eq!(c.count(Some(&mut vault), "Projekty/Dom.md"), 1);

    let threads = c.threads(Some(&mut vault), &settings, "Projekty/Dom.md");
    assert_eq!(threads.len(), 1);
    let first = &threads[0];
    assert_eq!(first.author, "Ania");
    assert_eq!(first.text, "Czy parter zostaje?");
    assert_eq!(first.block, "k3f9ab");
    assert_eq!(first.when, "today 10:12");
    assert!(first.mine);
    let id = first.id.clone();

    // Another device's answer, come through sync: a file in .brulion/comments/.
    let theirs = Comment {
        id: "20261129-101500-jan-abcd".to_owned(),
        note: "Projekty/Dom.md".to_owned(),
        block: String::new(),
        author: "Jan".to_owned(),
        created: Some(DateTime::new(2026, 11, 29, 10, 15, 0, 0).unwrap()),
        created_offset: None,
        reply_to: id.clone(),
        resolved: false,
        text: "Tak, zostaje.\n".to_owned(),
    };
    let comment_abs = "/wspólny/.brulion/comments/20261129-101500-jan-abcd.md";
    fs.mkdir_p("/wspólny/.brulion/comments");
    fs.write_file(comment_abs, serialize_comment(&theirs, "").as_bytes(), None);
    vault.on_watcher_event("/wspólny/.brulion/comments", true);
    vault.process_pending_events();
    let rescan_changes = drain_changes(&mut vault);
    c.on_vault_changed(Some(&mut vault), &rescan_changes);
    assert!(c.take_events().contains(&CommentsEvent::Changed));

    let threads = c.threads(Some(&mut vault), &settings, "Projekty/Dom.md");
    assert_eq!(threads[0].replies.len(), 1);
    assert_eq!(threads[0].replies[0].author, "Jan");
    assert!(!threads[0].replies[0].mine);
    assert!(!c.remove(Some(&mut vault), &settings, "20261129-101500-jan-abcd")); // not one's own
    assert_eq!(c.count(Some(&mut vault), "Projekty/Dom.md"), 2);

    // Resolved by anyone; the page's open threads counted.
    assert_eq!(c.open_count(Some(&mut vault), "Projekty/Dom.md"), 1);
    assert!(c.set_resolved(Some(&mut vault), &id, true));
    assert_eq!(c.open_count(Some(&mut vault), "Projekty/Dom.md"), 0);
    assert!(c.threads(Some(&mut vault), &settings, "Projekty/Dom.md")[0].resolved);

    // The page renamed: its comments follow.
    assert!(vault.rename(
        "Projekty/Dom.md",
        "Projekty/Dom nad jeziorem.md",
        ChangeSource::User
    ));
    let rename_changes = drain_changes(&mut vault);
    c.on_vault_changed(Some(&mut vault), &rename_changes);
    assert_eq!(c.count(Some(&mut vault), "Projekty/Dom nad jeziorem.md"), 2);
    assert_eq!(c.count(Some(&mut vault), "Projekty/Dom.md"), 0);

    // One's own removed.
    assert!(c.remove(Some(&mut vault), &settings, &id));
    assert_eq!(c.count(Some(&mut vault), "Projekty/Dom nad jeziorem.md"), 1);
}

#[test]
fn comments_without_a_notebook() {
    let settings = FakeCommentsSettings::default();
    let now = DateTime::new(2026, 11, 29, 10, 12, 0, 0).unwrap();
    let c = WorkspaceComments::new(Box::new(move || now), TimeZone::UTC);
    assert_eq!(c.count(None, "A.md"), 0);
    assert_eq!(c.open_count(None, "A.md"), 0);
    assert!(c.threads(None, &settings, "A.md").is_empty());
    assert!(!c.add(None, &settings, "A.md", "x", "", ""));
    assert!(!c.set_resolved(None, "a", true));
    assert!(!c.remove(None, &settings, "a"));
}

#[test]
fn comments_an_author_by_default() {
    let (_, mut vault) = open_mem_vault("drugi");
    let settings = FakeCommentsSettings {
        author: None,
        user: None,
    };
    let now = DateTime::new(2026, 11, 29, 10, 12, 0, 0).unwrap();
    let c = WorkspaceComments::new(Box::new(move || now), TimeZone::UTC);
    assert!(!c.author(&settings).is_empty());
    assert_eq!(c.author(&settings), "Brulion");
    assert!(!c.add(Some(&mut vault), &settings, "A.md", "   ", "", ""));
}

// ---- NotebookDictionary (tst_notebook_dictionary.cpp) -----------------------------------------

fn write_dict_behind(fs: &MemFs, root: &str, bytes: &[u8]) {
    let dir = format!("{root}/.brulion");
    fs.mkdir_p(&dir);
    fs.write_file(&format!("{root}/{VAULT_DICTIONARY_PATH}"), bytes, None);
}

fn dict_on_disk(fs: &MemFs, root: &str) -> Vec<u8> {
    fs.file(&format!("{root}/{VAULT_DICTIONARY_PATH}"))
        .unwrap_or_default()
}

#[test]
fn dictionary_without_a_notebook_the_device_list_counts() {
    let mut s = FakeDictionarySettings {
        words: vec!["Brulion".to_owned()],
    };
    let mut dict = NotebookDictionary::new(None, &s);
    assert_eq!(dict.words(), &["Brulion"]);
    dict.set_words(None, &mut s, &["Brulion".to_owned(), "żółw".to_owned()]);
    assert_eq!(s.words, vec!["Brulion", "żółw"]);
    assert_eq!(dict.words(), &["Brulion", "żółw"]);
}

#[test]
fn dictionary_a_notebook_without_a_dictionary_starts_from_the_device_list() {
    let (fs, mut vault) = open_mem_vault("dict-1");
    let mut s = FakeDictionarySettings {
        words: vec!["żółw".to_owned(), "Brulion".to_owned()],
    };
    let mut dict = NotebookDictionary::new(None, &s);
    let _ = dict.take_events();

    dict.on_notebook_opened_or_closed(Some(&mut vault), &s);
    assert_eq!(dict.words(), &["Brulion", "żółw"]);
    assert_eq!(dict_on_disk(&fs, "/dict-1"), "Brulion\nżółw\n".as_bytes());

    // Words added now go to the notebook, not to the device.
    dict.set_words(
        Some(&mut vault),
        &mut s,
        &["Brulion".to_owned(), "Kraków".to_owned(), "żółw".to_owned()],
    );
    assert_eq!(dict.words(), &["Brulion", "Kraków", "żółw"]);
    assert_eq!(
        dict_on_disk(&fs, "/dict-1"),
        "Brulion\nKraków\nżółw\n".as_bytes()
    );
    assert_eq!(s.words, vec!["żółw", "Brulion"]);
    assert!(dict.take_events().contains(&DictionaryEvent::WordsChanged));

    // Close notebook: back to the device's list, sorted.
    dict.on_notebook_opened_or_closed(None, &s);
    assert_eq!(dict.words(), &["Brulion", "żółw"]);
}

#[test]
fn dictionary_a_notebooks_own_dictionary_is_not_mixed_with_the_devices() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/dict-2/.brulion");
    write_dict_behind(&fs, "/dict-2", "Łódź\nkot\n  kot \n\n".as_bytes());
    let mut vault = Vault::new(
        "/dict-2",
        "/dict-2-state",
        fs.clone(),
        Arc::new(SystemClock),
    );
    vault.open().unwrap();
    let s = FakeDictionarySettings {
        words: vec!["Brulion".to_owned()],
    };
    let mut dict = NotebookDictionary::new(None, &s);
    dict.on_notebook_opened_or_closed(Some(&mut vault), &s);
    assert_eq!(dict.words(), &["kot", "Łódź"]);
    assert_eq!(
        dict_on_disk(&fs, "/dict-2"),
        "Łódź\nkot\n  kot \n\n".as_bytes()
    );
}

#[test]
fn dictionary_an_empty_dictionary_stays_empty() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/dict-3/.brulion");
    write_dict_behind(&fs, "/dict-3", b"");
    let mut vault = Vault::new(
        "/dict-3",
        "/dict-3-state",
        fs.clone(),
        Arc::new(SystemClock),
    );
    vault.open().unwrap();
    let s = FakeDictionarySettings {
        words: vec!["Brulion".to_owned()],
    };
    let mut dict = NotebookDictionary::new(None, &s);
    dict.on_notebook_opened_or_closed(Some(&mut vault), &s);
    assert!(dict.words().is_empty());
    assert_eq!(dict_on_disk(&fs, "/dict-3"), b"");
}

#[test]
fn dictionary_a_change_behind_the_apps_back_is_taken_in() {
    let fs = Arc::new(MemFs::new());
    fs.mkdir_p("/dict-4/.brulion");
    write_dict_behind(&fs, "/dict-4", b"kot\n");
    let mut vault = Vault::new(
        "/dict-4",
        "/dict-4-state",
        fs.clone(),
        Arc::new(SystemClock),
    );
    vault.open().unwrap();
    let _ = vault.take_events();
    let mut s = FakeDictionarySettings::default();
    let mut dict = NotebookDictionary::new(Some(&mut vault), &s);
    let _ = dict.take_events();

    write_dict_behind(&fs, "/dict-4", "kot\nźdźbło\n".as_bytes());
    let changes = vault.rescan();
    dict.on_vault_changed(Some(&mut vault), &changes);
    assert_eq!(dict.words(), &["kot", "źdźbło"]);
    assert_eq!(dict.take_events().len(), 1);

    // The same words again: nothing to tell.
    dict.set_words(
        Some(&mut vault),
        &mut s,
        &["źdźbło".to_owned(), "kot".to_owned()],
    );
    assert!(dict.take_events().is_empty());
    assert_eq!(dict_on_disk(&fs, "/dict-4"), "kot\nźdźbło\n".as_bytes());

    // Deleted behind the app's back: no words.
    assert!(fs.remove_file(&format!("/dict-4/{VAULT_DICTIONARY_PATH}")));
    let changes = vault.rescan();
    dict.on_vault_changed(Some(&mut vault), &changes);
    assert!(dict.words().is_empty());
}
