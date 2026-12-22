//! LocalStore — a small persistent JSON key/value store kept on this device, never synced,
//! never inside the vault: trash metadata, sync bookkeeping, UI state, caches
//! (`vault/localstore.h`, `localstore.cpp`).
//!
//! ```text
//! let mut store = LocalStore::new(fs, &format!("{app_data}/store.json")); // loads now; "" = in memory
//! store.set("sync/etag/Notatka.md", Value::from("\"abc\""));          // Undefined removes the key
//! store.get(key), contains(key), remove(key), remove_prefix(prefix), clear()
//! store.keys(prefix) (sorted), values(prefix) → Object {key: value}
//! store.flush()                                                     // write now (also on drop)
//! ```
//!
//! Changes are kept in memory and written after [`LocalStore::flush_delay`] ms (debounced: one
//! save per burst of changes) atomically, so the file is always the old or the new version. The
//! timer is the host's (R7): while a save is scheduled, [`LocalStore::flush_due`] gives the delay;
//! the host then calls [`LocalStore::on_flush_timer`]. A delay of 0 writes at every change.
//! Nothing writes the pending changes but these calls, [`LocalStore::flush`] and `Drop` — which a
//! process that is ended never runs: the app's shell (`brulion-app-shell`'s `device_store.rs`)
//! therefore flushes its notebook's store at the end of every request that changed it.
//!
//! Robust against concurrent writers of the same file (a second app instance): before saving,
//! the store reads the file again and, when somebody else changed it, applies only its own pending
//! changes on top of that version. A file that is not a JSON object is kept as `<file>.corrupt`
//! and the store starts empty. The file is written as Qt's compact `QJsonDocument` (R8).
//!
//! # Where it matches Qt on purpose
//!
//! * Keys are kept and listed in `QString`'s order (UTF-16 code units, `QMap`'s); values compare
//!   with `QJsonValue`'s `==` (an unchanged value is no change).
//! * A file that cannot be opened or read is no corrupt file: the call fails and is tried later.
//!
//! # Differences
//!
//! * The C++'s `saveFailed` signal is [`LocalStore::take_save_failures`].
//! * A key holding a lone surrogate (only `\ud800` escapes in the file can make one) is read as
//!   U+FFFD and written so.
//! * The file path is taken as given (`QDir::cleanPath`ed), not made absolute against the working
//!   folder.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use brulion_qtjson::{JsonFormat, JsonString, Object, Value, value_eq};

use crate::fs::VaultFs;
use crate::types::qstring_cmp;
use crate::util;

/// A key in `QString`'s order.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key(String);

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        qstring_cmp(&self.0, &other.0)
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

type Map = BTreeMap<Key, Value>;

/// Changes of a store not on the disk yet, taken out of it ([`LocalStore::take_pending`]) to be
/// kept on by another store of the same file ([`LocalStore::adopt_pending`]): the notebook is
/// loaded again, or closed, while its saves fail.
#[derive(Debug, Clone, Default)]
pub struct PendingChanges {
    cleared: bool,
    changes: HashMap<String, Option<Value>>,
}

impl PendingChanges {
    pub fn is_empty(&self) -> bool {
        !self.cleared && self.changes.is_empty()
    }
}

/// Whether one key of a store was a change not written yet, and which
/// ([`LocalStore::key_snapshot`]), for [`LocalStore::restore_key`] to take back the changes made
/// to it since.
#[derive(Debug, Clone)]
pub struct KeySnapshot {
    key: String,
    pending: Option<Option<Value>>,
}

/// The store (see the module documentation). Lives on its owner's thread.
pub struct LocalStore {
    fs: Arc<dyn VaultFs>,
    path: String,
    data: Map,
    /// Changes not yet written: key → new value, `None` for removed keys.
    pending: HashMap<String, Option<Value>>,
    /// clear() pending: the file's keys are dropped on save.
    cleared: bool,
    /// The file's content as last read or written by this store.
    last_bytes: Vec<u8>,
    flush_delay: i32,
    /// A debounced save is scheduled.
    scheduled: bool,
    error: String,
    failures: Vec<String>,
    warnings: Vec<String>,
}

impl std::fmt::Debug for LocalStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl LocalStore {
    /// Default debounce delay of saves, in milliseconds.
    pub const DEFAULT_FLUSH_DELAY: i32 = 500;

    /// Opens (loads) the store at `file_path`; an empty path gives a store in memory.
    pub fn new(fs: Arc<dyn VaultFs>, file_path: &str) -> Self {
        let mut store = Self {
            fs,
            path: if file_path.is_empty() {
                String::new()
            } else {
                brulion_qt::clean_path(file_path)
            },
            data: Map::new(),
            pending: HashMap::new(),
            cleared: false,
            last_bytes: Vec::new(),
            flush_delay: Self::DEFAULT_FLUSH_DELAY,
            scheduled: false,
            error: String::new(),
            failures: Vec::new(),
            warnings: Vec::new(),
        };
        store.reload();
        store
    }

    pub fn file_path(&self) -> &str {
        &self.path
    }

    /// False for stores in memory (empty file path).
    pub fn is_persistent(&self) -> bool {
        !self.path.is_empty()
    }

    /// Value of `key`, undefined when there is none.
    pub fn get(&self, key: &str) -> Value {
        self.get_or(key, Value::Undefined)
    }

    /// Value of `key`, or `default` when there is none.
    pub fn get_or(&self, key: &str, default: Value) -> Value {
        self.data
            .get(&Key(key.to_string()))
            .cloned()
            .unwrap_or(default)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.data.contains_key(&Key(key.to_string()))
    }

    /// Stores `value` under `key`; an undefined value removes the key.
    pub fn set(&mut self, key: &str, value: Value) {
        if value.is_undefined() {
            self.remove(key);
            return;
        }
        let k = Key(key.to_string());
        if self.data.get(&k).is_some_and(|old| value_eq(old, &value)) {
            return;
        }
        self.data.insert(k, value.clone());
        self.touch(key, Some(value));
    }

    /// Removes `key`; whether it existed.
    pub fn remove(&mut self, key: &str) -> bool {
        if self.data.remove(&Key(key.to_string())).is_none() {
            return false;
        }
        self.touch(key, None);
        true
    }

    /// Removes every key starting with `prefix`; how many.
    pub fn remove_prefix(&mut self, prefix: &str) -> usize {
        let doomed = self.keys(prefix);
        for key in &doomed {
            self.remove(key);
        }
        doomed.len()
    }

    /// Removes every key.
    pub fn clear(&mut self) {
        if self.data.is_empty() && self.pending.is_empty() && self.last_bytes.is_empty() {
            return;
        }
        self.data.clear();
        self.pending.clear();
        self.cleared = true;
        self.schedule_flush();
    }

    fn with_prefix<'a>(
        &'a self,
        prefix: &'a str,
    ) -> impl Iterator<Item = (&'a Key, &'a Value)> + 'a {
        self.data
            .range(Key(prefix.to_string())..)
            .take_while(move |(k, _)| k.0.starts_with(prefix))
    }

    /// Keys starting with `prefix`, sorted.
    pub fn keys(&self, prefix: &str) -> Vec<String> {
        self.with_prefix(prefix).map(|(k, _)| k.0.clone()).collect()
    }

    /// Keys starting with `prefix` with their values.
    pub fn values(&self, prefix: &str) -> Object {
        let mut out = Object::new();
        for (k, v) in self.with_prefix(prefix) {
            out.insert(k.0.as_str(), v.clone());
        }
        out
    }

    pub fn size(&self) -> usize {
        self.data.len()
    }

    pub fn has_pending_changes(&self) -> bool {
        self.cleared || !self.pending.is_empty()
    }

    /// Whether `key` is a change not written yet now, for [`Self::restore_key`].
    pub fn key_snapshot(&self, key: &str) -> KeySnapshot {
        KeySnapshot {
            key: key.to_owned(),
            pending: self.pending.get(key).cloned(),
        }
    }

    /// Takes back the changes made to a key since `snapshot`: its pending change is again what it
    /// was then (none, or the older one), and its value is what the file last read or written
    /// (`last_bytes`, which may hold what another process saved meanwhile) says with the pending
    /// changes on top — never a value remembered from before, which a later save would write
    /// over the other process's.
    pub fn restore_key(&mut self, snapshot: KeySnapshot) {
        let KeySnapshot { key, pending } = snapshot;
        match pending {
            Some(change) => {
                self.pending.insert(key.clone(), change);
            }
            None => {
                self.pending.remove(&key);
            }
        }
        let value = match self.pending.get(&key) {
            Some(change) => change.clone(),
            None if self.cleared => None,
            None => match brulion_qtjson::parse(&self.last_bytes) {
                Ok(Value::Object(object)) => object.get(&key).cloned(),
                _ => None,
            },
        };
        match value {
            Some(value) => {
                self.data.insert(Key(key), value);
            }
            None => {
                self.data.remove(&Key(key));
            }
        }
    }

    /// Takes the changes not written yet out of this store: they are no longer saved by it (nor
    /// when it is dropped), its values stay as they are.
    pub fn take_pending(&mut self) -> PendingChanges {
        self.scheduled = false;
        PendingChanges {
            cleared: std::mem::take(&mut self.cleared),
            changes: std::mem::take(&mut self.pending),
        }
    }

    /// Applies `pending` (taken from another store of this file) on top of this store's values,
    /// as changes not written yet — removals and a `clear()` included.
    pub fn adopt_pending(&mut self, pending: PendingChanges) {
        if pending.is_empty() {
            return;
        }
        if pending.cleared {
            self.data.clear();
            self.pending.clear();
            self.cleared = true;
        }
        for (key, value) in pending.changes {
            match &value {
                Some(v) => {
                    self.data.insert(Key(key.clone()), v.clone());
                }
                None => {
                    self.data.remove(&Key(key.clone()));
                }
            }
            self.pending.insert(key, value);
        }
        self.schedule_flush();
    }

    /// Debounce delay for saves in ms; 0 writes at every change.
    pub fn set_flush_delay(&mut self, ms: i32) {
        self.flush_delay = ms.max(0);
    }

    pub fn flush_delay(&self) -> i32 {
        self.flush_delay
    }

    /// Description of the last error.
    pub fn error_string(&self) -> String {
        self.error.clone()
    }

    /// The delay after which the host is to call [`Self::on_flush_timer`], while a debounced save
    /// is scheduled.
    pub fn flush_due(&self) -> Option<i32> {
        self.scheduled.then_some(self.flush_delay)
    }

    /// The debounce timer fired: the save (a failure goes to [`Self::take_save_failures`]).
    pub fn on_flush_timer(&mut self) {
        self.flush();
    }

    /// The failed saves since the last call (the C++'s `saveFailed`): their messages.
    pub fn take_save_failures(&mut self) -> Vec<String> {
        std::mem::take(&mut self.failures)
    }

    /// The warnings since the last call (a file that is not JSON, moved aside: the C++ logs them).
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    /// Writes pending changes now (merging concurrent changes made to the file by others). False
    /// (the changes kept pending) when the file cannot be written.
    pub fn flush(&mut self) -> bool {
        self.scheduled = false;
        if !self.has_pending_changes() {
            return true;
        }
        if self.path.is_empty() {
            self.pending.clear();
            self.cleared = false;
            return true;
        }
        // The file as we last read or wrote it (the common case) needs no parsing: `data`
        // already is its content with our changes applied.
        let known = self.last_bytes.clone();
        let Some((disk, raw)) = self.read_file(Some(&known)) else {
            self.failures.push(self.error.clone());
            return false;
        };
        // Somebody else saved the file since we last looked: keep their keys, ours on top.
        if !raw.is_empty() && raw != self.last_bytes {
            self.data = self.with_pending_applied(disk);
            self.last_bytes = raw;
        }
        // In `QString`'s order already (the map's): taken as it is, without a search per key.
        let object = Object::from_members(
            self.data
                .iter()
                .map(|(k, v)| (JsonString::from(k.0.as_str()), v.clone()))
                .collect(),
        );
        let bytes =
            brulion_qtjson::to_json(&Value::Object(object), JsonFormat::Compact).into_bytes();
        let saved = if self.fs.create_dir_all(&util::parent_dir(&self.path)) {
            util::save_atomically(&*self.fs, &self.path, &bytes)
        } else {
            Err(String::new())
        };
        if let Err(error) = saved {
            self.error = format!("Cannot save {}: {error}", self.path);
            self.failures.push(self.error.clone());
            return false;
        }
        self.last_bytes = bytes;
        self.pending.clear();
        self.cleared = false;
        true
    }

    /// Reads the file again; pending changes of this store are applied on top of its content.
    pub fn reload(&mut self) -> bool {
        let known = self.last_bytes.clone();
        let Some((disk, raw)) = self.read_file(Some(&known)) else {
            return false;
        };
        if !raw.is_empty() && raw == self.last_bytes {
            return true;
        }
        self.last_bytes = raw;
        self.data = self.with_pending_applied(disk);
        true
    }

    /// The file's keys and bytes; `None` (the error set) when it cannot be read. When the bytes
    /// equal `known` (content this store parsed or wrote before) the keys are left out.
    fn read_file(&mut self, known: Option<&[u8]>) -> Option<(Map, Vec<u8>)> {
        let mut out = Map::new();
        if self.path.is_empty() || !self.fs.metadata(&self.path).is_some_and(|m| m.exists()) {
            return Some((out, Vec::new()));
        }
        let raw = match self.fs.read(&self.path, u64::MAX) {
            Ok(bytes) => bytes.unwrap_or_default(),
            Err(error) => {
                // A failed open or read is no corrupt file (that would be moved aside).
                self.error = format!("Cannot read {}: {error}", self.path);
                return None;
            }
        };
        if known.is_some_and(|known| !raw.is_empty() && raw == known) {
            return Some((out, raw));
        }
        let object = match brulion_qtjson::parse(&raw) {
            Ok(Value::Object(object)) => object,
            parsed => {
                let why = match parsed {
                    Err(e) => e.error_string().to_string(),
                    Ok(_) => "no error occurred".to_string(),
                };
                self.warnings.push(format!(
                    "LocalStore: {} is not a JSON object ( {why} ); starting empty",
                    self.path
                ));
                self.keep_corrupt_copy();
                return Some((out, Vec::new()));
            }
        };
        for (k, v) in object.iter() {
            out.insert(Key(k.as_str().to_string()), v.clone());
        }
        Some((out, raw))
    }

    fn keep_corrupt_copy(&mut self) {
        let copy = format!("{}.corrupt", self.path);
        self.fs.remove_file(&copy);
        if !self.fs.rename(&self.path, &copy) {
            self.warnings.push(format!(
                "LocalStore: cannot move the unreadable file aside: {}",
                self.path
            ));
        }
    }

    fn with_pending_applied(&self, disk: Map) -> Map {
        let mut out = if self.cleared { Map::new() } else { disk };
        for (key, value) in &self.pending {
            match value {
                Some(v) => {
                    out.insert(Key(key.clone()), v.clone());
                }
                None => {
                    out.remove(&Key(key.clone()));
                }
            }
        }
        out
    }

    fn touch(&mut self, key: &str, value: Option<Value>) {
        self.pending.insert(key.to_string(), value);
        self.schedule_flush();
    }

    fn schedule_flush(&mut self) {
        if self.flush_delay <= 0 {
            self.flush();
        } else {
            self.scheduled = true;
        }
    }
}

impl Drop for LocalStore {
    /// Writes pending changes.
    fn drop(&mut self) {
        self.flush();
    }
}
