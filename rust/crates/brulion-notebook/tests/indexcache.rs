//! `tst_notebook_indexcache`: the index cache on disk — a notebook loaded with `IndexLoader` from
//! a cache written by `IndexCacheKeeper` equals one built by parsing; a note is taken from the
//! cache only while its path, size and text match (a touched file is a hit, a same-size same-time
//! edit a miss), another journal configuration or a corrupt file makes the whole cache unused;
//! the full-text index comes from the cache (or is rebuilt when the cache had none); the keeper
//! saves after a load that parsed, when the app asks (going to the background, closing) and at
//! the latest a while after the first unsaved change — not again after every pause in typing —,
//! the encoding and the file on a pool thread (inline without one), never for small notebooks nor
//! above its size limit (`index_cache_budget` where storage has a quota), and reports a folder it
//! cannot write; a file written after edits loads to the index the edits made. The keeper's
//! timers are played by [`Host`] (virtual time: a timer fires when the test asks).

mod common;

use std::time::{Duration, Instant};

use brulion_index::{DEFAULT_SEARCH_LIMIT, VaultIndex};
use brulion_notebook::pool::WorkerPool;
use brulion_notebook::{
    IndexCacheKeeper, IndexLoader, KeeperEvent, KeeperPolicy, LoaderOptions, LoaderStats,
    dialect_config, index_cache_budget,
};
use brulion_vault::VaultFs;
use brulion_vault::config::VaultConfig;
use common::compare::{compare_indexes, describe_search};
use common::{Fixture, Threads, serial_index};

const CACHE: &str = "/tmp/t/state/index-cache.bin";

fn write_vault(notes: usize) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (
            "Dziennik/2026-10-28 środa.md".into(),
            "- [ ] zadanie ⏰ 2026-10-29 08:00 #praca\n"
                .as_bytes()
                .to_vec(),
        ),
        (
            "journals/2026-10-28.md".into(),
            "- dziennik [[Strona 1]]\n".as_bytes().to_vec(),
        ),
        ("assets/zdjęcie.png".into(), b"\x89PNG".to_vec()),
        (
            "Żółw.md".into(),
            "---\naliases: [Zolw]\ntags: [zwierzę]\n---\n- żółw ^id1\n"
                .as_bytes()
                .to_vec(),
        ),
    ];
    for i in 0..notes {
        files.push((
            format!("Strony/Strona {i}.md"),
            format!(
                "- Strona {i} o żółwiu [[Strona {}]] #t{}\n  - ((id1)) spotkanie {i}\n",
                (i * 3) % notes,
                i % 4
            )
            .into_bytes(),
        ));
    }
    files
}

fn fixture_of(files: &[(String, Vec<u8>)]) -> Fixture {
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    Fixture::open_bytes(&refs)
}

struct Loaded {
    f: Fixture,
    index: VaultIndex,
    stats: LoaderStats,
}

/// Load the notebook of `like`'s file system with the cache at `cache` (threads 0: inline).
fn load(like: &Fixture, cache: &str, threads: usize, config: Option<&VaultConfig>) -> Loaded {
    let mut f = like.reopen();
    if let Some(config) = config {
        assert!(f.vault.save_config(config));
    }
    let mut index = VaultIndex::new(dialect_config(f.vault.config()));
    let pool = Threads::new();
    let workers = if threads > 0 {
        pool.pool(threads)
    } else {
        WorkerPool::default()
    };
    let options = LoaderOptions {
        cache_path: cache.into(),
        qt_version: "6.12.0".into(),
        app_version: "0.36.8".into(),
        ..LoaderOptions::default()
    };
    let mut loader = IndexLoader::new(workers, options);
    let files = f.vault.files();
    loader.start(&mut f.vault, &mut index, &files);
    loader.finish(&mut f.vault, &mut index);
    let stats = loader.stats(&f.vault);
    drop(loader);
    pool.join();
    Loaded { f, index, stats }
}

fn policy(min_notes: usize) -> KeeperPolicy {
    KeeperPolicy {
        min_notes,
        qt_version: "6.12.0".into(),
        app_version: "0.36.8".into(),
        ..KeeperPolicy::default()
    }
}

/// Write the cache of a loaded notebook (what the keeper does).
fn save(l: &mut Loaded, cache: &str, min_notes: usize) -> bool {
    let mut keeper = IndexCacheKeeper::new(WorkerPool::default(), cache, policy(min_notes), None);
    keeper.save_now(&mut l.f.vault, &mut l.index)
}

fn file_mtime(f: &Fixture, rel: &str) -> i64 {
    f.fs.metadata(&f.abs(rel))
        .and_then(|m| m.target)
        .map_or(0, |t| t.mtime_ms)
}

#[test]
fn validation() {
    // (change, misses: notes parsed (not from the cache); -1: the cache unused)
    let rows: Vec<(&str, i64)> = vec![
        ("unchanged", 0),
        ("touched", 0),
        ("same size and time", 1),
        ("appended", 1),
        ("renamed", 1),
        ("new file", 1),
        ("deleted", 0),
        ("BOM added", 1),
        ("journal config", -1),
        ("corrupt file", -1),
        ("no cache file", -1),
    ];
    for threads in [0usize, 3] {
        for (change, misses) in &rows {
            let name = format!("{change} ({threads})");
            let like = fixture_of(&write_vault(40));
            {
                let mut first = load(&like, CACHE, threads, None);
                assert_eq!(first.stats.cache, "absent", "{name}");
                assert_eq!(first.stats.parsed, 43, "{name}"); // 40 pages, 2 journals, Żółw
                first.index.flush_search();
                assert!(save(&mut first, CACHE, 0), "{name}");
            }
            let target = "Strony/Strona 7.md";
            let before = like.read_raw(target);
            let mut config = VaultConfig::default();
            let mut config_changed = false;
            match *change {
                "touched" => {
                    let mtime = file_mtime(&like, target) + 3600 * 1000;
                    assert!(like.fs.write_file(&like.abs(target), &before, Some(mtime)));
                }
                "same size and time" => {
                    let mtime = file_mtime(&like, target);
                    let other = String::from_utf8(before.clone())
                        .expect("utf-8")
                        .replace("Strona 7 o", "Strona 7 0");
                    assert_eq!(other.len(), before.len());
                    assert!(
                        like.fs
                            .write_file(&like.abs(target), other.as_bytes(), Some(mtime))
                    );
                }
                "appended" => {
                    let mut text = before.clone();
                    text.extend_from_slice("- dopisane [[Nowa]]\n".as_bytes());
                    like.write_behind(target, &text);
                }
                "renamed" => assert!(
                    like.fs
                        .rename(&like.abs(target), &like.abs("Strony/Przeniesiona.md"))
                ),
                "new file" => like.write_behind("Nowa.md", "- nowa strona [[Żółw]]\n".as_bytes()),
                "deleted" => assert!(like.fs.remove_file(&like.abs(target))),
                "BOM added" => {
                    let mut text = b"\xEF\xBB\xBF".to_vec();
                    text.extend_from_slice(&before);
                    like.write_behind(target, &text);
                }
                "journal config" => {
                    config.journals_folder = "Dziennik".into();
                    config_changed = true;
                }
                "corrupt file" => {
                    let mut bytes = like.fs.file(CACHE).expect("the cache");
                    let at = bytes.len() - 64; // in the directory: the whole cache is unusable
                    bytes[at..at + 8].copy_from_slice(b"XXXXXXXX");
                    assert!(like.fs.write_file(CACHE, &bytes, None));
                }
                "no cache file" => assert!(like.fs.remove_file(CACHE)),
                _ => {}
            }
            let mut second = load(&like, CACHE, threads, config_changed.then_some(&config));
            let notes = second.index.paths().len();
            if *misses < 0 {
                assert_eq!(second.stats.from_cache, 0, "{name}");
                assert_eq!(second.stats.parsed, notes, "{name}");
                assert_ne!(second.stats.cache, "used", "{name}: {}", second.stats.cache);
                if *change == "journal config" {
                    assert!(second.stats.cache.starts_with("invalid: "), "{name}");
                }
            } else {
                let misses = usize::try_from(*misses).expect("a count");
                assert_eq!(second.stats.cache, "used", "{name}");
                assert_eq!(second.stats.parsed, misses, "{name}");
                assert_eq!(second.stats.from_cache, notes - misses, "{name}");
                assert_eq!(second.stats.records_rejected, 0, "{name}");
            }
            let mut fresh_fixture = like.reopen();
            let mut fresh = serial_index(&mut fresh_fixture.vault);
            second.index.flush_search();
            fresh.flush_search();
            compare_indexes(&second.index, &fresh, &name);
            if threads > 0 && *misses >= 0 {
                assert!(second.stats.search_from_cache, "{name}");
            }
            for q in ["zolw", "spotkanie 7", "dopisane", "strona"] {
                assert_eq!(
                    describe_search(&second.index.search(q, DEFAULT_SEARCH_LIMIT)),
                    describe_search(&fresh.search(q, DEFAULT_SEARCH_LIMIT)),
                    "{name}: {q}"
                );
            }
        }
    }
}

/// Written while the full-text index was incomplete: the documents it had; a warm load builds
/// the rest (in the background, or at once for a search).
#[test]
fn cache_without_search() {
    let like = fixture_of(&write_vault(20));
    {
        let mut first = load(&like, CACHE, 0, None); // inline: the search is not built yet
        assert!(first.index.pending_search_documents() > 0);
        assert!(save(&mut first, CACHE, 0));
    }
    let second = load(&like, CACHE, 2, None);
    assert_eq!(second.stats.cache, "used");
    assert!(second.stats.search_from_cache);
    assert_eq!(second.stats.from_cache, 23);
    // The documents the file lacked are built again (on the search worker, or by search()).
    let mut fresh_fixture = like.reopen();
    let fresh = serial_index(&mut fresh_fixture.vault);
    assert_eq!(
        describe_search(&second.index.search("zolw", DEFAULT_SEARCH_LIMIT)),
        describe_search(&fresh.search("zolw", DEFAULT_SEARCH_LIMIT))
    );
}

/// The host of a keeper: the two timers the keeper asks for, in virtual time (a timer fires when
/// the test lets it), and the pool's reports.
#[derive(Debug, Default)]
struct Host {
    due: Option<i64>,
    slices: bool,
    log: Vec<KeeperEvent>,
    due_starts: Vec<i64>,
}

impl Host {
    fn take(&mut self, keeper: &mut IndexCacheKeeper) {
        for event in keeper.take_events() {
            match event {
                KeeperEvent::StartDue { ms } => {
                    self.due = Some(ms);
                    self.due_starts.push(ms);
                }
                KeeperEvent::StopDue => self.due = None,
                KeeperEvent::StartSlices => self.slices = true,
                KeeperEvent::StopSlices => self.slices = false,
                other => self.log.push(other),
            }
        }
    }

    fn saved(&self) -> usize {
        self.log
            .iter()
            .filter(|e| matches!(e, KeeperEvent::Saved { .. }))
            .count()
    }

    /// Plays the timers until `want` saves were reported (or `limit` ran out).
    fn run_until_saved(&mut self, keeper: &mut IndexCacheKeeper, l: &mut Loaded, want: usize) {
        let start = Instant::now();
        loop {
            self.take(keeper);
            if self.saved() >= want {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "no save");
            keeper.process_pool_results();
            self.take(keeper);
            if self.saved() >= want {
                return;
            }
            if self.due.take().is_some() {
                keeper.on_due(&mut l.f.vault, &mut l.index);
            } else if self.slices {
                keeper.on_slice(&mut l.f.vault, &mut l.index);
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

/// The keeper: saves soon after a load that parsed, again at the latest `max_dirty_ms` after a
/// change; nothing for small notebooks, nothing above the size limit; a folder it cannot write is
/// reported.
#[test]
fn keeper_saves() {
    let like = fixture_of(&write_vault(30));
    let mut l = load(&like, CACHE, 0, None);
    l.index.flush_search();
    let threads = Threads::new();
    let mut keeper = IndexCacheKeeper::new(threads.pool(1), CACHE, policy(10), None);
    let mut host = Host::default();
    keeper.loaded(&l.index, &l.stats);
    assert!(keeper.is_dirty());
    host.run_until_saved(&mut keeper, &mut l, 1);
    assert!(like.fs.metadata(CACHE).is_some());
    assert!(matches!(host.log[0], KeeperEvent::Saved { bytes, .. } if bytes > 0));
    assert!(!keeper.is_dirty());
    while keeper.is_saving() {
        keeper.process_pool_results();
        std::thread::sleep(Duration::from_millis(1));
    }
    // A change: saved again (max_dirty_ms).
    l.index.update("Nowa.md", "- nowa");
    keeper.on_index_changed();
    host.run_until_saved(&mut keeper, &mut l, 2);
    assert_eq!(host.saved(), 2);
    threads.join();
    // A load from it takes everything from the cache (Nowa.md is not on disk: absent).
    let warm = load(&like, CACHE, 0, None);
    assert_eq!(warm.stats.from_cache, 33);
    // Small notebooks get none.
    let mut small = IndexCacheKeeper::new(
        WorkerPool::default(),
        "/tmp/t/small.bin",
        policy(1000),
        None,
    );
    assert!(!small.save_now(&mut l.f.vault, &mut l.index));
    assert!(like.fs.metadata("/tmp/t/small.bin").is_none());
    // Above the size limit: nothing written (the old file stays).
    let tiny = KeeperPolicy {
        max_bytes: 100,
        ..policy(10)
    };
    let mut limited = IndexCacheKeeper::new(WorkerPool::default(), CACHE, tiny, None);
    let old_size = like.fs.file(CACHE).map_or(0, |b| b.len());
    assert!(!limited.save_now(&mut l.f.vault, &mut l.index));
    let failures = limited
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, KeeperEvent::SaveFailed { .. }))
        .count();
    assert_eq!(failures, 1);
    assert_eq!(like.fs.file(CACHE).map_or(0, |b| b.len()), old_size);
}

/// Changes are saved when the app asks (`save_if_dirty`: the app goes to the background, the
/// notebook closes) and after `max_dirty_ms` of unsaved changes — however often they come: not
/// 60 s after every pause in typing. The file written loads to the index the edits made.
#[test]
fn keeper_saves_when_asked_not_after_each_change() {
    for threads_count in [2usize, 0] {
        let name = format!("{threads_count} threads");
        let like = fixture_of(&write_vault(30));
        let threads = Threads::new();
        let workers = if threads_count > 0 {
            threads.pool(threads_count)
        } else {
            WorkerPool::default()
        };
        {
            let mut l = load(&like, "", threads_count, None);
            l.index.flush_search();
            let keeper_policy = KeeperPolicy {
                first_save_quiet_ms: 600_000,
                max_dirty_ms: 600_000,
                ..policy(10)
            };
            let mut keeper = IndexCacheKeeper::new(workers, CACHE, keeper_policy, None);
            let mut host = Host::default();
            keeper.loaded(&l.index, &l.stats);
            assert!(keeper.is_dirty(), "{name}");
            // Edits on disk and in the index, with pauses: nothing is written meanwhile.
            for i in 0..5 {
                let path = format!("Strony/Strona {i}.md");
                let text = format!("- zmieniona strona {i} o źdźble [[Żółw]]\n");
                l.f.write_behind(&path, text.as_bytes());
                l.index.update(&path, &text);
                keeper.on_index_changed();
            }
            l.f.write_behind("Nowa ćma.md", "- nowa ćma #owady\n".as_bytes());
            l.index.update("Nowa ćma.md", "- nowa ćma #owady\n");
            assert!(l.f.fs.remove_file(&l.f.abs("Strony/Strona 9.md")));
            l.index.remove("Strony/Strona 9.md");
            let _ = l.f.vault.rescan(); // the vault's sizes of the edited files
            keeper.on_index_changed();
            host.take(&mut keeper);
            assert_eq!(host.saved(), 0, "{name}");
            assert!(l.f.fs.metadata(CACHE).is_none(), "{name}");
            // The app goes to the background: written (on the pool, or right here inline).
            keeper.save_if_dirty(&mut l.f.vault, &mut l.index);
            assert!(!keeper.is_dirty(), "{name}");
            if threads_count == 0 {
                host.take(&mut keeper);
                assert_eq!(host.saved(), 1, "{name}");
                assert!(!keeper.is_saving(), "{name}");
            } else {
                host.run_until_saved(&mut keeper, &mut l, 1);
                assert_eq!(host.saved(), 1, "{name}");
            }
            assert!(l.f.fs.metadata(CACHE).is_some(), "{name}");
            // Nothing new: asking again writes nothing.
            keeper.save_if_dirty(&mut l.f.vault, &mut l.index);
            host.take(&mut keeper);
            assert_eq!(host.saved(), 1, "{name}");
            assert!(!keeper.is_saving(), "{name}");
        }
        threads.join();
        // Loaded from that file: the index the edits made, every note from the cache.
        let mut warm = load(&like, CACHE, threads_count, None);
        assert_eq!(warm.stats.cache, "used", "{name}");
        assert_eq!(warm.stats.parsed, 0, "{name}");
        assert!(warm.stats.search_from_cache, "{name}");
        let mut fresh_fixture = like.reopen();
        let mut fresh = serial_index(&mut fresh_fixture.vault);
        warm.index.flush_search();
        fresh.flush_search();
        compare_indexes(&warm.index, &fresh, &format!("saved after edits ({name})"));
        for q in ["zdzblo", "cma", "spotkanie 9", "zmieniona strona"] {
            assert_eq!(
                describe_search(&warm.index.search(q, DEFAULT_SEARCH_LIMIT)),
                describe_search(&fresh.search(q, DEFAULT_SEARCH_LIMIT)),
                "{name}: {q}"
            );
        }
    }
}

/// While the app stays in front, changes that never pause are written `max_dirty_ms` after the
/// first of them (a pause does not postpone it); the file (encoded on the pool, or in slices on
/// this thread) loads.
#[test]
fn keeper_saves_after_the_longest_wait() {
    for threads_count in [1usize, 0] {
        let name = format!("{threads_count} threads");
        let like = fixture_of(&write_vault(20));
        let threads = Threads::new();
        let workers = if threads_count > 0 {
            threads.pool(threads_count)
        } else {
            WorkerPool::default()
        };
        let mut l = load(&like, "", 0, None);
        l.index.flush_search();
        let keeper_policy = KeeperPolicy {
            first_save_quiet_ms: 600_000,
            max_dirty_ms: 300,
            slice_ms: 1,
            ..policy(10)
        };
        let mut keeper = IndexCacheKeeper::new(workers, CACHE, keeper_policy, None);
        let mut host = Host::default();
        let mut used = l.stats.clone();
        used.cache = "used".into();
        used.parsed = 0;
        used.search_from_cache = true;
        keeper.loaded(&l.index, &used); // nothing to save after the load
        assert!(!keeper.is_dirty(), "{name}");
        // Typing goes on: the longest wait runs from the first change, which no edit restarts (a
        // wait that every edit restarted would never end).
        for edit in 1..=20 {
            l.index
                .update("Pisanie.md", &format!("- tekst pisany bez przerwy {edit}"));
            keeper.on_index_changed();
            host.take(&mut keeper);
        }
        assert_eq!(host.due_starts, vec![300], "{name}"); // started once, by the first change
        host.run_until_saved(&mut keeper, &mut l, 1);
        assert_eq!(host.saved(), 1, "{name}");
        threads.join();
        let warm = load(&like, CACHE, 0, None);
        assert_eq!(warm.stats.cache, "used", "{name}");
        assert_eq!(warm.stats.from_cache, 23, "{name}");
    }
}

/// The keeper goes (the notebook closes) while its file is written on the pool: the write
/// finishes; a save of an older snapshot never replaces a newer file.
#[test]
fn keeper_closes_while_writing() {
    let like = fixture_of(&write_vault(20));
    let threads = Threads::new();
    let mut l = load(&like, "", 0, None);
    l.index.flush_search();
    {
        let mut keeper = IndexCacheKeeper::new(threads.pool(1), CACHE, policy(10), None);
        keeper.loaded(&l.index, &l.stats);
        keeper.save_if_dirty(&mut l.f.vault, &mut l.index);
        assert!(keeper.is_saving());
    }
    threads.join();
    let warm = load(&like, CACHE, 0, None);
    assert_eq!(warm.stats.cache, "used");
    assert_eq!(warm.stats.parsed, 0);
}

#[test]
fn keeper_reports_a_folder_it_cannot_write() {
    let like = fixture_of(&write_vault(12));
    let mut l = load(&like, "", 0, None);
    assert!(like.fs.mkdir_p("/tmp/t/zablokowany"));
    assert!(
        like.fs
            .set_permissions("/tmp/t/zablokowany", true, false, true)
    );
    let mut keeper = IndexCacheKeeper::new(
        WorkerPool::default(),
        "/tmp/t/zablokowany/index-cache.bin",
        policy(1),
        None,
    );
    assert!(!keeper.save_now(&mut l.f.vault, &mut l.index));
    let failures = keeper
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, KeeperEvent::SaveFailed { .. }))
        .count();
    assert_eq!(failures, 1);
}

/// Where storage has a quota (the browser): the old cache plus half of what is free, capped.
#[test]
fn budget() {
    const MB: i64 = 1 << 20;
    let cap = 256 * MB;
    // (name, usage, quota, replaced, expected)
    let rows: Vec<(&str, i64, i64, i64, i64)> = vec![
        ("unknown usage", -1, 100 * MB, 0, cap),
        ("unknown quota", 10 * MB, -1, 0, cap),
        ("quota 0", 10 * MB, 0, 5 * MB, cap),
        ("plenty of room: capped", 50 * MB, 300_000 * MB, 0, cap),
        ("half of what is free", 60 * MB, 100 * MB, 0, 20 * MB),
        ("plus the old cache", 60 * MB, 100 * MB, 8 * MB, 28 * MB),
        (
            "full: only the old one's size",
            100 * MB,
            100 * MB,
            8 * MB,
            8 * MB,
        ),
        ("over the quota", 120 * MB, 100 * MB, 0, 0),
        ("a missing old file", 60 * MB, 100 * MB, -1, 20 * MB),
    ];
    for (name, usage, quota, replaced, expected) in rows {
        assert_eq!(
            index_cache_budget(usage, quota, replaced, cap),
            expected,
            "{name}"
        );
    }
}

/// A budget below the encoded size: nothing is written, the old file stays.
#[test]
fn keeper_keeps_within_its_budget() {
    let like = fixture_of(&write_vault(30));
    let mut l = load(&like, "", 0, None);
    let tight = KeeperPolicy {
        max_bytes: index_cache_budget(1000, 2000, 0, 256 << 20), // 500 bytes
        ..policy(1)
    };
    let mut keeper = IndexCacheKeeper::new(WorkerPool::default(), CACHE, tight, None);
    assert!(!keeper.save_now(&mut l.f.vault, &mut l.index));
    let errors: Vec<String> = keeper
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            KeeperEvent::SaveFailed { error } => Some(error),
            _ => None,
        })
        .collect();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("larger than"));
    assert!(like.fs.metadata(CACHE).is_none());
}
