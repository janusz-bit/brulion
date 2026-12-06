//! `tst_notebook_indexloader`: the index loaded on worker threads — inline (no threads,
//! WebAssembly), on 1 and 4 threads, on plain `std::thread`s — equals an index built file by file
//! on one thread, for a vault of tricky files (case variants, NFD names, `.markdown`,
//! attachments, conflict copies, ignored folders, empty files, BOM, CRLF, invalid UTF-8, a big
//! note, Polish names); files changed while loading (before the first step, mid-load, after a
//! worker read them but before the merge) end up as on disk; `finish` in every state,
//! destruction mid-load, a config change mid-load, back-pressure, the vault's bookkeeping of the
//! workers' reads, journals merged first, search during and after loading.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use brulion_index::{DEFAULT_SEARCH_LIMIT, VaultIndex};
use brulion_notebook::pool::WorkerPool;
use brulion_notebook::{IndexLoader, LoaderEvent, LoaderOptions, LoaderStep, dialect_config};
use brulion_vault::{ChangeType, VaultChange, VaultEvent, VaultFs};
use common::compare::{compare_indexes, describe_recency, describe_search};
use common::{Fixture, ManualPool, Threads, note_count, serial_index};

fn pool_rows() -> Vec<(&'static str, usize)> {
    vec![
        ("inline", 0),
        ("1 thread", 1),
        ("4 threads", 4),
        ("3 std::threads", 3),
    ]
}

fn new_index(f: &Fixture) -> VaultIndex {
    VaultIndex::new(dialect_config(f.vault.config()))
}

fn wait_pending(loader: &IndexLoader, count: usize) {
    let start = Instant::now();
    while loader.pending_results() < count && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(loader.pending_results(), count);
}

/// Load with `step` as the app does.
fn step_to_the_end(loader: &mut IndexLoader, f: &mut Fixture, index: &mut VaultIndex) {
    let start = Instant::now();
    loop {
        match loader.step(&mut f.vault, index, &mut || false) {
            LoaderStep::Done => break,
            LoaderStep::Waiting => std::thread::sleep(Duration::from_millis(1)),
            LoaderStep::More => {}
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "the loader never finished"
        );
    }
}

fn pool_of(kind: usize, threads: &Arc<Threads>) -> WorkerPool {
    if kind == 0 {
        WorkerPool::default()
    } else {
        threads.pool(kind)
    }
}

#[test]
fn load_equals_serial() {
    for (name, kind) in pool_rows() {
        let mut f = Fixture::tricky(150, true);
        let mut index = new_index(&f);
        let threads = Threads::new();
        let options = LoaderOptions {
            first_folder: f.vault.config().journals_folder.clone(),
            ..LoaderOptions::default()
        };
        let mut loader = IndexLoader::new(pool_of(kind, &threads), options);
        let files = f.vault.files();
        loader.start(&mut f.vault, &mut index, &files);
        assert!(!loader.is_done(), "{name}");
        step_to_the_end(&mut loader, &mut f, &mut index);
        assert!(loader.is_done(), "{name}");
        assert_eq!(loader.take_events(), vec![LoaderEvent::Finished], "{name}");
        assert_eq!(loader.progress(), 1.0, "{name}");
        let stats = loader.stats(&f.vault);
        assert_eq!(stats.attachments, 2, "{name}");
        // The conflict copy and the trash are not read.
        assert_eq!(stats.total, 2 + 162, "{name}");
        assert_eq!(note_count(&f.vault), 162, "{name}");
        assert_eq!(stats.merged, stats.total, "{name}");
        assert_eq!(stats.parsed, 162, "{name}");
        assert_eq!(stats.dropped, 0, "{name}");
        assert_eq!(stats.read_failed, 0, "{name}");
        assert_eq!(stats.workers, kind, "{name}");
        drop(loader);
        threads.join();
        index.flush_search();
        let mut serial_fixture = Fixture::tricky(150, true);
        let mut serial = serial_index(&mut serial_fixture.vault);
        serial.flush_search();
        compare_indexes(&index, &serial, name);
        assert_eq!(
            describe_recency(&index),
            describe_recency(&serial),
            "{name}"
        );
        assert_eq!(index.pending_search_documents(), 0, "{name}");
        for q in ["zolw", "spotkanie", "strona 12", "duza"] {
            assert_eq!(
                describe_search(&index.search(q, DEFAULT_SEARCH_LIMIT)),
                describe_search(&serial.search(q, DEFAULT_SEARCH_LIMIT)),
                "{name}: {q}"
            );
        }
    }
}

/// `finish` blocks until everything is merged (taking unstarted files itself) and is a no-op when
/// done; destruction mid-load never waits for the workers nor crashes.
#[test]
fn finish_in_every_state() {
    for (name, kind) in pool_rows() {
        let mut f = Fixture::tricky(40, false);
        let threads = Threads::new();
        let mut index = new_index(&f);
        {
            let mut loader = IndexLoader::new(pool_of(kind, &threads), LoaderOptions::default());
            let files = f.vault.files();
            loader.start(&mut f.vault, &mut index, &files);
            loader.step(&mut f.vault, &mut index, &mut || true);
            loader.finish(&mut f.vault, &mut index);
            assert!(loader.is_done(), "{name}");
            let stats = loader.stats(&f.vault);
            assert_eq!(stats.merged, stats.total, "{name}");
            loader.finish(&mut f.vault, &mut index); // twice: nothing
            assert_eq!(
                loader.step(&mut f.vault, &mut index, &mut || false),
                LoaderStep::Done,
                "{name}"
            );
        }
        threads.join();
        let mut serial_fixture = Fixture::tricky(40, false);
        index.flush_search();
        let mut serial = serial_index(&mut serial_fixture.vault);
        serial.flush_search();
        compare_indexes(&index, &serial, name);
        // Destroyed mid-load: no crash, the workers stop after their file.
        let mut other = new_index(&f);
        {
            let mut loader = IndexLoader::new(pool_of(kind, &threads), LoaderOptions::default());
            let files = f.vault.files();
            loader.start(&mut f.vault, &mut other, &files);
            loader.step(&mut f.vault, &mut other, &mut || true);
        }
        threads.join();
    }
}

/// What a vault event does in the app (`Workspace::onVaultChanged`): the loader forgets the
/// paths, the index follows.
fn handle(
    loader: &mut IndexLoader,
    f: &mut Fixture,
    index: &mut VaultIndex,
    changes: &[VaultChange],
) {
    for c in changes {
        loader.forget(&c.path);
        loader.forget(&c.old_path);
        match c.kind {
            ChangeType::Deleted => index.remove(&c.path),
            ChangeType::Renamed => {
                let text = f.vault.read_text(&c.path).unwrap_or_default();
                index.rename(&c.old_path, &c.path, &text);
            }
            _ => {
                let text = f.vault.read_text(&c.path).unwrap_or_default();
                index.update(&c.path, &text);
            }
        }
    }
}

/// A file changed after the scan: before the first step, mid-load, and after a worker read it but
/// before its merge — the index ends up as the disk (the vault reports the change, the caller
/// forgets the path and indexes it itself, as Workspace does).
#[test]
fn changes_during_load() {
    for change in ["modify", "delete", "rename", "create"] {
        for (when, label) in [(0, "before"), (1, "mid-load"), (2, "after the read")] {
            let name = format!("{change} {label}");
            let mut f = Fixture::tricky(60, false);
            let mut index = new_index(&f);
            let manual = ManualPool::new();
            let options = LoaderOptions {
                max_pending: 100_000,
                ..LoaderOptions::default()
            };
            let mut loader = IndexLoader::new(manual.pool(2), options);
            let files = f.vault.files();
            loader.start(&mut f.vault, &mut index, &files);
            let target = "Strony/Strona 7.md";
            let apply_change = |f: &Fixture| match change {
                "modify" => f.write_behind(
                    target,
                    "- zmieniona po skanowaniu [[Nowa]] #zmiana\n".as_bytes(),
                ),
                "delete" => assert!(f.fs.remove_file(&f.abs(target)), "{name}"),
                "rename" => assert!(
                    f.fs.rename(&f.abs(target), &f.abs("Strony/Przeniesiona.md")),
                    "{name}"
                ),
                _ => f.write_behind("Nowa.md", "- nowa strona [[A]]\n".as_bytes()),
            };
            if when == 0 {
                apply_change(&f);
            }
            manual.run_all();
            if when == 2 {
                // Every note read and prepared, none merged.
                wait_pending(&loader, note_count(&f.vault));
                apply_change(&f);
            }
            if when == 1 {
                let start = Instant::now();
                while loader.pending_results() < 10 && start.elapsed() < Duration::from_secs(10) {
                    std::thread::yield_now();
                }
                loader.step(&mut f.vault, &mut index, &mut || true);
                apply_change(&f);
            }
            // The watcher's report.
            let changes = f.vault.rescan();
            handle(&mut loader, &mut f, &mut index, &changes);
            f.vault.process_pending_events();
            let events = f.vault.take_events();
            let mut reported = false;
            for event in events {
                if let VaultEvent::Changed { changes, .. } = event {
                    reported = true;
                    handle(&mut loader, &mut f, &mut index, &changes);
                }
            }
            assert!(reported || !changes.is_empty(), "{name}");
            step_to_the_end(&mut loader, &mut f, &mut index);
            manual.join();
            let mut fresh_fixture = Fixture::open(&[]);
            // The disk as it is now, in a vault of its own.
            for file in f.vault.files() {
                if let Some(bytes) = f.fs.file(&f.vault.absolute_path(&file.path)) {
                    fresh_fixture.write_behind(&file.path, &bytes);
                }
            }
            let _ = fresh_fixture.vault.rescan();
            let mut fresh = serial_index(&mut fresh_fixture.vault);
            fresh.flush_search();
            index.flush_search();
            compare_indexes(&index, &fresh, &name);
            if when == 2 && change != "create" {
                assert!(loader.stats(&f.vault).dropped >= 1, "{name}");
            }
        }
    }
}

#[test]
fn config_change_mid_load() {
    let mut files = common::tricky_vault(40, false);
    files.push((
        "Dziennik/2026-10-29.md".into(),
        "- ⏰ 2026-10-30\n".as_bytes().to_vec(),
    ));
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let mut f = Fixture::open_bytes(&refs);
    let mut index = new_index(&f);
    let manual = ManualPool::new();
    let mut loader = IndexLoader::new(manual.pool(2), LoaderOptions::default());
    let list = f.vault.files();
    loader.start(&mut f.vault, &mut index, &list);
    manual.run_all();
    wait_pending(&loader, note_count(&f.vault)); // prepared with the old config
    let mut config = index.config().clone();
    config.journals_folder = "Dziennik".into();
    config.default_reminder_time = jiff::civil::time(7, 15, 0, 0);
    index.set_config(config.clone());
    loader.config_changed(&index);
    loader.finish(&mut f.vault, &mut index);
    manual.join();
    let mut fresh = VaultIndex::new(config);
    for file in f.vault.files() {
        if brulion_util::paths::is_ignored(&file.path) {
            continue;
        }
        if brulion_util::paths::is_markdown(&file.path) {
            if let Some(text) = f.vault.read_text(&file.path) {
                fresh.update(&file.path, &text);
            }
        } else {
            fresh.update(&file.path, "");
        }
    }
    index.flush_search();
    fresh.flush_search();
    compare_indexes(&index, &fresh, "config");
    let journal = index.note("Dziennik/2026-10-29.md").expect("the journal");
    assert!(journal.journal_date.is_some());
    assert_eq!(
        journal.reminders[0].at.time,
        Some(jiff::civil::time(7, 15, 0, 0))
    );
}

/// Workers pause at `max_pending` prepared notes until the owner merges some.
#[test]
fn back_pressure() {
    let mut f = Fixture::tricky(150, false);
    let mut index = new_index(&f);
    let manual = ManualPool::new();
    let options = LoaderOptions {
        max_pending: 4,
        ..LoaderOptions::default()
    };
    let mut loader = IndexLoader::new(manual.pool(3), options);
    let files = f.vault.files();
    loader.start(&mut f.vault, &mut index, &files);
    manual.run_all();
    let start = Instant::now();
    while loader.pending_results() < 4 && start.elapsed() < Duration::from_secs(10) {
        std::thread::yield_now();
    }
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(loader.pending_results(), 4); // never more
    assert_eq!(loader.stats(&f.vault).merged, 0);
    loader.step(&mut f.vault, &mut index, &mut || false); // merges: the workers go on
    loader.finish(&mut f.vault, &mut index);
    manual.join();
    let stats = loader.stats(&f.vault);
    assert_eq!(stats.merged, stats.total);
}

/// The owner takes the workers' results in batches: a step whose time is up right after the last
/// note of a full batch gives that batch's space back, so workers waiting for space go on and
/// their results wake the owner (a load once stood still there: Waiting for workers that waited
/// for space). Steps of no time merge one note each, so every batch ends that way.
#[test]
fn back_pressure_with_tiny_steps() {
    for max_pending in [1, 4, 16] {
        let mut f = Fixture::tricky(150, false);
        let mut index = new_index(&f);
        let threads = Threads::new();
        // The host's event loop: a waker call posts `on_posted` to the owner's thread, delivered
        // before the next step (the C++'s queued invocation).
        let posts = Arc::new(AtomicUsize::new(0));
        {
            let counted = posts.clone();
            let options = LoaderOptions {
                max_pending,
                results_ready: Some(Arc::new(move || {
                    counted.fetch_add(1, Ordering::SeqCst);
                })),
                ..LoaderOptions::default()
            };
            let mut loader = IndexLoader::new(threads.pool(3), options);
            let files = f.vault.files();
            loader.start(&mut f.vault, &mut index, &files);
            let start = Instant::now();
            loop {
                if posts.swap(0, Ordering::SeqCst) > 0 {
                    loader.on_posted();
                }
                match loader.step(&mut f.vault, &mut index, &mut || true) {
                    LoaderStep::Done => break,
                    LoaderStep::Waiting => {
                        // As the app: nothing until the waker (no polling).
                        while posts.load(Ordering::SeqCst) == 0
                            && start.elapsed() < Duration::from_secs(30)
                        {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    }
                    LoaderStep::More => {}
                }
                assert!(
                    start.elapsed() < Duration::from_secs(30),
                    "the load stood still"
                );
            }
            let stats = loader.stats(&f.vault);
            assert_eq!(stats.merged, stats.total, "{max_pending}");
        }
        threads.join();
        index.flush_search();
        let mut serial_fixture = Fixture::tricky(150, false);
        let mut serial = serial_index(&mut serial_fixture.vault);
        serial.flush_search();
        compare_indexes(&index, &serial, "tiny steps");
    }
}

/// The workers' reads are recorded by the vault as `read_text` records them: an external
/// overwrite afterwards gets a History snapshot of the text the index saw.
#[test]
fn vault_bookkeeping_after_detached_reads() {
    let mut files = common::tricky_vault(10, false);
    files.push((
        "Notatka.md".into(),
        "- pierwotna treść\n".as_bytes().to_vec(),
    ));
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let mut f = Fixture::open_bytes(&refs);
    let mut index = new_index(&f);
    let threads = Threads::new();
    {
        let mut loader = IndexLoader::new(threads.pool(2), LoaderOptions::default());
        let list = f.vault.files();
        loader.start(&mut f.vault, &mut index, &list);
        loader.finish(&mut f.vault, &mut index);
    }
    threads.join();
    f.write_behind("Notatka.md", "- nadpisana przez inny program\n".as_bytes());
    let changes = f.vault.rescan();
    assert_eq!(changes.len(), 1);
    let history = f.vault.history().expect("history").clone();
    let entries = history.list("Notatka.md");
    assert_eq!(entries.len(), 1);
    assert_eq!(
        history.read(&entries[0].id).unwrap_or_default(),
        "- pierwotna treść\n"
    );
}

/// Journals first, newest first: the merge order (seen by one note per step).
#[test]
fn journals_first() {
    let mut f = Fixture::open(&[
        ("A.md", "- a\n"),
        ("journals/2026-10-27.md", "- 27\n"),
        ("journals/2026-10-29.md", "- 29\n"),
        ("journals/2026-10-28.md", "- 28\n"),
        ("B.md", "- b\n"),
    ]);
    let mut index = new_index(&f);
    let options = LoaderOptions {
        first_folder: "journals".into(),
        ..LoaderOptions::default()
    };
    let mut loader = IndexLoader::new(WorkerPool::default(), options);
    let files = f.vault.files();
    loader.start(&mut f.vault, &mut index, &files);
    let mut order: Vec<String> = Vec::new();
    for _ in 0..20 {
        if loader.is_done() {
            break;
        }
        loader.step(&mut f.vault, &mut index, &mut || true); // one note per step
        for p in index.paths().iter() {
            if !order.iter().any(|o| **o == **p) {
                order.push(p.to_string());
            }
        }
    }
    assert_eq!(
        order,
        vec![
            "journals/2026-10-29.md",
            "journals/2026-10-28.md",
            "journals/2026-10-27.md",
            "A.md",
            "B.md"
        ]
    );
    // Recency is the path order, whatever the merge order.
    let mut serial_fixture = Fixture::open(&[
        ("A.md", "- a\n"),
        ("journals/2026-10-27.md", "- 27\n"),
        ("journals/2026-10-29.md", "- 29\n"),
        ("journals/2026-10-28.md", "- 28\n"),
        ("B.md", "- b\n"),
    ]);
    let serial = serial_index(&mut serial_fixture.vault);
    assert_eq!(describe_recency(&index), describe_recency(&serial));
}

/// A search while loading finds the notes merged so far; after the full-text index built is
/// adopted, search equals a fresh index's.
#[test]
fn search_during_load() {
    let mut f = Fixture::tricky(150, true);
    let mut index = new_index(&f);
    let manual = ManualPool::new();
    let options = LoaderOptions {
        max_pending: 100_000,
        ..LoaderOptions::default()
    };
    let mut loader = IndexLoader::new(manual.pool(2), options);
    let files = f.vault.files();
    loader.start(&mut f.vault, &mut index, &files);
    manual.run_all();
    wait_pending(&loader, note_count(&f.vault));
    while index.paths().is_empty() {
        loader.step(&mut f.vault, &mut index, &mut || true); // the attachments first, then one note
    }
    let merged: Vec<String> = index.paths().iter().map(|p| p.to_string()).collect();
    assert!(!merged.is_empty());
    for h in index.search("wiersz", DEFAULT_SEARCH_LIMIT) {
        assert!(merged.iter().any(|m| **m == *h.path));
    }
    loader.finish(&mut f.vault, &mut index);
    manual.join();
    index.flush_search();
    assert_eq!(index.pending_search_documents(), 0);
    let mut serial_fixture = Fixture::tricky(150, true);
    let mut serial = serial_index(&mut serial_fixture.vault);
    serial.flush_search();
    for q in ["zolw", "strona", "zadanie 12", "wiersz 1000"] {
        assert_eq!(
            describe_search(&index.search(q, DEFAULT_SEARCH_LIMIT)),
            describe_search(&serial.search(q, DEFAULT_SEARCH_LIMIT)),
            "{q}"
        );
    }
}

#[test]
fn empty_vault() {
    let mut f = Fixture::open(&[]);
    let mut index = VaultIndex::default();
    let mut loader = IndexLoader::new(WorkerPool::default(), LoaderOptions::default());
    let files = f.vault.files();
    loader.start(&mut f.vault, &mut index, &files);
    assert!(loader.is_done()); // at once: Workspace::ready() right after open()
    assert_eq!(loader.take_events(), vec![LoaderEvent::Finished]);
    assert_eq!(
        loader.step(&mut f.vault, &mut index, &mut || false),
        LoaderStep::Done
    );
    assert!(loader.take_events().is_empty());
    assert_eq!(loader.progress(), 1.0);
}
