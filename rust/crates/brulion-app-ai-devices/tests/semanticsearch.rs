use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_ai::local::{LocalFile, LocalModel};
use brulion_ai::localfiles::FileTransport;
use brulion_app_ai_devices::semanticsearch::{
    KEPT_QUERIES, SemanticEvent, SemanticOptions, SemanticSearch,
};
use brulion_app_ai_devices::testing::{FakeFileTransport, FakeSemanticRunner, temp_test_dir};
use brulion_host::testing::FixedClock;
use brulion_index::VaultIndex;
use brulion_markdown::VaultConfig;
use jiff::civil::DateTime;
use sha2::{Digest, Sha256};

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let mut out = String::with_capacity(64);
    for b in h.finalize() {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn tiny_embed_model(bytes: &[u8]) -> LocalModel {
    LocalModel {
        id: "e5-tiny".to_owned(),
        name: "E5 Tiny".to_owned(),
        maker: "Test".to_owned(),
        file: LocalFile {
            name: "e5-tiny.gguf".to_owned(),
            url: "https://example.test/e5-tiny.gguf".to_owned(),
            bytes: bytes.len() as i64,
            sha256: sha256_hex(bytes),
            path: String::new(),
        },
        ..LocalModel::default()
    }
}

#[test]
fn semantic_state_machine_indexing_incremental_updates_lru_and_persistence() {
    let dir = temp_test_dir("semantic");
    let model_bytes = b"fake-e5-weights";
    let model = tiny_embed_model(model_bytes);
    let passage_calls = Arc::new(AtomicUsize::new(0));
    let query_calls = Arc::new(AtomicUsize::new(0));
    let p_cb = Arc::clone(&passage_calls);
    let q_cb = Arc::clone(&query_calls);

    let transport = Rc::new(FakeFileTransport::new());
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 12, 0, 0, 0),
        1_795_435_200_000,
    ));
    let setting_on = Rc::new(RefCell::new(false));
    let s_read = Rc::clone(&setting_on);
    let s_write = Rc::clone(&setting_on);

    let mut sem = SemanticSearch::new(
        Rc::clone(&transport) as Rc<dyn FileTransport>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock + Send + Sync>,
    );
    assert_eq!(sem.state(), "unavailable");

    sem.configure(SemanticOptions {
        folder: dir.join("models").to_string_lossy().into_owned(),
        cache_dir: dir.join("cache").to_string_lossy().into_owned(),
        models: vec![model],
        open: Some(Arc::new(move |_| {
            let mut r = FakeSemanticRunner::new(8);
            r.passage_calls = Arc::clone(&p_cb);
            r.query_calls = Arc::clone(&q_cb);
            Ok(Box::new(r))
        })),
        idle_ms: 2_000,
        start_delay_ms: 100,
        change_delay_ms: 50,
        setting: Some(Rc::new(move |_, _| *s_read.borrow())),
        set_setting: Some(Rc::new(move |_, v| *s_write.borrow_mut() = v)),
        ..SemanticOptions::default()
    });
    assert!(sem.available());
    assert_eq!(sem.state(), "off");

    // Enabling without model present starts download -> state "noModel".
    sem.set_enabled(true);
    assert_eq!(sem.state(), "noModel");
    assert!(sem.downloading());
    let tid = transport.last_id().expect("model download");
    sem.on_download_data(tid, 200, model_bytes);
    sem.on_download_finished(tid, 200, None);
    while sem.check_pending() {
        sem.step_download_check();
    }
    assert!(sem.model_here());
    assert_eq!(sem.state(), "idle");

    // Attach a VaultIndex with Polish notes and start indexing.
    let mut vault = VaultIndex::new(VaultConfig::default());
    vault.update("Dom.md", "- Lista zakupów: jabłka, żółty ser i mąka");
    vault.update("Praca.md", "- Raport kwartalny ze sprzedaży");
    sem.attach("nb-1");
    assert_eq!(sem.state(), "loading");
    sem.start();
    clock.advance(150);
    sem.run_timers(Some(&vault));
    sem.drain_jobs(Some(&vault));

    assert_eq!(sem.state(), "ready");
    assert!(sem.active());
    assert_eq!(sem.index().len(), 2);
    assert_eq!(sem.embedded_notes(), 2);
    assert!(sem.idle());

    // Query vector caches up to KEPT_QUERIES (32) entries.
    assert!(sem.query_vector("  zakupy   żółty ").is_none());
    sem.drain_jobs(Some(&vault));
    assert!(
        sem.take_events()
            .contains(&SemanticEvent::QueryReady("zakupy żółty".to_owned()))
    );
    assert!(sem.query_vector("zakupy żółty").is_some());
    assert_eq!(query_calls.load(Ordering::SeqCst), 1);

    // Fill cache past KEPT_QUERIES -> evicts oldest entry.
    for i in 0..=KEPT_QUERIES {
        let q = format!("zapytanie {i}");
        assert!(sem.query_vector(&q).is_none());
        sem.drain_jobs(Some(&vault));
        assert!(sem.query_vector(&q).is_some());
    }
    // Original "zakupy żółty" was evicted, so asking again schedules a new query job.
    assert!(sem.query_vector("zakupy żółty").is_none());
    sem.drain_jobs(Some(&vault));

    // Incremental update: edit one note and remove another.
    vault.update("Dom.md", "- Nowa lista zakupów: chleb żytni");
    vault.remove("Praca.md");
    sem.on_vault_changed();
    clock.advance(60);
    sem.run_timers(Some(&vault));
    sem.drain_jobs(Some(&vault));
    assert_eq!(sem.index().len(), 1);
    assert!(sem.index().contains("Dom.md"));
    assert!(!sem.index().contains("Praca.md"));

    // Idle timer releases runner from memory.
    assert!(sem.runner_open());
    clock.advance(2_500);
    sem.run_timers(Some(&vault));
    assert!(!sem.runner_open());

    // Detaching saves index to cache file; re-attaching reloads without re-embedding unchanged note.
    let index_file = sem.index_file();
    sem.detach();
    assert!(std::path::Path::new(&index_file).is_file());
    let before_reattach = sem.embedded_notes();
    sem.attach("nb-1");
    sem.start();
    clock.advance(150);
    sem.run_timers(Some(&vault));
    sem.drain_jobs(Some(&vault));
    assert_eq!(sem.state(), "ready");
    assert_eq!(sem.index().len(), 1);
    assert_eq!(sem.embedded_notes(), before_reattach);

    // Removing model disables semantic search and deletes cached index files.
    sem.remove();
    assert!(!sem.enabled());
    assert!(!sem.model_here());
    assert!(!std::path::Path::new(&index_file).exists());

    let _ = std::fs::remove_dir_all(&dir);
}
