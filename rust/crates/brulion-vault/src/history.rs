//! History — the device-local version history of vault files, never synced, never in the vault
//! (`vault/history.h`, `history.cpp`).
//!
//! ```text
//! let history = History::new(fs, clock, &format!("{app_data}/history"));
//! history.snapshot("Notatka.md", previous_content, "user");   // reason: a ChangeSource name
//! history.snapshot_bytes(path, file_bytes, "sync");             // exact bytes (any encoding)
//! history.list("Notatka.md")   → [HistoryEntry { id, time_ms, size, reason }], newest first
//! history.read(id) / read_bytes(id), rename(from, to), remove(path), paths()
//! history.prune(50, 90, 5)
//! ```
//!
//! Policy (ported from Brulion v1):
//!
//! * identical consecutive content is stored once;
//! * at most one snapshot per path per `throttle_seconds` (5 min) for ordinary reasons ("user",
//!   "system", …); "sync", "import", "external" and "replace" snapshots are always kept, and so is
//!   the first ordinary snapshot after one of them;
//! * every snapshot applies the retention rules (50 per path, 90 days, but always the 5 newest);
//!   [`History::prune`] applies them to every path and removes orphaned content.
//!
//! Snapshots are kept in the order they were taken, so a clock set back neither reorders them nor
//! makes pruning drop the newest ones.
//!
//! On disk (R8: byte for byte as the C++ writes it): `<dir>/index/<sha1(path)>.json`
//! (`{"entries":[{"hash","id","reason","size","time"}…],"path"}`, compact, oldest first) and the
//! content of each snapshot in `<dir>/objects/<id>.txt` — the file's bytes as they were. Content
//! is written before the index, so an interrupted snapshot leaves at most an orphan that
//! [`History::prune`] removes. Index files are read again on every call, so two `History` objects
//! on one folder never act on stale data — but a throttled snapshot is decided without reading
//! the index while the index file keeps the stamp (fine modification time and size) this object
//! left it at.
//!
//! Thread-safe: every method takes `&self` and holds an internal mutex (the vault snapshots on its
//! writing thread while the app lists or restores versions on its own).
//!
//! # Where it matches Qt on purpose
//!
//! * Ids are `QString::number(time, 36)`, "-", a process-wide counter and a random number, each
//!   four base-36 digits; a snapshot id is checked with PCRE's `^[0-9a-z]{1,13}-[0-9a-z]{8}$`,
//!   whose `$` also matches before a final "\n" (so "…\n" passes, as in the C++).
//! * The folders are listed as `QDirIterator` with a name filter and `QDir::Files` lists them: no
//!   hidden names, the suffix in any letter case, links to files included.
//! * An index entry whose id, time, size, reason or hash is malformed is skipped, the rest kept.
//!
//! # Differences
//!
//! * The random part of an id comes from `rand`'s thread generator, not
//!   `QRandomGenerator::global()`.
//! * Times are ms since the epoch ([`HistoryEntry::time_ms`]); the C++ hands out a local
//!   `QDateTime` of the same instant.
//! * An empty clock is no fallback here: pass [`crate::SystemClock`].
//! * The folder is taken as given (`QDir::cleanPath`ed), not made absolute against the working
//!   folder: the host passes an absolute one.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use brulion_qtjson::{JsonFormat, Object, Value};
use brulion_util::paths;
use sha1::{Digest, Sha1};

use crate::fs::{VaultClock, VaultFs};
use crate::types::sort_paths;
use crate::util;

const MS_PER_DAY: i64 = 24 * 60 * 60 * 1000;
/// Content without an index entry younger than this is left alone by prune (in-flight snapshot).
const ORPHAN_GRACE_MS: i64 = 10 * 60 * 1000;
const ID_SPACE: u32 = 36 * 36 * 36 * 36;

/// Snapshot metadata (without the content).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Opaque, unique; pass to [`History::read`].
    pub id: String,
    /// When the snapshot was taken, ms since the epoch.
    pub time_ms: i64,
    /// Size of the recorded bytes.
    pub size: i64,
    /// ChangeSource name of the change that replaced this content, or e.g. "restore".
    pub reason: String,
}

/// Limits applied whenever a snapshot is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryPolicy {
    /// Minimum time between ordinary snapshots of one path.
    pub throttle_seconds: i32,
    /// Snapshots kept per path.
    pub max_per_path: i32,
    /// Older snapshots are dropped …
    pub max_age_days: i32,
    /// … except for this many newest ones.
    pub keep_at_least: i32,
}

impl Default for HistoryPolicy {
    fn default() -> Self {
        Self {
            throttle_seconds: 300,
            max_per_path: 50,
            max_age_days: 90,
            keep_at_least: 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Stored {
    id: String,
    /// ms since the epoch
    time: i64,
    size: i64,
    reason: String,
    hash: String,
}

struct Index {
    path: String,
    entries: Vec<Stored>,
}

/// An index file's fine modification time and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IndexStamp {
    mtime: i64,
    size: i64,
}

/// The newest snapshot of a path snapshotted in this session, with the stamp of its index file.
struct Newest {
    /// The index file (a SHA-1: not computed again).
    file: String,
    entry: Stored,
    stamp: IndexStamp,
}

struct Inner {
    clock: Arc<dyn VaultClock>,
    policy: HistoryPolicy,
    error: String,
    newest: HashMap<String, Newest>,
}

/// The version history of one vault (see the module documentation).
pub struct History {
    fs: Arc<dyn VaultFs>,
    dir: String,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for History {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("History")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

fn is_always_kept(reason: &str) -> bool {
    matches!(reason, "sync" | "import" | "external" | "replace")
}

/// PCRE's `^[0-9a-z]{1,13}-[0-9a-z]{8}$` (`$` also before a final "\n").
fn is_id(id: &str) -> bool {
    let id = id.strip_suffix('\n').unwrap_or(id);
    let Some((head, tail)) = id.split_once('-') else {
        return false;
    };
    let alnum = |s: &str| {
        s.bytes()
            .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
    };
    (1..=13).contains(&head.len()) && tail.len() == 8 && alnum(head) && alnum(tail)
}

/// The time encoded in a snapshot id (`id.section('-', 0, 0).toLongLong(&ok, 36)`).
fn id_time(id: &str) -> Option<i64> {
    let head = id.split('-').next().unwrap_or("");
    let value = brulion_qt::bytes_to_u64(&brulion_qt::to_latin1(head), 36)?;
    i64::try_from(value).ok()
}

/// `QString::number(n, 36)` of a non-negative number.
fn base36(mut n: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".to_string();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).expect("ASCII")
}

/// `u"%1"_s.arg(n, 4, 36, QChar(u'0'))`.
fn base36_4(n: u32) -> String {
    format!("{:0>4}", base36(u64::from(n)))
}

/// Process-wide, as the C++'s static counter.
static COUNTER: AtomicU32 = AtomicU32::new(0);

/// The files in `dir` a `QDirIterator(dir, {"*<suffix>"}, QDir::Files)` lists: not hidden, the
/// suffix in any letter case, files (links to files too). Absolute paths.
fn list_files(fs: &dyn VaultFs, dir: &str, suffix: &str) -> Vec<String> {
    let Ok(names) = fs.read_dir(dir) else {
        return Vec::new();
    };
    names
        .into_iter()
        .filter(|name| !name.starts_with('.') && name.to_lowercase().ends_with(suffix))
        .map(|name| format!("{dir}/{name}"))
        .filter(|path| fs.metadata(path).is_some_and(|m| m.is_file()))
        .collect()
}

impl History {
    /// The history kept in the folder `dir` (absolute).
    pub fn new(fs: Arc<dyn VaultFs>, clock: Arc<dyn VaultClock>, dir: &str) -> Self {
        Self {
            fs,
            dir: brulion_qt::clean_path(dir),
            inner: Mutex::new(Inner {
                clock,
                policy: HistoryPolicy::default(),
                error: String::new(),
                newest: HashMap::new(),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn dir(&self) -> String {
        self.dir.clone()
    }

    /// The clock of snapshot times and age-based pruning.
    pub fn set_clock(&self, clock: Arc<dyn VaultClock>) {
        self.lock().clock = clock;
    }

    pub fn set_policy(&self, policy: HistoryPolicy) {
        self.lock().policy = policy;
    }

    pub fn policy(&self) -> HistoryPolicy {
        self.lock().policy
    }

    /// Description of the last error.
    pub fn error_string(&self) -> String {
        self.lock().error.clone()
    }

    /// Records `content` as a version of `path`. `reason` is the ChangeSource name of the change
    /// about to replace it, or e.g. "restore". False only on I/O errors (deduplicated or throttled
    /// snapshots give true).
    pub fn snapshot(&self, path: &str, content: &str, reason: &str) -> bool {
        let mut inner = self.lock();
        let now = inner.clock.now_ms();
        self.snapshot_locked(&mut inner, path, content.as_bytes(), reason, now)
    }

    /// Records the raw bytes of a version (what the file held, whatever its encoding).
    pub fn snapshot_bytes(&self, path: &str, bytes: &[u8], reason: &str) -> bool {
        let mut inner = self.lock();
        let now = inner.clock.now_ms();
        self.snapshot_locked(&mut inner, path, bytes, reason, now)
    }

    /// [`Self::snapshot_bytes`] at the given time (ms since the epoch) instead of the clock's.
    pub fn snapshot_bytes_at(&self, path: &str, bytes: &[u8], reason: &str, at_ms: i64) -> bool {
        let mut inner = self.lock();
        self.snapshot_locked(&mut inner, path, bytes, reason, at_ms)
    }

    fn snapshot_locked(
        &self,
        inner: &mut Inner,
        path: &str,
        bytes: &[u8],
        reason: &str,
        time: i64,
    ) -> bool {
        let p = paths::normalize(path);
        if p.is_empty() {
            return fail(inner, "History: empty path".to_string());
        }
        // Throttled by the newest snapshot this session knows, if the index is still as it left
        // it: no reading, no parsing, no hashing.
        if let Some(memo) = inner.newest.get(&p)
            && is_throttled(&inner.policy, &memo.entry, reason, time)
            && self.index_stamp(&memo.file) == Some(memo.stamp)
        {
            return true;
        }
        let index = self.index_file(&p);
        let stamp = self.index_stamp(&index); // before reading it
        let mut entries = self.load(&p);
        let hash = brulion_text::fnv1a64_hex(bytes);
        if let Some(newest) = entries.last()
            && (newest.hash == hash || is_throttled(&inner.policy, newest, reason, time))
        {
            let newest = newest.clone();
            remember_newest(inner, &p, &index, newest, stamp);
            return true;
        }
        let entry = Stored {
            id: self.new_id(time),
            time,
            size: bytes.len() as i64,
            reason: reason.to_string(),
            hash,
        };
        // Content first: an interrupted snapshot leaves only an orphan, never a dangling entry.
        if !self.write_file(inner, &self.object_file(&entry.id), bytes, None) {
            return false;
        }
        let id = entry.id.clone();
        entries.push(entry);
        let policy = inner.policy;
        let kept = retain(
            &entries,
            time,
            policy.max_per_path,
            policy.max_age_days,
            policy.keep_at_least,
        );
        // The stamp of the index file as this save wrote it (from its temporary file, before the
        // rename): another instance's index renamed over it afterwards has another one.
        let mut written = None;
        if !self.save(inner, &p, &kept, Some(&mut written)) {
            self.fs.remove_file(&self.object_file(&id));
            return false;
        }
        self.remove_objects(&entries, &kept);
        if let Some(last) = kept.last() {
            remember_newest(inner, &p, &index, last.clone(), written);
        }
        true
    }

    /// Snapshots of `path`, newest first.
    pub fn list(&self, path: &str) -> Vec<HistoryEntry> {
        let _guard = self.lock();
        self.load(&paths::normalize(path))
            .into_iter()
            .rev()
            .map(|e| HistoryEntry {
                id: e.id,
                time_ms: e.time,
                size: e.size,
                reason: e.reason,
            })
            .collect()
    }

    /// Text of snapshot `id` (UTF-8 decoded, a leading byte order mark dropped); `None` when it
    /// does not exist.
    pub fn read(&self, id: &str) -> Option<String> {
        self.read_bytes(id).map(|bytes| util::decode_utf8(&bytes))
    }

    /// Bytes of snapshot `id` exactly as recorded.
    pub fn read_bytes(&self, id: &str) -> Option<Vec<u8>> {
        if !is_id(id) {
            return None;
        }
        self.fs.read(&self.object_file(id), u64::MAX).ok().flatten()
    }

    /// Paths that have at least one snapshot (also deleted files), sorted.
    pub fn paths(&self) -> Vec<String> {
        let _guard = self.lock();
        let mut out: Vec<String> = list_files(&*self.fs, &format!("{}/index", self.dir), ".json")
            .iter()
            .filter_map(|file| self.load_file(file))
            .filter(|index| !index.entries.is_empty())
            .map(|index| index.path)
            .collect();
        sort_paths(&mut out);
        out
    }

    /// Moves the history of `from` to `to` (merged with history already at `to`).
    pub fn rename(&self, from: &str, to: &str) -> bool {
        let mut inner = self.lock();
        let a = paths::normalize(from);
        let b = paths::normalize(to);
        if a == b || a.is_empty() || b.is_empty() {
            return true;
        }
        let moving = self.load(&a);
        if moving.is_empty() {
            return true;
        }
        let mut merged = self.load(&b);
        merged.extend(moving);
        merged.sort_by_key(|e| e.time); // (stable)
        self.save(&mut inner, &b, &merged, None) && self.save(&mut inner, &a, &[], None)
    }

    /// Takes over the history kept in the folder `from`: another place this device kept the
    /// history of the same vault in. The content of every snapshot is moved here, the entries of
    /// each path are merged with the ones already here in the order of their times, and what was
    /// taken is removed from `from`. Nothing here is replaced. What cannot be moved stays in
    /// `from` for the next call: false then.
    pub fn adopt(&self, from: &str) -> bool {
        let mut inner = self.lock();
        let from = brulion_qt::clean_path(from);
        if from.is_empty() || from == self.dir {
            return true;
        }
        let mut ok = true;
        for file in list_files(&*self.fs, &format!("{from}/index"), ".json") {
            let Some(index) = self.load_file(&file) else {
                // Not an index History wrote: left where it is.
                continue;
            };
            let mut merged = self.load(&index.path);
            let known: HashSet<String> = merged.iter().map(|e| e.id.clone()).collect();
            let mut taken = Vec::new();
            let mut complete = true;
            for entry in index.entries {
                let source = format!("{from}/objects/{}.txt", entry.id);
                if !known.contains(&entry.id) {
                    // (Here already: a call that was interrupted before it wrote the index.)
                    let target = self.object_file(&entry.id);
                    if !self.fs.metadata(&target).is_some_and(|m| m.is_file()) {
                        if self.fs.metadata(&source).is_none() {
                            // Its content is gone: an entry nobody can read is no version.
                            continue;
                        }
                        if !self.take_object(&mut inner, &source, &target) {
                            complete = false;
                            continue;
                        }
                    }
                    merged.push(entry);
                }
                taken.push(source);
            }
            merged.sort_by_key(|e| e.time); // (stable)
            if !self.save(&mut inner, &index.path, &merged, None) {
                ok = false;
                continue;
            }
            for source in taken {
                self.fs.remove_file(&source);
            }
            if complete {
                self.fs.remove_file(&file);
            } else {
                ok = false;
            }
        }
        ok
    }

    /// Moves a snapshot's content from `source` to `target`: renamed when both are on one file
    /// system, else written here (`source` is removed by the caller once the index lists it).
    fn take_object(&self, inner: &mut Inner, source: &str, target: &str) -> bool {
        self.fs.create_dir_all(&util::parent_dir(target));
        if self.fs.rename(source, target) {
            return true;
        }
        match self.fs.read(source, u64::MAX) {
            Ok(Some(bytes)) => self.write_file(inner, target, &bytes, None),
            Ok(None) => fail(inner, format!("Cannot read {source}")),
            Err(error) => fail(inner, format!("Cannot read {source}: {error}")),
        }
    }

    /// Deletes every snapshot of `path`.
    pub fn remove(&self, path: &str) -> bool {
        let mut inner = self.lock();
        let p = paths::normalize(path);
        let entries = self.load(&p);
        if !self.save(&mut inner, &p, &[], None) {
            return false;
        }
        self.remove_objects(&entries, &[]);
        true
    }

    /// Applies the retention rules to every path and removes orphaned content (older than 10
    /// minutes). Returns the number of snapshots removed from indexes.
    pub fn prune(&self, max_per_path: i32, max_age_days: i32, keep_at_least: i32) -> i32 {
        let mut inner = self.lock();
        let time = inner.clock.now_ms();
        let mut removed = 0;
        let mut live = HashSet::new();
        for file in list_files(&*self.fs, &format!("{}/index", self.dir), ".json") {
            let Some(index) = self.load_file(&file) else {
                // Unreadable index: its snapshots become orphans and are removed below.
                self.fs.remove_file(&file);
                continue;
            };
            let mut kept = retain(
                &index.entries,
                time,
                max_per_path,
                max_age_days,
                keep_at_least,
            );
            if kept.len() != index.entries.len() {
                if self.save(&mut inner, &index.path, &kept, None) {
                    self.remove_objects(&index.entries, &kept);
                    removed += (index.entries.len() - kept.len()) as i32;
                } else {
                    kept = index.entries; // the index on disk still lists them all: no orphans
                }
            }
            live.extend(kept.into_iter().map(|e| e.id));
        }
        for file in list_files(&*self.fs, &format!("{}/objects", self.dir), ".txt") {
            let name = file.rsplit('/').next().unwrap_or("");
            let id = name.rfind('.').map_or(name, |dot| &name[..dot]);
            if live.contains(id) {
                continue;
            }
            if let Some(created) = id_time(id)
                && time - created < ORPHAN_GRACE_MS
            {
                continue;
            }
            self.fs.remove_file(&file);
        }
        removed
    }

    /// Removes what interrupted writes of indexes and snapshots left in History's folders (old
    /// enough before `now_ms`); returns how many.
    pub fn remove_leftovers(&self, now_ms: i64) -> i32 {
        let _guard = self.lock();
        let mut removed = 0;
        for folder in [
            format!("{}/index", self.dir),
            format!("{}/objects", self.dir),
        ] {
            // (Hidden: the temporary files' names start with a dot. No subfolders.)
            let Ok(names) = self.fs.read_dir(&folder) else {
                continue;
            };
            for name in names {
                if !name.to_lowercase().starts_with(".brulion-tmp-") {
                    continue;
                }
                if util::remove_leftover_temp(&*self.fs, &format!("{folder}/{name}"), now_ms) {
                    removed += 1;
                }
            }
        }
        removed
    }

    fn index_file(&self, path: &str) -> String {
        let digest = Sha1::digest(path.as_bytes());
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        format!("{}/index/{hex}.json", self.dir)
    }

    fn object_file(&self, id: &str) -> String {
        format!("{}/objects/{id}.txt", self.dir)
    }

    fn index_stamp(&self, file: &str) -> Option<IndexStamp> {
        // The size too: two instances may save within one clock tick of a kernel without
        // fine-grained file times, and every snapshot or removal changes the size of the index.
        let target = self.fs.metadata(file)?.target?;
        Some(IndexStamp {
            mtime: target.fine_mtime?,
            size: target.size,
        })
    }

    fn load_file(&self, file: &str) -> Option<Index> {
        let bytes = self.fs.read(file, u64::MAX).ok()??;
        let doc = brulion_qtjson::parse(&bytes).ok()?;
        let object = doc.as_object()?;
        let path = object.value("path").to_qstring();
        if path.is_empty() {
            return None;
        }
        let mut entries = Vec::new();
        if let Some(array) = object.value("entries").as_array() {
            for v in array {
                let empty = Object::new();
                let e = v.as_object().unwrap_or(&empty);
                let id = e.value("id").to_qstring();
                if !is_id(&id)
                    || !e.value("time").is_double()
                    || !e.value("size").is_double()
                    || !e.value("reason").is_string()
                    || !e.value("hash").is_string()
                {
                    continue; // defensive: skip malformed entries instead of failing the whole index
                }
                entries.push(Stored {
                    id,
                    time: e.value("time").to_integer(),
                    size: e.value("size").to_integer(),
                    reason: e.value("reason").to_qstring(),
                    hash: e.value("hash").to_qstring(),
                });
            }
        }
        Some(Index { path, entries })
    }

    fn load(&self, path: &str) -> Vec<Stored> {
        if path.is_empty() {
            return Vec::new();
        }
        // The stored path guards against hash collisions (and files copied from elsewhere).
        match self.load_file(&self.index_file(path)) {
            Some(index) if index.path == path => index.entries,
            _ => Vec::new(),
        }
    }

    /// The index of `path` written with `entries` (removed when there are none). `written`: the
    /// stamp of the index file as written.
    fn save(
        &self,
        inner: &mut Inner,
        path: &str,
        entries: &[Stored],
        written: Option<&mut Option<IndexStamp>>,
    ) -> bool {
        inner.newest.remove(path);
        let file = self.index_file(path);
        if entries.is_empty() {
            if self.fs.metadata(&file).is_some_and(|m| m.exists()) && !self.fs.remove_file(&file) {
                return fail(inner, format!("Cannot remove {file}"));
            }
            return true;
        }
        let array: Vec<Value> = entries
            .iter()
            .map(|e| {
                let mut o = Object::new();
                o.insert("id", e.id.as_str());
                o.insert("time", e.time);
                o.insert("size", e.size);
                o.insert("reason", e.reason.as_str());
                o.insert("hash", e.hash.as_str());
                Value::Object(o)
            })
            .collect();
        let mut object = Object::new();
        object.insert("path", path);
        object.insert("entries", array);
        let json = brulion_qtjson::to_json(&Value::Object(object), JsonFormat::Compact);
        self.write_file(inner, &file, json.as_bytes(), written)
    }

    fn write_file(
        &self,
        inner: &mut Inner,
        file: &str,
        bytes: &[u8],
        written: Option<&mut Option<IndexStamp>>,
    ) -> bool {
        self.fs.create_dir_all(&util::parent_dir(file)); // (a failure: the save says why)
        let save = util::save_atomically_stamped(&*self.fs, file, bytes, &mut || {}, None, false);
        if !save.ok {
            return fail(inner, format!("Cannot write {file}: {}", save.error));
        }
        if let Some(written) = written {
            *written = save.file_mtime.map(|mtime| IndexStamp {
                mtime,
                size: save.file_size,
            });
        }
        true
    }

    fn remove_objects(&self, all: &[Stored], kept: &[Stored]) {
        let keep: HashSet<&str> = kept.iter().map(|e| e.id.as_str()).collect();
        for e in all {
            if !keep.contains(e.id.as_str()) {
                self.fs.remove_file(&self.object_file(&e.id));
            }
        }
    }

    fn new_id(&self, time: i64) -> String {
        loop {
            let seq = COUNTER.fetch_add(1, Ordering::Relaxed) % ID_SPACE;
            let random = rand::random_range(0..ID_SPACE);
            let id = format!(
                "{}-{}{}",
                base36(time.max(0) as u64),
                base36_4(seq),
                base36_4(random)
            );
            if !self
                .fs
                .metadata(&self.object_file(&id))
                .is_some_and(|m| m.exists())
            {
                return id;
            }
        }
    }
}

fn fail(inner: &mut Inner, message: String) -> bool {
    inner.error = message;
    false
}

fn remember_newest(
    inner: &mut Inner,
    path: &str,
    file: &str,
    entry: Stored,
    stamp: Option<IndexStamp>,
) {
    match stamp {
        Some(stamp) => {
            inner.newest.insert(
                path.to_string(),
                Newest {
                    file: file.to_string(),
                    entry,
                    stamp,
                },
            );
        }
        None => {
            inner.newest.remove(path); // coarse timestamps: always read
        }
    }
}

fn retain(
    entries: &[Stored],
    now: i64,
    max_per_path: i32,
    max_age_days: i32,
    keep_at_least: i32,
) -> Vec<Stored> {
    let max_age_ms = i64::from(max_age_days) * MS_PER_DAY;
    let n = entries.len() as i64;
    entries
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            let rank = n - 1 - *i as i64; // 0 = newest
            rank < i64::from(keep_at_least)
                || (rank < i64::from(max_per_path) && now - e.time <= max_age_ms)
        })
        .map(|(_, e)| e.clone())
        .collect()
}

fn is_throttled(policy: &HistoryPolicy, newest: &Stored, reason: &str, now: i64) -> bool {
    if is_always_kept(reason) || is_always_kept(&newest.reason) {
        return false;
    }
    // A negative age means the clock was set back: do not throttle (it could last for days).
    let age = now - newest.time;
    age >= 0 && age < i64::from(policy.throttle_seconds) * 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert!(is_id("lq9x2k-0000abcd"));
        assert!(is_id("lq9x2k-0000abcd\n"));
        assert!(!is_id("lq9x2k-0000abcd\n\n"));
        assert!(!is_id("LQ-0000abcd"));
        assert!(!is_id("-0000abcd"));
        assert!(!is_id("12345678901234-0000abcd"));
        assert!(!is_id("../index"));
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "z");
        assert_eq!(base36(36), "10");
        assert_eq!(base36_4(5), "0005");
        assert_eq!(id_time("10-xxxx"), Some(36));
        assert_eq!(id_time("Z-x"), Some(35)); // (Qt reads capitals too)
        assert_eq!(id_time("not"), Some(30_701));
        assert_eq!(id_time("a!b"), None);
    }
}
