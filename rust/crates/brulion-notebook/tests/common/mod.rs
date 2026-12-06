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
