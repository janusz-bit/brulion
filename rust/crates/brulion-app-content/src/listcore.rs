//! The base of the content models (`workspacemodel.h/.cpp`): a list over the open notebook that
//! refreshes (coalesced, after a delay) whenever the notebook's files or index change, stays
//! unchanged while hidden (`active` false: only marked stale), and publishes its new rows with
//! fine-grained events ([`ListCore::apply_rows`]) so a view keeps its delegates.
//!
//! The C++'s signals of the workspace are the `on_*` calls the host makes ([`WorkspaceList`]); its
//! `QTimer` is state the host drives ([`WorkspaceList::pending_refresh_ms`] /
//! [`WorkspaceList::fire_timer`]).

use std::collections::HashSet;
use std::hash::Hash;
use std::rc::Rc;

use brulion_index::{IndexChanges, VaultIndex};

use crate::events::ModelEvent;
use crate::host::ContentHost;

/// The most moves [`ListCore::apply_rows`] makes before it resets the model instead.
pub const MAX_MOVES: usize = 64;

/// A model's events and the row count it last told.
#[derive(Debug, Default)]
pub struct ListCore {
    events: Vec<ModelEvent>,
    last_count: usize,
}

impl ListCore {
    pub fn events(&self) -> &[ModelEvent] {
        &self.events
    }

    pub fn take_events(&mut self) -> Vec<ModelEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn push(&mut self, event: ModelEvent) {
        self.events.push(event);
    }

    pub fn signal(&mut self, name: &'static str) {
        self.events.push(ModelEvent::Signal(name));
    }

    /// `publishCount()`: `countChanged` when `count` differs from the last one told.
    pub fn publish_count(&mut self, count: usize) {
        if count != self.last_count {
            self.last_count = count;
            self.events.push(ModelEvent::CountChanged);
        }
    }

    /// `beginResetModel(); rows = next; endResetModel();`
    pub fn reset<R>(&mut self, rows: &mut Vec<R>, next: Vec<R>) {
        *rows = next;
        self.events.push(ModelEvent::Reset);
        self.publish_count(rows.len());
    }

    /// Every row of the list changed (`dataChanged(index(0), index(n - 1), roles)`): nothing for
    /// an empty list.
    pub fn changed_all(&mut self, count: usize, roles: crate::events::Roles) {
        if count > 0 {
            self.events.push(ModelEvent::Changed {
                first: 0,
                last: count - 1,
                roles,
            });
        }
    }

    /// Replaces `rows` by `next` with fine-grained events: removals in runs from the end, then
    /// the wanted order walked — kept, moved up or inserted; a changed kept row is a
    /// `dataChanged`. `key(row)` identifies rows (unique in each list), `same(a, b)` says whether
    /// a kept row has the same data. Many moves, or an empty list on either side, reset instead.
    pub fn apply_rows<R, K>(
        &mut self,
        rows: &mut Vec<R>,
        next: Vec<R>,
        key: impl Fn(&R) -> K,
        same: impl Fn(&R, &R) -> bool,
    ) where
        R: Clone,
        K: Hash + Eq,
    {
        if rows.is_empty() || next.is_empty() {
            if rows.is_empty() && next.is_empty() {
                return;
            }
            self.reset(rows, next);
            return;
        }
        let wanted: HashSet<K> = next.iter().map(&key).collect();

        // Removals, in contiguous runs from the end.
        let mut i = rows.len();
        while i > 0 {
            let last = i - 1;
            if wanted.contains(&key(&rows[last])) {
                i -= 1;
                continue;
            }
            let mut first = last;
            while first > 0 && !wanted.contains(&key(&rows[first - 1])) {
                first -= 1;
            }
            rows.drain(first..=last);
            self.events.push(ModelEvent::Removed { first, last });
            self.publish_count(rows.len());
            i = first;
        }

        // Walk the wanted order: keep, move up, or insert.
        let present: HashSet<K> = rows.iter().map(&key).collect();
        let mut moves = 0;
        let mut i = 0;
        while i < next.len() {
            let k = key(&next[i]);
            if i < rows.len() && key(&rows[i]) == k {
                if !same(&rows[i], &next[i]) {
                    rows[i] = next[i].clone();
                    self.events.push(ModelEvent::Changed {
                        first: i,
                        last: i,
                        roles: crate::events::Roles::All,
                    });
                }
                i += 1;
                continue;
            }
            let mut found = None;
            if present.contains(&k) {
                found = (i + 1..rows.len()).find(|j| key(&rows[*j]) == k);
            }
            match found {
                None => {
                    // Insert the run of new keys at once.
                    let mut last = i;
                    while last + 1 < next.len() && !present.contains(&key(&next[last + 1])) {
                        last += 1;
                    }
                    for (offset, item) in next[i..=last].iter().enumerate() {
                        rows.insert(i + offset, item.clone());
                    }
                    self.events.push(ModelEvent::Inserted { first: i, last });
                    self.publish_count(rows.len());
                    i = last + 1;
                }
                Some(found) => {
                    moves += 1;
                    if moves > MAX_MOVES {
                        self.reset(rows, next);
                        return;
                    }
                    self.events.push(ModelEvent::Moved {
                        first: found,
                        last: found,
                        destination: i,
                    });
                    let moved = rows.remove(found);
                    rows.insert(i, moved);
                    if !same(&rows[i], &next[i]) {
                        rows[i] = next[i].clone();
                        self.events.push(ModelEvent::Changed {
                            first: i,
                            last: i,
                            roles: crate::events::Roles::All,
                        });
                    }
                    i += 1;
                }
            }
        }
        // Anything left over (should not happen with unique keys) goes.
        if rows.len() > next.len() {
            let first = next.len();
            let last = rows.len() - 1;
            rows.truncate(next.len());
            self.events.push(ModelEvent::Removed { first, last });
            self.publish_count(rows.len());
        }
    }
}

/// What every content model holds besides its rows.
pub struct ListBase {
    pub host: Option<Rc<dyn ContentHost>>,
    pub core: ListCore,
    active: bool,
    stale: bool,
    refresh_delay: u32,
    /// The pending refresh: after how many milliseconds (the C++'s single-shot timer).
    timer: Option<u32>,
    /// The index (its serial, 0 = none) and version the rows were computed at.
    index_serial: u64,
    index_version: i64,
}

impl std::fmt::Debug for ListBase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListBase")
            .field("host", &self.host.is_some())
            .field("core", &self.core)
            .field("active", &self.active)
            .field("stale", &self.stale)
            .field("timer", &self.timer)
            .finish()
    }
}

impl ListBase {
    pub fn new(refresh_delay: u32) -> Self {
        ListBase {
            host: None,
            core: ListCore::default(),
            active: true,
            stale: false,
            refresh_delay,
            timer: None,
            index_serial: 0,
            index_version: -1,
        }
    }
}

impl ListBase {
    /// Schedules a refresh after `ms` (coalesced; an earlier pending one wins).
    pub fn schedule(&mut self, ms: u32) {
        if let Some(pending) = self.timer
            && pending <= ms
        {
            return;
        }
        self.timer = Some(ms);
    }

    /// Marks the rows stale while inactive; else schedules a refresh now.
    pub fn mark_shown_changed(&mut self) {
        if self.active {
            self.schedule(0);
        } else {
            self.stale = true;
        }
    }
}

/// The behaviour of `WorkspaceListModel`. A model gives its [`ListBase`], its rows' count and its
/// [`WorkspaceList::refresh`]; the rest is here.
pub trait WorkspaceList {
    fn base(&self) -> &ListBase;
    fn base_mut(&mut self) -> &mut ListBase;
    /// Recomputes the rows (`applyRows()` / a reset): only from [`Self::refresh_now`].
    fn refresh(&mut self);
    /// The number of rows.
    fn rows(&self) -> usize;
    /// Whether the rows can differ after `changes` of the index since the last refresh (asked
    /// only for a complete log, without changed names unless [`Self::affected_by_names`] says they
    /// do not matter). Default: always.
    fn affected_by(&self, _changes: &IndexChanges) -> bool {
        true
    }
    /// Whether names coming and going can change the rows by themselves (default yes).
    fn affected_by_names(&self) -> bool {
        true
    }
    /// Called when the notebook changes or opens/closes (before the refresh).
    fn workspace_reset(&mut self) {}

    /// The notebook the rows come from (`workspace` property; `None`: no rows).
    fn set_host(&mut self, host: Option<Rc<dyn ContentHost>>) {
        self.base_mut().host = host;
        self.workspace_reset();
        self.base_mut().core.signal("workspaceChanged");
        self.schedule_refresh(0);
    }

    fn host(&self) -> Option<Rc<dyn ContentHost>> {
        self.base().host.clone()
    }

    fn is_active(&self) -> bool {
        self.base().active
    }

    /// A change came while inactive: the rows are computed again when the model is active.
    fn is_stale(&self) -> bool {
        self.base().stale
    }

    fn count(&self) -> usize {
        self.rows()
    }

    /// `active`: what changed while hidden is computed at once when the model is shown again.
    fn set_active(&mut self, active: bool) {
        if self.base().active == active {
            return;
        }
        self.base_mut().active = active;
        self.base_mut().core.signal("activeChanged");
        if active && self.base().stale {
            self.refresh_now();
        }
    }

    /// Schedules a refresh after `ms` (coalesced; an earlier pending one wins).
    fn schedule_refresh(&mut self, ms: u32) {
        self.base_mut().schedule(ms);
    }

    /// After how many milliseconds the pending refresh runs (`None`: none is pending).
    fn pending_refresh_ms(&self) -> Option<u32> {
        self.base().timer
    }

    /// The timer fired: the pending refresh runs (nothing when none is).
    fn fire_timer(&mut self) {
        if self.base().timer.is_some() {
            self.refresh_now();
        }
    }

    /// Recomputes the rows now (tests; normally coalesced after changes).
    fn refresh_now(&mut self) {
        let host = self.host();
        {
            let base = self.base_mut();
            base.timer = None;
            base.stale = false;
        }
        // (Before refresh(): whatever changes while it runs is seen by the next change's check.)
        let (serial, version) = match host.as_ref().and_then(|h| h.index()) {
            Some(idx) => (idx.serial(), idx.version()),
            None => (0, -1),
        };
        {
            let base = self.base_mut();
            base.index_serial = serial;
            base.index_version = version;
        }
        self.refresh();
        let n = self.rows();
        let core = &mut self.base_mut().core;
        core.publish_count(n);
        core.signal("refreshed");
    }

    /// The files or the index changed: refresh after the delay, or only mark stale while inactive.
    fn content_changed(&mut self) {
        if !self.base().active && self.base().stale {
            return; // computed when shown, whatever else changes meanwhile
        }
        if self.unaffected_by_index_changes() {
            return;
        }
        if self.base().active {
            let delay = self.base().refresh_delay;
            self.schedule_refresh(delay);
        } else {
            self.base_mut().stale = true;
        }
    }

    /// Something the rows show changed that the index does not log (what a macro of an extension
    /// shows): a refresh now, or the rows marked stale while inactive.
    fn mark_shown_changed(&mut self) {
        self.base_mut().mark_shown_changed();
    }

    /// Something else the rows come from changed (the attachments' text): as a change of the
    /// files.
    fn mark_content_changed(&mut self) {
        self.content_changed();
    }

    /// The index changed since the last refresh only in notes the rows do not come from
    /// ([`Self::affected_by`]): the rows then count as computed at the index's current version.
    fn unaffected_by_index_changes(&mut self) -> bool {
        let Some(host) = self.host() else {
            return false;
        };
        let Some(idx) = host.index() else {
            return false;
        };
        let idx: &VaultIndex = &idx;
        if self.base().index_serial != idx.serial() || self.base().index_version < 0 {
            return false;
        }
        let changes = idx.changes_since(self.base().index_version);
        if !changes.complete
            || (changes.names && self.affected_by_names())
            || self.affected_by(&changes)
        {
            return false;
        }
        self.base_mut().index_version = idx.version();
        true
    }

    // The workspace's signals, as the host makes them.

    /// `openChanged`: a notebook opened or closed.
    fn on_open_changed(&mut self) {
        self.workspace_reset();
        self.schedule_refresh(0);
    }

    /// `revisionChanged`: a file changed.
    fn on_revision_changed(&mut self) {
        self.content_changed();
    }

    /// `indexChanged`: the index changed.
    fn on_index_changed(&mut self) {
        self.content_changed();
    }

    /// `readyChanged`: the index is complete (the notebook was opened): shown on the next turn.
    fn on_ready(&mut self) {
        if self.host().is_some() {
            self.schedule_refresh(0);
        }
    }

    fn take_events(&mut self) -> Vec<ModelEvent> {
        self.base_mut().core.take_events()
    }
}
