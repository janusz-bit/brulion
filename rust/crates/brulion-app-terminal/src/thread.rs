//! The terminals of one Code mode thread (`src/app/terminal/terminalthread.{h,cpp}`): its tabs
//! ([`TerminalGroup`]), the active tab, the working folder for new terminals, remote placement,
//! and tab/pane focus cycling.

use std::rc::Rc;

use brulion_tr::tr;

use crate::group::{MAX_SESSIONS, Orientation, TerminalGroup};
use crate::host::TerminalHost;
use crate::session::{RemotePlace, SessionHandle, TerminalSession};

/// A terminal pane described in a persisted layout (`TerminalThread::Restored`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Restored {
    pub folder: String,
    pub label: String,
    pub command: String,
}

/// Snapshot of one tab's QML model roles (`TerminalThread::Role`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabRow {
    pub title: String,
    pub activity: bool,
    pub bell_rung: bool,
    pub busy: bool,
    pub running: bool,
    pub has_exited: bool,
    pub exit_code: i32,
    pub pane_count: usize,
}

/// Signals and model events emitted by [`TerminalThread`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadEvent {
    RowsInserted { first: usize, last: usize },
    RowsRemoved { first: usize, last: usize },
    DataChanged(usize),
    KeyChanged,
    FolderChanged,
    CountChanged,
    CurrentChanged,
    CurrentSessionChanged,
    BusyChanged,
    AutoOpenChanged,
    ErrorChanged,
    SessionsChanged,
    RemoteChanged,
}

/// Optional session-limit check lent by [`crate::TerminalRegistry`] when creating sessions.
pub struct RoomLimit<'a> {
    pub max_sessions: usize,
    pub make_room: &'a mut dyn FnMut(usize) -> bool,
}

impl std::fmt::Debug for RoomLimit<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomLimit")
            .field("max_sessions", &self.max_sessions)
            .finish_non_exhaustive()
    }
}

/// All terminal tabs belonging to a single thread.
#[derive(Debug)]
pub struct TerminalThread {
    key: String,
    folder: String,
    host: Rc<dyn TerminalHost>,
    groups: Vec<TerminalGroup>,
    current: Option<usize>,
    busy: bool,
    auto_open: bool,
    error: String,
    remote: Option<RemotePlace>,
    events: Vec<ThreadEvent>,
}

impl TerminalThread {
    pub fn new(key: impl Into<String>, host: Rc<dyn TerminalHost>) -> Self {
        Self {
            key: key.into(),
            folder: String::new(),
            host,
            groups: Vec::new(),
            current: None,
            busy: false,
            auto_open: true,
            error: String::new(),
            remote: None,
            events: Vec::new(),
        }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn set_key(&mut self, key: &str) {
        if self.key == key {
            return;
        }
        self.key = key.to_owned();
        self.events.push(ThreadEvent::KeyChanged);
    }

    pub fn set_remote(&mut self, place: Option<RemotePlace>) {
        let was = self.remote.is_some();
        let old_host = self.remote_host().to_owned();
        self.remote = place;
        if was != self.remote.is_some() || old_host != self.remote_host() {
            self.events.push(ThreadEvent::RemoteChanged);
        }
    }

    pub fn available(&self) -> bool {
        self.remote.is_some() || self.host.pty_available()
    }

    pub fn remote_host(&self) -> &str {
        self.remote.as_ref().map_or("", |r| r.host.as_str())
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn set_folder(&mut self, folder: &str) {
        if self.folder == folder {
            return;
        }
        self.folder = folder.to_owned();
        for session in self.sessions() {
            let mut s = session.borrow_mut();
            if !s.is_running() && !s.has_exited() {
                s.set_folder(folder);
            }
        }
        self.events.push(ThreadEvent::FolderChanged);
    }

    pub fn count(&self) -> usize {
        self.groups.len()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub fn session_count(&self) -> usize {
        self.groups.iter().map(TerminalGroup::count).sum()
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    pub fn set_current_index(&mut self, index: Option<usize>) {
        let clamped = if self.groups.is_empty() {
            None
        } else {
            Some(index.unwrap_or(0).min(self.groups.len() - 1))
        };
        if clamped == self.current {
            return;
        }
        self.current = clamped;
        self.events.push(ThreadEvent::CurrentChanged);
        self.events.push(ThreadEvent::CurrentSessionChanged);
    }

    pub fn current(&self) -> Option<&TerminalGroup> {
        self.current.and_then(|i| self.groups.get(i))
    }

    pub fn current_mut(&mut self) -> Option<&mut TerminalGroup> {
        self.current.and_then(|i| self.groups.get_mut(i))
    }

    pub fn current_session(&self) -> Option<SessionHandle> {
        self.current().and_then(TerminalGroup::focus_session)
    }

    pub fn is_busy(&self) -> bool {
        self.groups.iter().any(TerminalGroup::is_busy)
    }

    pub fn auto_open(&self) -> bool {
        self.auto_open
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn group(&self, index: usize) -> Option<&TerminalGroup> {
        self.groups.get(index)
    }

    pub fn group_mut(&mut self, index: usize) -> Option<&mut TerminalGroup> {
        self.groups.get_mut(index)
    }

    pub fn groups(&self) -> &[TerminalGroup] {
        &self.groups
    }

    pub fn row(&self, index: usize) -> Option<TabRow> {
        let g = self.groups.get(index)?;
        Some(TabRow {
            title: g.title(),
            activity: g.activity(),
            bell_rung: g.bell_rung(),
            busy: g.is_busy(),
            running: g.is_running(),
            has_exited: g.has_exited(),
            exit_code: g.exit_code(),
            pane_count: g.count(),
        })
    }

    /// All sessions across all tabs, tab by tab, pane by pane.
    pub fn sessions(&self) -> Vec<SessionHandle> {
        let mut out = Vec::with_capacity(self.session_count());
        for group in &self.groups {
            out.extend(group.sessions().iter().cloned());
        }
        out
    }

    /// Opens a new tab after the active one without a global session limit.
    pub fn open_tab(&mut self, command: &str, label: &str) -> Option<SessionHandle> {
        self.open_tab_with_limit(command, label, None)
    }

    /// Opens a new tab after the active one, consulting `limit` if provided.
    pub fn open_tab_with_limit(
        &mut self,
        command: &str,
        label: &str,
        mut limit: Option<RoomLimit<'_>>,
    ) -> Option<SessionHandle> {
        let folder = self.folder.clone();
        let session = self.make_session(&folder, command, label, 0, limit.as_mut())?;
        let mut group = TerminalGroup::new();
        group.insert(0, Rc::clone(&session));
        let insert_at = self.current.map_or(0, |c| c + 1);
        let at = self.insert_group(insert_at, group);
        self.set_current_index(Some(at));
        session.borrow_mut().start();
        self.sync();
        self.events.push(ThreadEvent::SessionsChanged);
        Some(session)
    }

    /// Splits the active tab without a global session limit.
    pub fn split(&mut self, orientation: Orientation) -> Option<SessionHandle> {
        self.split_with_limit(orientation, None)
    }

    /// Splits the active tab beside or below the focused pane, consulting `limit` if provided.
    pub fn split_with_limit(
        &mut self,
        orientation: Orientation,
        mut limit: Option<RoomLimit<'_>>,
    ) -> Option<SessionHandle> {
        let Some(cur) = self.current else {
            return self.open_tab_with_limit("", "", limit);
        };
        if !self.groups[cur].can_split() {
            let msg = tr!(
                "brulion::terminal::TerminalThread",
                "A tab holds %n terminal(s) at most."
            )
            .replace("%n", &MAX_SESSIONS.to_string());
            self.set_error(&msg);
            return None;
        }
        let folder = self.groups[cur]
            .focus_session()
            .and_then(|beside| {
                let s = beside.borrow();
                s.is_running().then(|| s.current_directory())
            })
            .unwrap_or_else(|| self.folder.clone());
        let session = self.make_session(&folder, "", "", 0, limit.as_mut())?;
        let group = &mut self.groups[cur];
        group.set_orientation(orientation);
        let insert_at = group.focus_index().map_or(0, |i| i + 1);
        group.insert(insert_at, Rc::clone(&session));
        self.events.push(ThreadEvent::DataChanged(cur));
        self.events.push(ThreadEvent::CountChanged);
        self.events.push(ThreadEvent::CurrentSessionChanged);
        session.borrow_mut().start();
        self.sync();
        self.events.push(ThreadEvent::SessionsChanged);
        Some(session)
    }

    /// Restores a tab from saved layout entries at the end of the tab list.
    pub fn restore_tab(
        &mut self,
        terminals: &[Restored],
        orientation: Orientation,
        focus: usize,
        shares: &[f64],
        mut limit: Option<RoomLimit<'_>>,
    ) -> bool {
        let mut group = TerminalGroup::new();
        let mut started: Vec<(SessionHandle, String)> = Vec::new();
        for item in terminals {
            if group.count() >= MAX_SESSIONS {
                break;
            }
            let folder = if !item.folder.is_empty() && self.host.is_dir(&item.folder) {
                item.folder.clone()
            } else {
                self.folder.clone()
            };
            let label = if item.label.is_empty() {
                let simplified = brulion_qt::simplified(&item.command);
                brulion_qt::left(&simplified, 80).to_owned()
            } else {
                item.label.clone()
            };
            let Some(session) =
                self.make_session(&folder, "", &label, group.count(), limit.as_mut())
            else {
                break;
            };
            group.insert(group.count(), Rc::clone(&session));
            started.push((session, item.command.clone()));
        }
        if group.is_empty() {
            return false;
        }
        group.set_orientation(orientation);
        group.set_focus_index(Some(focus));
        group.set_shares(shares);
        let end = self.groups.len();
        self.insert_group(end, group);
        if self.current.is_none() {
            self.set_current_index(Some(0));
        }
        for (session, command) in &started {
            let mut s = session.borrow_mut();
            if !command.is_empty() {
                s.type_when_ready(command);
            }
            s.start();
        }
        self.sync();
        self.events.push(ThreadEvent::SessionsChanged);
        true
    }

    /// Stops and removes `session`; removes its tab if empty. When `by_user` is true and the last
    /// terminal of the thread closes, `auto_open` turns off.
    pub fn close_session(&mut self, session: &SessionHandle, by_user: bool) {
        let Some(i) = self
            .groups
            .iter()
            .position(|group| group.index_of(session).is_some())
        else {
            return;
        };
        self.groups[i].take(session);
        session.borrow_mut().stop();
        if self.groups[i].is_empty() {
            self.remove_group(i);
        } else {
            self.events.push(ThreadEvent::DataChanged(i));
            self.events.push(ThreadEvent::CountChanged);
            if self.current == Some(i) {
                self.events.push(ThreadEvent::CurrentSessionChanged);
            }
        }
        if by_user && self.groups.is_empty() {
            self.set_auto_open(false);
        }
        self.update_busy();
        self.events.push(ThreadEvent::SessionsChanged);
    }

    /// Closes every session in tab `index`.
    pub fn close_tab(&mut self, index: usize, by_user: bool) {
        let Some(group) = self.groups.get(index) else {
            return;
        };
        let sessions = group.sessions().to_vec();
        for session in &sessions {
            self.close_session(session, by_user);
        }
    }

    /// Moves focus by `delta` panes across tabs, wrapping around.
    pub fn focus_next(&mut self, delta: isize) {
        let mut order: Vec<(usize, usize)> = Vec::new();
        let mut at: Option<usize> = None;
        for (g, group) in self.groups.iter().enumerate() {
            for p in 0..group.count() {
                if self.current == Some(g) && group.focus_index() == Some(p) {
                    at = Some(order.len());
                }
                order.push((g, p));
            }
        }
        if order.is_empty() {
            return;
        }
        let n = order.len() as isize;
        let next_idx = match at {
            None => 0,
            Some(cur) => (cur as isize + delta).rem_euclid(n) as usize,
        };
        let (g, p) = order[next_idx];
        let old_focus = self.groups[g].focus_index();
        self.groups[g].set_focus_index(Some(p));
        let same_tab = self.current == Some(g);
        self.set_current_index(Some(g));
        if same_tab && old_focus != self.groups[g].focus_index() {
            self.events.push(ThreadEvent::CurrentSessionChanged);
        }
    }

    /// Sets the focused pane within tab `group_index`, emitting `CurrentSessionChanged` if active.
    pub fn set_pane_focus(&mut self, group_index: usize, pane_index: usize) {
        let Some(group) = self.groups.get_mut(group_index) else {
            return;
        };
        let before = group.focus_index();
        group.set_focus_index(Some(pane_index));
        if group.focus_index() != before {
            self.events.push(ThreadEvent::DataChanged(group_index));
            if self.current == Some(group_index) {
                self.events.push(ThreadEvent::CurrentSessionChanged);
            }
        }
    }

    /// Ends all non-busy sessions; returns how many ended.
    pub fn close_idle(&mut self) -> usize {
        let mut ended = 0;
        for session in self.sessions() {
            if session.borrow().is_busy() {
                continue;
            }
            self.close_session(&session, false);
            ended += 1;
        }
        ended
    }

    /// Hangs up on every session first so waits overlap, then closes them all.
    pub fn close_all(&mut self) {
        let all = self.sessions();
        for session in &all {
            session.borrow_mut().stop();
        }
        for session in &all {
            self.close_session(session, false);
        }
    }

    /// Syncs all groups with their sessions' latest state and updates `busy`.
    pub fn sync(&mut self) -> bool {
        let mut any = false;
        for (idx, group) in self.groups.iter_mut().enumerate() {
            if group.sync() {
                self.events.push(ThreadEvent::DataChanged(idx));
                any = true;
            }
        }
        self.update_busy();
        any
    }

    pub fn take_events(&mut self) -> Vec<ThreadEvent> {
        std::mem::take(&mut self.events)
    }

    fn make_session(
        &mut self,
        folder: &str,
        command: &str,
        label: &str,
        pending: usize,
        limit: Option<&mut RoomLimit<'_>>,
    ) -> Option<SessionHandle> {
        if !self.available() {
            let msg = tr!(
                "brulion::terminal::TerminalThread",
                "There is no terminal on this device."
            );
            self.set_error(&msg);
            return None;
        }
        if let Some(lim) = limit
            && !(lim.make_room)(pending)
        {
            let msg = tr!(
                "brulion::terminal::TerminalThread",
                "%n terminal(s) are open already: close some of them first."
            )
            .replace("%n", &lim.max_sessions.to_string());
            self.set_error(&msg);
            return None;
        }
        self.set_error("");
        let session = TerminalSession::new_shared(Rc::clone(&self.host));
        {
            let mut s = session.borrow_mut();
            if let Some(remote) = &self.remote {
                s.set_remote(remote.clone());
            }
            s.set_folder(folder);
            s.set_command(command);
            s.set_label(label);
        }
        Some(session)
    }

    fn insert_group(&mut self, index: usize, group: TerminalGroup) -> usize {
        let at = index.min(self.groups.len());
        self.groups.insert(at, group);
        self.events.push(ThreadEvent::RowsInserted {
            first: at,
            last: at,
        });
        if let Some(cur) = self.current
            && cur >= at
        {
            self.current = Some(cur + 1);
        }
        self.events.push(ThreadEvent::CountChanged);
        at
    }

    fn remove_group(&mut self, index: usize) {
        if index >= self.groups.len() {
            return;
        }
        let old_current = self.current;
        self.groups.remove(index);
        self.events.push(ThreadEvent::RowsRemoved {
            first: index,
            last: index,
        });
        let next = if self.groups.is_empty() {
            None
        } else {
            match old_current {
                Some(cur) if index < cur => Some(cur - 1),
                Some(cur) if index == cur => Some(index.min(self.groups.len() - 1)),
                Some(cur) => Some(cur.min(self.groups.len() - 1)),
                None => None,
            }
        };
        // Always announce current change since the tab at the index changed.
        self.current = next;
        self.events.push(ThreadEvent::CurrentChanged);
        self.events.push(ThreadEvent::CurrentSessionChanged);
        self.events.push(ThreadEvent::CountChanged);
    }

    fn set_error(&mut self, error: &str) {
        if self.error == error {
            return;
        }
        self.error = error.to_owned();
        self.events.push(ThreadEvent::ErrorChanged);
    }

    fn set_auto_open(&mut self, on: bool) {
        if self.auto_open == on {
            return;
        }
        self.auto_open = on;
        self.events.push(ThreadEvent::AutoOpenChanged);
    }

    fn update_busy(&mut self) {
        let busy = self.is_busy();
        if busy == self.busy {
            return;
        }
        self.busy = busy;
        self.events.push(ThreadEvent::BusyChanged);
    }
}
