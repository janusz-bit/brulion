//! `tst_comments.cpp`'s `storeOverAVault` over the real notebook: the Rust `Vault` (over a file
//! system in memory) as the store's `CommentFiles` — its writes, trash and listing, as the C++
//! store has them through its `Vault *`.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_comments::*;
use brulion_vault::{ChangeSource, MemFs, Vault, VaultClock, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;

#[derive(Debug)]
struct Clock(AtomicI64);

impl VaultClock for Clock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

#[test]
fn store_over_the_vault() {
    let fs = MemFs::new();
    let root = "/tmp/k/Notatki";
    let clock = Arc::new(Clock(AtomicI64::new(1_795_000_000_000)));
    let mut vault = Vault::new(root, "/tmp/k/state", Arc::new(fs.clone()), clock);
    assert!(vault.open().is_ok());
    assert!(vault.write_text("Projekty/Dom.md", "- parter ^k3f9ab\n", ChangeSource::User));
    let mut store = CommentStore::new(&mut vault, TimeZone::UTC);
    let mut n = 0u32;
    store.set_random(move || {
        n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        n
    });
    let now = date(2026, 11, 29).at(10, 12, 0, 0);
    let first = store
        .add(
            "Projekty/Dom.md",
            "k3f9ab",
            "Ania",
            "Czy parter zostaje?",
            "",
            now,
        )
        .expect("first");
    assert!(store.files_mut().exists(&comment_file(&first.id)));
    let answer = store
        .add(
            "Projekty/Dom.md",
            "",
            "Jan",
            "Tak, zostaje — ż.",
            &first.id,
            now + jiff::Span::new().seconds(60),
        )
        .expect("answer");
    assert!(store.add("Inna.md", "", "Jan", "Obok.", "", now).is_some());
    assert!(
        store
            .add("Projekty/Dom.md", "", "Jan", "  ", "", now)
            .is_none()
    );

    let threads = store.threads("Projekty/Dom.md");
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].first.text, "Czy parter zostaje?\n");
    assert_eq!(threads[0].replies[0].author, "Jan");
    assert_eq!(store.count("Projekty/Dom.md"), 2);
    assert_eq!(store.open_threads("Projekty/Dom.md"), 1);
    assert!(store.set_resolved(&first.id, true));
    assert_eq!(store.open_threads("Projekty/Dom.md"), 0);
    assert_eq!(
        store.follow_rename("Projekty/Dom.md", "Projekty/Dom nad jeziorem.md"),
        2
    );
    assert_eq!(store.count("Projekty/Dom nad jeziorem.md"), 2);
    assert_eq!(store.count("Inna.md"), 1);
    assert!(store.remove(&answer.id));
    assert_eq!(store.count("Projekty/Dom nad jeziorem.md"), 1);
    assert!(!store.remove("nie-ma"));
    store
        .files_mut()
        .write_text(".brulion/comments/zepsuty.md", "bez frontmatteru\n");
    assert_eq!(store.all().len(), 2);
    drop(store);

    // The vault tracks the comments as the notebook's (hidden: never a page), the removed one is
    // in the trash, and every file is on disk as the store wrote it.
    let answer_file = comment_file(&answer.id);
    assert!(!vault.exists(&answer_file));
    assert!(vault.exists(&comment_file(&first.id)));
    assert!(
        vault
            .files()
            .iter()
            .all(|f| !f.path.starts_with(".brulion/"))
    );
    assert!(
        fs.metadata(&format!("{root}/.trash/{answer_file}"))
            .is_some()
    );
    let text = vault.read_text(&comment_file(&first.id)).unwrap();
    assert!(
        text.contains("note: Projekty/Dom nad jeziorem.md"),
        "{text}"
    );
    assert!(text.contains("resolved: true"), "{text}");
}

/// Conflict copies as the syncs leave them in the real notebook's comments folder: the vault
/// holds them (they wait for their merge), the store lists the one comment.
#[test]
fn conflict_copies_in_the_vault_are_no_comments() {
    let fs = MemFs::new();
    let root = "/tmp/k/Notatki";
    let clock = Arc::new(Clock(AtomicI64::new(1_795_000_000_000)));
    let mut vault = Vault::new(root, "/tmp/k/state", Arc::new(fs.clone()), clock);
    assert!(vault.open().is_ok());
    assert!(vault.write_text("Projekty/Dom.md", "- parter ^k3f9ab\n", ChangeSource::User));
    let copies = [
        ".conflict-GitHub-20261214-101500",
        ".sync-conflict-20261214-093000-ABCDEFG",
        ".conflict-Telefon-Łucji-20261214-091500",
    ];
    let mut store = CommentStore::new(&mut vault, TimeZone::UTC);
    store.set_random(|| 7);
    let comment = store
        .add(
            "Projekty/Dom.md",
            "k3f9ab",
            "Łucja Żółć-Kowalska",
            "Czy parter zostaje? — ąćęłńóśźż",
            "",
            date(2026, 11, 29).at(10, 12, 0, 0),
        )
        .expect("a comment");
    let written = store
        .files_mut()
        .read_text(&comment_file(&comment.id))
        .expect("its file");
    for copy in copies {
        let file = comment_file(&format!("{}{copy}", comment.id));
        assert!(
            store
                .files_mut()
                .write_text(&file, &written.replace("zostaje", "znika")),
            "{file}"
        );
    }
    // (The folder holds all four files; the store picks the comment.)
    assert_eq!(store.files().comment_folder_files().len(), 4);

    assert_eq!(store.all(), std::slice::from_ref(&comment));
    assert_eq!(store.count("Projekty/Dom.md"), 1);
    assert_eq!(store.threads("Projekty/Dom.md").len(), 1);
    assert_eq!(
        store.follow_rename("Projekty/Dom.md", "Projekty/Dom nad jeziorem.md"),
        1
    );
    for copy in copies {
        let id = format!("{}{copy}", comment.id);
        assert!(!store.set_resolved(&id, true), "{id}");
    }
    // One copy discarded by its id: into the vault's trash, as any file of the folder.
    let discarded = comment_file(&format!("{}{}", comment.id, copies[0]));
    assert!(store.remove(&format!("{}{}", comment.id, copies[0])));
    assert_eq!(store.all().len(), 1);
    drop(store);

    assert!(!vault.exists(&discarded));
    assert!(fs.metadata(&format!("{root}/.trash/{discarded}")).is_some());
    // The others are in the notebook byte for byte as the sync wrote them.
    for copy in &copies[1..] {
        let file = comment_file(&format!("{}{copy}", comment.id));
        assert_eq!(
            vault.read_text(&file).as_deref(),
            Some(written.replace("zostaje", "znika").as_str()),
            "{file}"
        );
        assert!(fs.metadata(&format!("{root}/.trash/{file}")).is_none());
    }
    let text = vault.read_text(&comment_file(&comment.id)).unwrap();
    assert!(
        text.contains("note: Projekty/Dom nad jeziorem.md"),
        "{text}"
    );
}
