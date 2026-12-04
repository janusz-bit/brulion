//! Helpers shared by the vault tests (`tests/core/vault/vaulttest.h`): compact change strings,
//! files written "behind the vault's back" (with distinct, explicit modification times), a
//! controllable clock and a vault fixture over a file system in memory.
#![allow(dead_code)]

mod watch;
#[allow(unused_imports)]
pub use watch::Writer;

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_vault::{
    ChangeType, FileStat, MemFs, Stamps, Vault, VaultChange, VaultClock, VaultEvent, VaultFs,
    change_source_name,
};

pub fn type_name(kind: ChangeType) -> &'static str {
    match kind {
        ChangeType::Created => "create",
        ChangeType::Modified => "modify",
        ChangeType::Deleted => "delete",
        ChangeType::Renamed => "rename",
    }
}

/// "rename:old.md->new.md@user" — compact form of a change.
pub fn short_change(change: &VaultChange) -> String {
    let mut out = format!("{}:", type_name(change.kind));
    if !change.old_path.is_empty() {
        out += &format!("{}->", change.old_path);
    }
    out += &format!("{}@{}", change.path, change_source_name(change.source));
    out
}

pub fn short_changes(changes: &[VaultChange]) -> Vec<String> {
    changes.iter().map(short_change).collect()
}

pub fn sorted(mut list: Vec<String>) -> Vec<String> {
    list.sort();
    list
}

pub fn stat_paths(stats: &[FileStat]) -> Vec<String> {
    stats.iter().map(|s| s.path.clone()).collect()
}

pub fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

static FAKE_MTIME: AtomicI64 = AtomicI64::new(1_700_000_000_000);

/// Distinct modification times far from "now" for files written behind the vault's back.
pub fn next_fake_mtime() -> i64 {
    FAKE_MTIME.fetch_add(1000, Ordering::Relaxed) + 1000
}

/// A controllable local wall clock (UTC), starting at 2026-10-14 10:11:12.
#[derive(Debug)]
pub struct TestClock {
    ms: AtomicI64,
}

/// 2026-10-14 10:11:12 UTC.
pub const CLOCK_START_MS: i64 = 1_791_972_672_000;

impl TestClock {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            ms: AtomicI64::new(CLOCK_START_MS),
        })
    }
    pub fn advance_ms(&self, ms: i64) {
        self.ms.fetch_add(ms, Ordering::Relaxed);
    }
    pub fn set_ms(&self, ms: i64) {
        self.ms.store(ms, Ordering::Relaxed);
    }
}

impl VaultClock for TestClock {
    fn now_ms(&self) -> i64 {
        self.ms.load(Ordering::Relaxed)
    }
    fn time_zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::UTC
    }
}

/// A storage probe a test sets (the path → its storage identity).
pub type StorageProbeFn = Arc<dyn Fn(&str) -> String + Send + Sync>;

pub const TMP: &str = "/tmp/t";

/// A vault in a folder in memory ("/tmp/t/Notatki"), device state in "/tmp/t/state".
pub struct Fixture {
    pub fs: MemFs,
    pub clock: Arc<TestClock>,
    pub vault: Option<Vault>,
    /// Every event since open(), in order.
    pub events: Vec<VaultEvent>,
    pub storage_probe: Option<StorageProbeFn>,
    pub follow_outside_links: bool,
    /// The events of the vault's watcher (a [`brulion_vault::MemWatcher`]), once it watches.
    pub watch_handle: Arc<std::sync::Mutex<Option<brulion_vault::MemWatchHandle>>>,
}

impl Default for Fixture {
    fn default() -> Self {
        Self::new()
    }
}

impl Fixture {
    pub fn new() -> Self {
        let fs = MemFs::new();
        fs.mkdir_p(TMP);
        Self {
            fs,
            clock: TestClock::new(),
            vault: None,
            events: Vec::new(),
            storage_probe: None,
            follow_outside_links: false,
            watch_handle: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    pub fn root(&self) -> String {
        format!("{TMP}/Notatki")
    }
    pub fn state(&self) -> String {
        format!("{TMP}/state")
    }
    pub fn abs(&self, rel: &str) -> String {
        format!("{}/{rel}", self.root())
    }

    /// Writes `bytes` to `root/rel` like another program would (folders are created), with a
    /// fresh distinct modification time.
    pub fn write(&self, rel: &str, bytes: impl AsRef<[u8]>) {
        assert!(
            self.fs
                .write_file(&self.abs(rel), bytes.as_ref(), Some(next_fake_mtime()))
        );
    }
    pub fn write_at(&self, rel: &str, bytes: impl AsRef<[u8]>, mtime_ms: i64) {
        assert!(
            self.fs
                .write_file(&self.abs(rel), bytes.as_ref(), Some(mtime_ms))
        );
    }
    /// Touches a file behind the vault's back (a new modification time).
    pub fn touch(&self, rel: &str) {
        assert!(self.fs.set_mtime(&self.abs(rel), next_fake_mtime()));
    }
    pub fn read(&self, rel: &str) -> Vec<u8> {
        self.fs.file(&self.abs(rel)).unwrap_or_default()
    }
    pub fn read_str(&self, rel: &str) -> String {
        String::from_utf8_lossy(&self.read(rel)).into_owned()
    }
    pub fn exists_behind(&self, rel: &str) -> bool {
        self.fs.metadata(&self.abs(rel)).is_some()
    }
    pub fn remove_behind(&self, rel: &str) -> bool {
        let abs = self.abs(rel);
        match self.fs.metadata(&abs) {
            Some(m) if m.is_dir() && !m.is_symlink => self.fs.remove_dir_all(&abs),
            Some(_) => self.fs.remove_file(&abs),
            None => false,
        }
    }
    /// rename(2) like another program would (keeps the modification time).
    pub fn rename_behind(&self, from: &str, to: &str) -> bool {
        let target = self.abs(to);
        self.fs.mkdir_p(&brulion_vault::util::parent_dir(&target))
            && self.fs.rename(&self.abs(from), &target)
    }
    /// Every file under the root (ignored ones too) relative to it, sorted.
    pub fn disk_files(&self) -> Vec<String> {
        self.fs.files_below(&self.root())
    }

    fn make(&self, with_history: bool) -> Vault {
        let state = if with_history {
            self.state()
        } else {
            String::new()
        };
        let mut vault = Vault::new(
            &self.root(),
            &state,
            Arc::new(self.fs.clone()),
            self.clock.clone(),
        );
        if let Some(probe) = &self.storage_probe {
            let probe = probe.clone();
            vault.set_storage_probe(Box::new(move |p| probe(p)));
        }
        vault.set_follows_outside_links(self.follow_outside_links);
        // The watcher: the file system's own (its events delivered by `settle()`).
        let fs = self.fs.clone();
        let handle = self.watch_handle.clone();
        vault.set_watcher_factory(Box::new(move || {
            let watcher = fs.watcher();
            *handle.lock().unwrap() = Some(watcher.handle());
            Box::new(watcher)
        }));
        vault
    }

    /// Creates and opens the vault (with History).
    pub fn open(&mut self) -> bool {
        self.open_with(true)
    }

    pub fn open_with(&mut self, with_history: bool) -> bool {
        self.vault = None;
        let mut vault = self.make(with_history);
        if let Err(error) = vault.open() {
            eprintln!("open failed: {error}");
            return false;
        }
        vault.take_events();
        self.events.clear();
        self.vault = Some(vault);
        true
    }

    pub fn v(&mut self) -> &mut Vault {
        self.vault.as_mut().expect("an open vault")
    }

    /// Takes the vault's new events into `events`.
    pub fn pump(&mut self) {
        if let Some(v) = self.vault.as_mut() {
            let new = v.take_events();
            self.events.extend(new);
        }
    }

    /// Every change reported since open(), in order.
    pub fn collected(&mut self) -> Vec<VaultChange> {
        self.pump();
        self.events
            .iter()
            .filter_map(|e| match e {
                VaultEvent::Changed { changes, .. } => Some(changes.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    pub fn changes(&mut self) -> Vec<String> {
        short_changes(&self.collected())
    }

    /// How many `changed()` reports there were since open().
    pub fn reports(&mut self) -> usize {
        self.pump();
        self.events
            .iter()
            .filter(|e| matches!(e, VaultEvent::Changed { .. }))
            .count()
    }

    pub fn config_changed_count(&mut self) -> usize {
        self.pump();
        self.events
            .iter()
            .filter(|e| matches!(e, VaultEvent::ConfigChanged))
            .count()
    }

    pub fn clear(&mut self) {
        self.pump();
        self.events.clear();
    }

    pub fn files(&mut self) -> Vec<String> {
        stat_paths(&self.v().files())
    }
    pub fn folders(&mut self) -> Vec<String> {
        stat_paths(&self.v().folders())
    }
    pub fn text(&mut self, path: &str) -> String {
        self.v().read_text(path).unwrap_or_default()
    }

    /// Contents of the snapshots of `path`, newest first.
    pub fn history_contents(&mut self, path: &str) -> Vec<String> {
        let h = self.v().history().expect("history").clone();
        h.list(path)
            .iter()
            .map(|e| h.read(&e.id).unwrap_or_default())
            .collect()
    }
    pub fn history_reasons(&mut self, path: &str) -> Vec<String> {
        let h = self.v().history().expect("history").clone();
        h.list(path).iter().map(|e| e.reason.clone()).collect()
    }

    /// Stamps on the file system: coarse ones, as FAT.
    pub fn coarse(&self) {
        self.fs.set_stamps(Stamps::Coarse);
    }
}

impl Fixture {
    /// The host's timers: fires the batch timer when the vault started it since the last call
    /// (QTRY_* waits for the event loop in the C++ tests). True when it fired.
    pub fn fire_batch(&mut self) -> bool {
        self.pump();
        let mut armed = false;
        for e in &self.events {
            match e {
                VaultEvent::StartTimer {
                    timer: brulion_vault::Timer::Batch,
                    ..
                } => armed = true,
                VaultEvent::StopTimer {
                    timer: brulion_vault::Timer::Batch,
                } => armed = false,
                _ => {}
            }
        }
        // (Only timer events since the last firing count: drop them.)
        self.events.retain(|e| {
            !matches!(
                e,
                VaultEvent::StartTimer { .. } | VaultEvent::StopTimer { .. }
            )
        });
        if armed {
            self.v().on_timer(brulion_vault::Timer::Batch);
            self.pump();
        }
        armed
    }
}

/// Watching with a [`brulion_vault::MemWatcher`]: the vault's watcher watches the file system in
/// memory, and [`Fixture::deliver`] hands its events to the vault as the event loop would.
pub struct MemWatching {
    slot: Arc<std::sync::Mutex<Option<brulion_vault::MemWatchHandle>>>,
}

impl Fixture {
    /// Makes the vault's watcher a [`brulion_vault::MemWatcher`] (call before `start_watching()`;
    /// kept across `open()` only when called again).
    pub fn use_mem_watcher(&mut self) -> MemWatching {
        let slot: Arc<std::sync::Mutex<Option<brulion_vault::MemWatchHandle>>> = Arc::default();
        let fs = self.fs.clone();
        let inner = slot.clone();
        self.v().set_watcher_factory(Box::new(move || {
            let watcher = fs.watcher();
            *inner.lock().unwrap() = Some(watcher.handle());
            Box::new(watcher)
        }));
        MemWatching { slot }
    }

    /// The watcher's events since the last call, handed to the vault, then the batch timer fired
    /// (QTRY_* in the C++ tests). True when a batch ran.
    pub fn deliver_to(&mut self, watching: &MemWatching) -> bool {
        let handle = watching.slot.lock().unwrap().clone();
        if let Some(handle) = handle {
            for (path, is_dir) in handle.take_events() {
                self.v().on_watcher_event(&path, is_dir);
            }
        }
        self.fire_batch()
    }
}
