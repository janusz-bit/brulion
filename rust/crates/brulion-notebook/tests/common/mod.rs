//! Helpers shared by the notebook tests: a vault in a folder in memory with files written
//! "behind its back", and the clock of 2026-10-14 10:30 the tests use.
#![allow(dead_code)]

use std::sync::Arc;

use brulion_dates::Now;
use brulion_vault::{MemFs, Vault, VaultClock, VaultFs};
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;

pub const TMP: &str = "/tmp/t";

/// A fixed wall clock (UTC), 2026-10-14 10:11:12.
#[derive(Debug)]
pub struct TestClock;

impl VaultClock for TestClock {
    fn now_ms(&self) -> i64 {
        1_791_972_672_000
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

/// "Now" of the tests: Wednesday 2026-10-14 10:30.
pub fn now() -> Now {
    Now::floating(date(2026, 10, 14).at(10, 30, 0, 0))
}

pub fn now_at(dt: DateTime) -> Now {
    Now::floating(dt)
}

/// A vault ("/tmp/t/vN") over a file system in memory, with its device state next to it.
pub struct Fixture {
    pub fs: MemFs,
    pub vault: Vault,
    pub root: String,
}

impl Fixture {
    /// Opens a vault holding `files` (path, text).
    pub fn open(files: &[(&str, &str)]) -> Self {
        let bytes: Vec<(&str, &[u8])> = files.iter().map(|(p, c)| (*p, c.as_bytes())).collect();
        Self::open_bytes(&bytes)
    }

    pub fn open_bytes(files: &[(&str, &[u8])]) -> Self {
        let fs = MemFs::new();
        let root = format!("{TMP}/v");
        assert!(fs.mkdir_p(&root));
        let fixture = Fixture {
            fs: fs.clone(),
            vault: Vault::new(
                &root,
                &format!("{TMP}/state"),
                Arc::new(fs),
                Arc::new(TestClock),
            ),
            root,
        };
        for (path, bytes) in files {
            fixture.write_behind(path, bytes);
        }
        let mut fixture = fixture;
        fixture.vault.open().expect("the vault opens");
        fixture
    }

    pub fn abs(&self, rel: &str) -> String {
        format!("{}/{rel}", self.root)
    }

    /// Writes `bytes` to `root/rel` like another program would (folders are created).
    pub fn write_behind(&self, rel: &str, bytes: &[u8]) {
        assert!(self.fs.write_file(&self.abs(rel), bytes, None), "{rel}");
    }

    pub fn read_raw(&self, rel: &str) -> Vec<u8> {
        self.fs.file(&self.abs(rel)).unwrap_or_default()
    }

    pub fn read_str(&self, rel: &str) -> String {
        String::from_utf8_lossy(&self.read_raw(rel)).into_owned()
    }

    pub fn exists_behind(&self, rel: &str) -> bool {
        self.fs.metadata(&self.abs(rel)).is_some()
    }
}

/// Threads started by the tests' pools, joined at the end.
#[derive(Debug, Default)]
pub struct Threads {
    handles: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl Threads {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// A pool of `threads` workers on plain `std::thread`s.
    pub fn pool(self: &Arc<Self>, threads: usize) -> brulion_notebook::pool::WorkerPool {
        let me = self.clone();
        brulion_notebook::pool::WorkerPool::new(threads, move |job| {
            let handle = std::thread::spawn(job);
            me.handles.lock().expect("lock").push(handle);
        })
    }

    pub fn join(&self) {
        let handles: Vec<_> = std::mem::take(&mut *self.handles.lock().expect("lock"));
        for handle in handles {
            handle.join().expect("a worker");
        }
    }
}

impl Drop for Threads {
    fn drop(&mut self) {
        self.join();
    }
}

/// A vault and an index that follows its changes (what the app's Workspace and `Notebook` do).
pub struct Env {
    pub fixture: Fixture,
    pub index: brulion_index::VaultIndex,
}

impl Env {
    pub fn open(files: &[(&str, &str)]) -> Self {
        let bytes: Vec<(&str, &[u8])> = files.iter().map(|(p, c)| (*p, c.as_bytes())).collect();
        Self::open_bytes(&bytes)
    }

    pub fn open_bytes(files: &[(&str, &[u8])]) -> Self {
        let mut fixture = Fixture::open_bytes(files);
        let index = brulion_notebook::pages::build_index(&mut fixture.vault);
        // (The events of opening are the index's already.)
        fixture.vault.take_events();
        Env { fixture, index }
    }

    /// Delivers the vault's events since the last call to the index.
    pub fn pump(&mut self) {
        let events = self.fixture.vault.take_events();
        brulion_notebook::follow_events(&mut self.fixture.vault, &mut self.index, events);
    }

    pub fn vault(&mut self) -> &mut brulion_vault::Vault {
        &mut self.fixture.vault
    }
}

pub mod compare;

use brulion_index::VaultIndex;
use brulion_vault::FileStat;

/// A pool whose jobs run only when the test says so (on `std::thread`s).
#[derive(Default)]
pub struct ManualPool {
    jobs: std::sync::Mutex<Vec<brulion_notebook::pool::Job>>,
    threads: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl std::fmt::Debug for ManualPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManualPool").finish_non_exhaustive()
    }
}

impl ManualPool {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn pool(self: &Arc<Self>, threads: usize) -> brulion_notebook::pool::WorkerPool {
        let me = self.clone();
        brulion_notebook::pool::WorkerPool::new(threads, move |job| {
            me.jobs.lock().expect("lock").push(job);
        })
    }

    pub fn run_all(&self) {
        let jobs: Vec<_> = std::mem::take(&mut *self.jobs.lock().expect("lock"));
        for job in jobs {
            let handle = std::thread::spawn(job);
            self.threads.lock().expect("lock").push(handle);
        }
    }

    pub fn join(&self) {
        let threads: Vec<_> = std::mem::take(&mut *self.threads.lock().expect("lock"));
        for t in threads {
            t.join().expect("a worker");
        }
    }
}

impl Drop for ManualPool {
    fn drop(&mut self) {
        self.run_all();
        self.join();
    }
}

/// Notes that link to each other in every way the index resolves, plus the hard cases
/// (`writeTrickyVault`).
pub fn tricky_vault(generated: usize, big_note: bool) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut add = |path: &str, bytes: &[u8]| files.push((path.to_owned(), bytes.to_vec()));
    add("A.md", "- [[a]] i [[B]] #tag\n- ((id1)) ^id0\n".as_bytes());
    add(
        "x/sub/a.md",
        "- mała litera [[A]] [[sub/a]] ^id1\n".as_bytes(),
    );
    add(
        "x/A.md",
        "---\naliases: [Alias, \"Łódź\"]\n---\n- [[./A]] [[../A]] [[/A]]\n".as_bytes(),
    );
    add(
        "Z\u{307}o\u{301}\u{142}w.md",
        "- NFD [[Żółw]] #żółw\n".as_bytes(),
    ); // an NFD name (macOS)
    add("y/c.markdown", "- [[C]] [[c.markdown]]\n".as_bytes());
    add(
        "C.md",
        "\u{FEFF}- BOM i [[Alias]]\r\n- CRLF ⏰ 2026-10-29 08:00\r\n".as_bytes(),
    );
    add("assets/zdjęcie.png", b"\x89PNG");
    add("assets/plik.pdf", b"%PDF");
    add(
        "A.sync-conflict-20261028-120000-ABCDEFG.md",
        "- konflikt\n".as_bytes(),
    );
    add(".trash/stara.md", "- w koszu\n".as_bytes());
    add("Pusta.md", b"");
    add("Zły UTF-8.md", b"- \xff\xfe [[A]]\n");
    add(
        "journals/2026-10-27.md",
        "- [ ] zadanie 📅 2026-10-28 #praca\n".as_bytes(),
    );
    add(
        "journals/2026-10-28.md",
        "- [[Spotkanie]] i [[Brak]] ⏰ 21:00\n".as_bytes(),
    );
    add(
        "Dziennik/2026-10-28 środa.md",
        "- [[journals/2026-10-28]]\n".as_bytes(),
    );
    if big_note {
        // (No links: backlinks() and unlinked references stay cheap.)
        let mut big = String::new();
        let mut i = 0;
        while big.len() < 128 * 1024 {
            big.push_str(&format!("- wiersz {i} o żółwiu\n"));
            i += 1;
        }
        add("Duża.md", big.as_bytes());
    }
    for i in 0..generated {
        add(
            &format!("Strony/Strona {i}.md"),
            format!(
                "- Strona {i} [[Strona {}]] #t{}\n  - dziecko ((id1))\n- [ ] zadanie {i} 📅 2026-11-0{}\n",
                (i * 7) % generated,
                i % 5,
                1 + i % 9
            )
            .as_bytes(),
        );
    }
    files
}

/// The index built file by file on this thread, in path order (what Workspace did before L1).
pub fn serial_index(vault: &mut brulion_vault::Vault) -> VaultIndex {
    let mut index = VaultIndex::new(brulion_notebook::dialect_config(vault.config()));
    index.begin_batch(brulion_index::Links::Now);
    let files: Vec<FileStat> = vault.files();
    for f in files {
        if brulion_util::paths::is_ignored(&f.path) {
            continue;
        }
        if brulion_util::paths::is_markdown(&f.path) {
            if let Some(text) = vault.read_text(&f.path) {
                index.update(&f.path, &text);
            }
        } else {
            index.update(&f.path, "");
        }
    }
    index.end_batch(brulion_index::Links::Now);
    index
}

/// The notes the loader reads (Markdown, indexable).
pub fn note_count(vault: &brulion_vault::Vault) -> usize {
    vault
        .files()
        .iter()
        .filter(|f| {
            brulion_util::paths::is_markdown(&f.path) && brulion_index::is_indexable(&f.path)
        })
        .count()
}

impl Fixture {
    /// A vault holding a [`tricky_vault`].
    pub fn tricky(generated: usize, big_note: bool) -> Self {
        let files = tricky_vault(generated, big_note);
        let refs: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(p, b)| (p.as_str(), b.as_slice()))
            .collect();
        Fixture::open_bytes(&refs)
    }
}

impl Fixture {
    /// A second vault over the same file system (another process, as it were), opened.
    pub fn reopen(&self) -> Fixture {
        let mut vault = Vault::new(
            &self.root,
            &format!("{TMP}/state"),
            Arc::new(self.fs.clone()),
            Arc::new(TestClock),
        );
        vault.open().expect("the vault opens");
        Fixture {
            fs: self.fs.clone(),
            vault,
            root: self.root.clone(),
        }
    }
}
