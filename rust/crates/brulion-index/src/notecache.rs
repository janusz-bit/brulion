//! Following a [`VaultIndex`] across its versions (`notecache.h`): [`IndexFollower`] tells a
//! consumer what to compute again since it last looked, [`NoteCache`] keeps a computation's value
//! per note and computes only the notes a change names — what the query cache and the reminders'
//! calendar and notification caches are built on.

use std::collections::BTreeMap;

use brulion_markdown::ParsedNote;

use crate::vaultindex::{SharedPath, VaultIndex};

/// Fills an empty map with every note's value worth keeping (`NoteCache::Fill`).
pub type Fill<'a, V> = dyn FnMut(&mut BTreeMap<SharedPath, V>) + 'a;

/// What a follower has to compute again.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NoteCacheSync {
    /// Everything: the first time, another index or key, a change log that does not reach back,
    /// or names changed for a consumer that depends on them.
    pub full: bool,
    /// Otherwise the notes to compute again (sorted; removed notes among them).
    pub changed: Vec<SharedPath>,
}

impl NoteCacheSync {
    pub fn any(&self) -> bool {
        self.full || !self.changed.is_empty()
    }
}

/// Keeps a consumer in step with a [`VaultIndex`] (see `notecache.h`).
#[derive(Debug, Clone, Default)]
pub struct IndexFollower {
    serial: u64,
    version: Option<i64>,
    key: String,
}

impl IndexFollower {
    pub fn follow(
        &mut self,
        index: &VaultIndex,
        key: &str,
        depends_on_names: bool,
    ) -> NoteCacheSync {
        let mut sync = NoteCacheSync::default();
        match self.version {
            Some(v) if self.serial == index.serial() && self.key == key => {
                if v != index.version() {
                    let changes = index.changes_since(v);
                    if !changes.complete || (depends_on_names && changes.names) {
                        sync.full = true;
                    } else {
                        sync.changed = changes.notes;
                    }
                }
            }
            _ => sync.full = true,
        }
        self.serial = index.serial();
        self.version = Some(index.version());
        self.key = key.to_owned();
        sync
    }

    /// Forgets the index: the next [`Self::follow`] is a full sync.
    pub fn reset(&mut self) {
        *self = IndexFollower::default();
    }
}

/// Per-note values of a computation over the index, kept only for the notes whose value is worth
/// keeping (see `notecache.h`). The values are by path in UTF-8 byte order (the C++'s `std::map`
/// orders by UTF-16 units; they differ only between U+E000…U+FFFF and astral characters).
#[derive(Debug, Clone)]
pub struct NoteCache<V> {
    follower: IndexFollower,
    values: BTreeMap<SharedPath, V>,
}

impl<V> Default for NoteCache<V> {
    fn default() -> Self {
        NoteCache {
            follower: IndexFollower::default(),
            values: BTreeMap::new(),
        }
    }
}

impl<V> NoteCache<V> {
    /// Brings the values up to date: `compute` runs for every note after a full sync (or `fill`
    /// fills them at once), else for the notes changed since (removed ones dropped).
    pub fn sync(
        &mut self,
        index: &VaultIndex,
        key: &str,
        depends_on_names: bool,
        compute: &mut dyn FnMut(&str, &ParsedNote) -> V,
        keep: &dyn Fn(&V) -> bool,
        fill: Option<&mut Fill<'_, V>>,
    ) -> NoteCacheSync {
        let s = self.follower.follow(index, key, depends_on_names);
        if s.full {
            self.values.clear();
            match fill {
                Some(fill) => fill(&mut self.values),
                None => {
                    let paths = index.paths();
                    for p in paths.iter() {
                        if let Some(note) = index.note(p) {
                            let v = compute(p, note);
                            if keep(&v) {
                                self.values.insert(p.clone(), v);
                            }
                        }
                    }
                }
            }
            return s;
        }
        for p in &s.changed {
            if let Some(note) = index.note(p) {
                let v = compute(p, note);
                if keep(&v) {
                    self.values.insert(p.clone(), v);
                    continue;
                }
            }
            self.values.remove(p);
        }
        s
    }

    /// The kept values by path.
    pub fn values(&self) -> &BTreeMap<SharedPath, V> {
        &self.values
    }

    /// Forgets everything (the next sync is full).
    pub fn clear(&mut self) {
        *self = NoteCache::default();
    }
}
