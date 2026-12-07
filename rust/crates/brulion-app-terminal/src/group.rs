//! One tab of the terminal panel (`src/app/terminal/terminalgroup.{h,cpp}`): up to
//! [`MAX_SESSIONS`] terminals side by side ([`Orientation::Horizontal`]) or stacked
//! ([`Orientation::Vertical`]), with resizable split shares and one focused pane.

use std::rc::Rc;

use crate::session::{SessionHandle, SessionId};

/// Maximum number of terminals in one tab (T3 Code's limit).
pub const MAX_SESSIONS: usize = 4;

/// Smallest share a pane can be dragged down to.
pub const MIN_SHARE: f64 = 0.1;

/// Split direction of a [`TerminalGroup`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// Side by side ("split right").
    #[default]
    Horizontal,
    /// Stacked ("split down").
    Vertical,
}

/// Snapshot of a single pane's QML model roles (`TerminalGroup::Role`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub session_id: SessionId,
    pub title: String,
    pub running: bool,
    pub has_exited: bool,
    pub exit_code: i32,
    pub busy: bool,
    pub activity: bool,
    pub bell_rung: bool,
}

/// Signals and model events emitted by [`TerminalGroup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupEvent {
    RowsInserted { first: usize, last: usize },
    RowsRemoved { first: usize, last: usize },
    DataChanged(usize),
    CountChanged,
    OrientationChanged,
    FocusChanged,
    SharesChanged,
    StateChanged,
}

/// Returns `shares` (each pane's proportion, summing to `1.0`) with the divider before pane
/// `edge` (`1 .. shares.len()`) moved to `at` (offset from start), clamping neither adjacent pane
/// below `min`. Out-of-range edges leave `shares` unchanged.
pub fn moved_edge(mut shares: Vec<f64>, edge: usize, at: f64, min: f64) -> Vec<f64> {
    if edge < 1 || edge >= shares.len() {
        return shares;
    }
    let before: f64 = shares[..edge - 1].iter().sum();
    let pair = shares[edge - 1] + shares[edge];
    let lo = min.min(pair / 2.0);
    let hi = (pair - min).max(pair / 2.0);
    let first = (at - before).clamp(lo, hi);
    shares[edge - 1] = first;
    shares[edge] = pair - first;
    shares
}

/// One tab holding 0..=[`MAX_SESSIONS`] terminal panes.
#[derive(Debug, Default)]
pub struct TerminalGroup {
    sessions: Vec<SessionHandle>,
    state_revs: Vec<u64>,
    orientation: Orientation,
    shares: Vec<f64>,
    focus: Option<usize>,
    events: Vec<GroupEvent>,
}

impl TerminalGroup {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn count(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub fn can_split(&self) -> bool {
        self.sessions.len() < MAX_SESSIONS
    }

    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    pub fn set_orientation(&mut self, orientation: Orientation) {
        if self.orientation == orientation {
            return;
        }
        self.orientation = orientation;
        self.events.push(GroupEvent::OrientationChanged);
    }

    pub fn focus_index(&self) -> Option<usize> {
        self.focus
    }

    pub fn set_focus_index(&mut self, index: Option<usize>) {
        let clamped = if self.sessions.is_empty() {
            None
        } else {
            Some(index.unwrap_or(0).min(self.sessions.len() - 1))
        };
        if clamped == self.focus {
            return;
        }
        self.focus = clamped;
        self.events.push(GroupEvent::FocusChanged);
        self.events.push(GroupEvent::StateChanged);
    }

    pub fn focus_session(&self) -> Option<SessionHandle> {
        self.focus.and_then(|i| self.at(i))
    }

    pub fn title(&self) -> String {
        self.focus_session()
            .map(|s| s.borrow().title())
            .unwrap_or_default()
    }

    pub fn activity(&self) -> bool {
        self.sessions.iter().any(|s| s.borrow().has_activity())
    }

    pub fn bell_rung(&self) -> bool {
        self.sessions.iter().any(|s| s.borrow().bell_rung())
    }

    pub fn is_busy(&self) -> bool {
        self.sessions.iter().any(|s| s.borrow().is_busy())
    }

    pub fn is_running(&self) -> bool {
        self.sessions.iter().any(|s| s.borrow().is_running())
    }

    pub fn has_exited(&self) -> bool {
        self.focus_session()
            .is_some_and(|s| s.borrow().has_exited())
    }

    pub fn exit_code(&self) -> i32 {
        self.focus_session().map_or(-1, |s| s.borrow().exit_code())
    }

    pub fn at(&self, index: usize) -> Option<SessionHandle> {
        self.sessions.get(index).cloned()
    }

    pub fn index_of(&self, session: &SessionHandle) -> Option<usize> {
        self.sessions.iter().position(|s| Rc::ptr_eq(s, session))
    }

    pub fn index_of_id(&self, id: SessionId) -> Option<usize> {
        self.sessions.iter().position(|s| s.borrow().id() == id)
    }

    pub fn share(&self, index: usize) -> f64 {
        self.shares.get(index).copied().unwrap_or(0.0)
    }

    pub fn start(&self, index: usize) -> f64 {
        self.shares[..index.min(self.shares.len())].iter().sum()
    }

    pub fn shares(&self) -> &[f64] {
        &self.shares
    }

    pub fn move_edge(&mut self, edge: usize, at: f64) {
        let moved = moved_edge(self.shares.clone(), edge, at, MIN_SHARE);
        if moved.len() == self.shares.len()
            && moved
                .iter()
                .zip(&self.shares)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        {
            return;
        }
        self.shares = moved;
        self.events.push(GroupEvent::SharesChanged);
    }

    pub fn equalize(&mut self) {
        let n = self.sessions.len();
        let val = if n == 0 { 0.0 } else { 1.0 / n as f64 };
        self.shares = vec![val; n];
        self.events.push(GroupEvent::SharesChanged);
    }

    pub fn set_shares(&mut self, shares: &[f64]) {
        let sum: f64 = shares.iter().map(|&s| if s > 0.0 { s } else { 0.0 }).sum();
        if shares.len() != self.sessions.len() || sum <= 0.0 {
            return;
        }
        self.shares = shares.iter().map(|&s| s.max(0.0) / sum).collect();
        self.events.push(GroupEvent::SharesChanged);
    }

    pub fn sessions(&self) -> &[SessionHandle] {
        &self.sessions
    }

    pub fn row(&self, index: usize) -> Option<SessionRow> {
        let session = self.sessions.get(index)?;
        let s = session.borrow();
        Some(SessionRow {
            session_id: s.id(),
            title: s.title(),
            running: s.is_running(),
            has_exited: s.has_exited(),
            exit_code: s.exit_code(),
            busy: s.is_busy(),
            activity: s.has_activity(),
            bell_rung: s.bell_rung(),
        })
    }

    /// Inserts `session` at `index` (clamped), equalizes shares, and focuses the new pane.
    pub fn insert(&mut self, index: usize, session: SessionHandle) {
        if self.index_of(&session).is_some() {
            return;
        }
        let at = index.min(self.sessions.len());
        let state_rev = session.borrow().revisions().state;
        self.sessions.insert(at, session);
        self.state_revs.insert(at, state_rev);
        self.events.push(GroupEvent::RowsInserted {
            first: at,
            last: at,
        });
        self.equalize();
        self.events.push(GroupEvent::CountChanged);
        // Always announce focus even if the numeric index happened to match.
        self.focus = Some(at);
        self.events.push(GroupEvent::FocusChanged);
        self.events.push(GroupEvent::StateChanged);
    }

    /// Removes `session` from the group, redistributing its share proportionally and moving focus
    /// to an adjacent pane.
    pub fn take(&mut self, session: &SessionHandle) -> Option<SessionHandle> {
        let row = self.index_of(session)?;
        let old_focus = self.focus;
        let removed = self.sessions.remove(row);
        self.state_revs.remove(row);
        self.events.push(GroupEvent::RowsRemoved {
            first: row,
            last: row,
        });

        let gone = if row < self.shares.len() {
            self.shares.remove(row)
        } else {
            0.0
        };
        let remaining = self.shares.len();
        for share in &mut self.shares {
            *share = if gone < 1.0 {
                *share / (1.0 - gone)
            } else {
                1.0 / remaining as f64
            };
        }
        self.events.push(GroupEvent::SharesChanged);
        self.events.push(GroupEvent::CountChanged);

        let next = if self.sessions.is_empty() {
            None
        } else {
            match old_focus {
                Some(f) if row < f => Some(f - 1),
                Some(f) if row == f => Some(row.min(self.sessions.len() - 1)),
                Some(f) => Some(f.min(self.sessions.len() - 1)),
                None => None,
            }
        };
        // Always announce focus (the session at the index changed, or None when empty).
        self.focus = next;
        self.events.push(GroupEvent::FocusChanged);
        self.events.push(GroupEvent::StateChanged);
        Some(removed)
    }

    /// Checks all panes for state changes since the last sync and emits `DataChanged` /
    /// `StateChanged`. Returns `true` if any pane changed.
    pub fn sync(&mut self) -> bool {
        let mut changed = false;
        for (row, (session, cached_rev)) in self
            .sessions
            .iter()
            .zip(self.state_revs.iter_mut())
            .enumerate()
        {
            let rev = session.borrow().revisions().state;
            if rev != *cached_rev {
                *cached_rev = rev;
                self.events.push(GroupEvent::DataChanged(row));
                self.events.push(GroupEvent::StateChanged);
                changed = true;
            }
        }
        changed
    }

    pub fn take_events(&mut self) -> Vec<GroupEvent> {
        std::mem::take(&mut self.events)
    }
}
