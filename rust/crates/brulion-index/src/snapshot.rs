//! Snapshots of a [`VaultIndex`] for the index cache (`indexcache.h`'s `Snapshot` and
//! `SnapshotTaker`): an immutable copy sharing the index's note records (`Arc`) and the full-text
//! index's posting lists, taken in steps on the index's thread, then encoded by
//! [`crate::indexcache::Writer`] on any thread.

use std::sync::Arc;

use crate::indexcache::{FileStat, Identity, SearchSection, SnapshotData, SnapshotNote};
use crate::search::{SearchEncoder, SearchEncoderState, SearchSnapshot};
use crate::vaultindex::{SharedPath, VaultIndex};

/// The size and modification time of a file as the vault knows them (`Vault::stat()`). `Send`
/// and `Sync`: a [`SnapshotTaker`] waits between its steps inside whatever owns the index, and
/// the app's shell moves between threads.
pub type StatFn<'a> = dyn Fn(&str) -> Option<FileStat> + Send + Sync + 'a;

/// A snapshot of the full-text index as the cache's search section.
#[derive(Debug)]
pub struct SearchSnapshotSection(pub SearchSnapshot);

impl SearchSection for SearchSnapshotSection {
    fn encode_step(
        &self,
        state: &mut Option<Box<dyn std::any::Any + Send>>,
        body: &mut Vec<u8>,
        out_of_time: &mut dyn FnMut() -> bool,
    ) -> bool {
        let resumed = state
            .take()
            .and_then(|s| s.downcast::<SearchEncoderState>().ok())
            .map(|s| *s)
            .unwrap_or_default();
        let mut encoder = SearchEncoder::resume(&self.0, resumed);
        let done = encoder.step(body, out_of_time);
        if !done {
            *state = Some(Box::new(encoder.into_state()));
        }
        done
    }
}

/// [`SnapshotTaker::step`]'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakerState {
    /// Call `step` again.
    More,
    /// [`SnapshotTaker::take`] it.
    Done,
    /// The index (or its full-text index) changed between two steps: start again later.
    Aborted,
}

/// Takes a snapshot in steps on the index's thread (the copying is cheap but proportional to the
/// notes).
pub struct SnapshotTaker<'a> {
    stat: Box<StatFn<'a>>,
    identity: Identity,
    started: bool,
    done: bool,
    version: i64,
    serial: u64,
    search_revision: u64,
    with_search: bool,
    search_complete: bool,
    paths: Arc<Vec<SharedPath>>,
    next: usize,
    notes: Vec<SnapshotNote>,
    search: Option<SearchSnapshot>,
}

impl std::fmt::Debug for SnapshotTaker<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SnapshotTaker")
            .field("next", &self.next)
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl<'a> SnapshotTaker<'a> {
    pub fn new(identity: Identity, stat: Box<StatFn<'a>>) -> Self {
        SnapshotTaker {
            stat,
            identity,
            started: false,
            done: false,
            version: 0,
            serial: 0,
            search_revision: 0,
            with_search: false,
            search_complete: false,
            paths: Arc::new(Vec::new()),
            next: 0,
            notes: Vec::new(),
            search: None,
        }
    }

    /// Copies until `out_of_time()` (at least one note); `index` must be the same each step.
    pub fn step(
        &mut self,
        index: &VaultIndex,
        out_of_time: &mut dyn FnMut() -> bool,
    ) -> TakerState {
        if self.done {
            return TakerState::Done;
        }
        if !self.started {
            self.started = true;
            self.version = index.version();
            self.serial = index.serial();
            self.search_revision = index.search_index().revision();
            self.with_search = !index.search_built_elsewhere();
            self.search_complete = index.search_complete();
            self.paths = index.paths();
            self.notes.reserve(self.paths.len());
        } else if index.serial() != self.serial
            || index.version() != self.version
            || (self.with_search && index.search_index().revision() != self.search_revision)
        {
            return TakerState::Aborted;
        }
        while self.next < self.paths.len() {
            let path = self.paths[self.next].clone();
            self.next += 1;
            let entry = index.shared_entry(&path);
            self.notes.push(SnapshotNote {
                path: path.to_string(),
                content: entry.as_ref().map(|e| e.content.clone()),
                note: entry.as_ref().map(|e| e.note.clone()),
                stat: (self.stat)(&path),
                content_key: entry.as_ref().map_or(0, |e| e.content_key),
            });
            if out_of_time() {
                return TakerState::More;
            }
        }
        if self.with_search && self.search.is_none() {
            self.search = Some(index.search_index().snapshot());
        }
        self.done = true;
        TakerState::Done
    }

    /// The snapshot, once [`Self::step`] said Done.
    pub fn take(&mut self) -> Option<Arc<SnapshotData>> {
        if !self.done {
            return None;
        }
        let search: Option<Arc<dyn SearchSection>> = self
            .search
            .take()
            .map(|s| Arc::new(SearchSnapshotSection(s)) as Arc<dyn SearchSection>);
        Some(Arc::new(SnapshotData {
            identity: self.identity.clone(),
            notes: std::mem::take(&mut self.notes),
            search_complete: self.search_complete,
            search,
        }))
    }
}

/// `Snapshot::take`: the whole snapshot at once.
pub fn take_snapshot(
    index: &VaultIndex,
    identity: Identity,
    stat: &StatFn<'_>,
) -> Arc<SnapshotData> {
    let mut taker = SnapshotTaker::new(identity, Box::new(|p: &str| stat(p)));
    while taker.step(index, &mut || false) == TakerState::More {}
    taker.take().expect("done")
}

/// `indexcache::encode(index, identity, stat)`: a snapshot encoded at once (tests, the CLI).
pub fn encode_index(index: &VaultIndex, identity: Identity, stat: &StatFn<'_>) -> Vec<u8> {
    crate::indexcache::encode(take_snapshot(index, identity, stat))
}
