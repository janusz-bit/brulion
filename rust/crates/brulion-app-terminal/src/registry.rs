//! Every Code mode thread's terminals kept outside the view
//! (`src/app/terminal/terminalregistry.{h,cpp}`): thread lookup and LRU ordering, rekeying on
//! rename/creation, limits that never kill a busy terminal, layout persistence over restarts
//! (JSON via `brulion-qtjson`), remote thread resolution, and serialized settle-script execution.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::rc::Rc;

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

use crate::group::{MAX_SESSIONS as MAX_GROUP_SESSIONS, Orientation};
use crate::host::TerminalHost;
use crate::session::{RemotePlace, SessionHandle, WeakSessionHandle};
use crate::thread::{Restored, RoomLimit, TerminalThread};

/// Default maximum threads with open terminals kept while not shown.
pub const MAX_THREADS: usize = 10;
/// Default maximum terminals across all threads.
pub const MAX_SESSIONS: usize = 40;
/// Maximum empty threads remembered (to preserve `auto_open == false`).
pub const MAX_EMPTY_THREADS: usize = 2 * MAX_THREADS;
/// Debounce delay (ms) before saving layouts after a change.
pub const SAVE_DELAY_MS: u64 = 2000;

/// Callback saving serialized compact JSON layouts to device settings.
pub type LayoutSaver = Box<dyn FnMut(&[u8])>;

/// Callback resolving remote execution target for a thread key.
pub type RemoteResolver = Box<dyn Fn(&str) -> Option<RemotePlace>>;

/// A script to run when a thread settles (`TerminalRegistry::SettleScript`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettleScript {
    pub command: String,
    pub label: String,
}

/// Signals emitted by [`TerminalRegistry`], drained via [`TerminalRegistry::take_events`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryEvent {
    ThreadsChanged,
    BusyKeysChanged,
    BusyChanged {
        key: String,
        busy: bool,
    },
    SettleScriptEnded {
        key: String,
        label: String,
        exit_code: i32,
    },
}

#[derive(Debug, Clone)]
struct SettleRun {
    key: String,
    folder: String,
    script: SettleScript,
}

/// Registry owning all threads' terminals, enforcing limits, persisting layouts, and running
/// settle scripts one at a time across threads.
pub struct TerminalRegistry {
    host: Rc<dyn TerminalHost>,
    threads: HashMap<String, TerminalThread>,
    /// Most recently shown first.
    order: Vec<String>,
    shown: String,
    busy: Vec<String>,
    max_threads: usize,
    max_sessions: usize,
    /// Saved layouts by key not yet restored.
    saved: HashMap<String, Object>,
    saved_order: Vec<String>,
    save: Option<LayoutSaver>,
    save_timer_due_ms: Option<u64>,
    settle_queue: VecDeque<SettleRun>,
    settle_session: Option<WeakSessionHandle>,
    settle_key: String,
    settle_label: String,
    remote_resolver: Option<RemoteResolver>,
    events: Vec<RegistryEvent>,
}

impl fmt::Debug for TerminalRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TerminalRegistry")
            .field("threads", &self.threads.len())
            .field("order", &self.order)
            .field("shown", &self.shown)
            .field("busy", &self.busy)
            .field("max_threads", &self.max_threads)
            .field("max_sessions", &self.max_sessions)
            .field("saved_count", &self.saved.len())
            .field("settle_waiting", &self.settle_queue.len())
            .field("settle_running", &self.settle_running())
            .finish_non_exhaustive()
    }
}

impl TerminalRegistry {
    pub fn new(host: Rc<dyn TerminalHost>) -> Self {
        Self {
            host,
            threads: HashMap::new(),
            order: Vec::new(),
            shown: String::new(),
            busy: Vec::new(),
            max_threads: MAX_THREADS,
            max_sessions: MAX_SESSIONS,
            saved: HashMap::new(),
            saved_order: Vec::new(),
            save: None,
            save_timer_due_ms: None,
            settle_queue: VecDeque::new(),
            settle_session: None,
            settle_key: String::new(),
            settle_label: String::new(),
            remote_resolver: None,
            events: Vec::new(),
        }
    }

    pub fn host(&self) -> &Rc<dyn TerminalHost> {
        &self.host
    }

    pub fn available(&self) -> bool {
        self.host.pty_available()
    }

    pub fn atrament_available(&self) -> bool {
        self.host.atrament_available()
    }

    /// Keys of threads that currently hold at least one terminal, most recently shown first.
    pub fn keys(&self) -> Vec<String> {
        self.order
            .iter()
            .filter(|key| {
                self.threads
                    .get(*key)
                    .is_some_and(|t| t.session_count() > 0)
            })
            .cloned()
            .collect()
    }

    /// Keys of threads in whose terminals a program is currently running.
    pub fn busy_keys(&self) -> &[String] {
        &self.busy
    }

    pub fn session_count(&self) -> usize {
        self.threads
            .values()
            .map(TerminalThread::session_count)
            .sum()
    }

    pub fn max_sessions(&self) -> usize {
        self.max_sessions
    }

    pub fn set_limits(&mut self, max_threads: usize, max_sessions: usize) {
        self.max_threads = max_threads.max(1);
        self.max_sessions = max_sessions.max(1);
    }

    pub fn set_remote_resolver(&mut self, resolver: Option<RemoteResolver>) {
        self.remote_resolver = resolver;
    }

    /// Ensures a [`TerminalThread`] exists for `key` (restoring any saved layout on first access),
    /// updates its `folder` (if non-empty) and remote placement, and returns a shared reference.
    /// Returns `None` for an empty key.
    pub fn thread(&mut self, key: &str, folder: &str) -> Option<&TerminalThread> {
        self.ensure_thread(key, folder);
        self.threads.get(key)
    }

    /// Mutable counterpart to [`Self::thread`].
    pub fn thread_mut(&mut self, key: &str, folder: &str) -> Option<&mut TerminalThread> {
        self.ensure_thread(key, folder);
        self.threads.get_mut(key)
    }

    fn ensure_thread(&mut self, key: &str, folder: &str) -> bool {
        if key.is_empty() {
            return false;
        }
        let created = !self.threads.contains_key(key);
        if created {
            let mut thread = TerminalThread::new(key, Rc::clone(&self.host));
            if !folder.is_empty() {
                thread.set_folder(folder);
            }
            self.threads.insert(key.to_owned(), thread);
            self.order.insert(0, key.to_owned());
            if let Some(layout) = self.saved.remove(key) {
                self.saved_order.retain(|k| k != key);
                self.restore(key, &layout);
            }
            self.emit_threads_changed();
        }
        if !folder.is_empty()
            && let Some(t) = self.threads.get_mut(key)
        {
            t.set_folder(folder);
        }
        if let Some(resolver) = &self.remote_resolver {
            let remote = resolver(key);
            if let Some(t) = self.threads.get_mut(key) {
                t.set_remote(remote);
            }
        }
        true
    }

    pub fn find(&self, key: &str) -> Option<&TerminalThread> {
        self.threads.get(key)
    }

    pub fn find_mut(&mut self, key: &str) -> Option<&mut TerminalThread> {
        self.threads.get_mut(key)
    }

    /// Opens a new tab in `key`, making room across least-recently-shown idle terminals if needed.
    pub fn open_tab(&mut self, key: &str, command: &str, label: &str) -> Option<SessionHandle> {
        if !self.threads.contains_key(key) {
            return None;
        }
        let max_sessions = self.max_sessions;
        // Take the thread temporarily out of the map so `make_room` can evict idle sessions in
        // other threads without aliasing borrows.
        let mut thread = self.threads.remove(key)?;
        let session = {
            let current_in_thread = thread.session_count();
            let mut make_room =
                |pending: usize| self.make_room_excluding(key, current_in_thread + pending);
            thread.open_tab_with_limit(
                command,
                label,
                Some(RoomLimit {
                    max_sessions,
                    make_room: &mut make_room,
                }),
            )
        };
        self.threads.insert(key.to_owned(), thread);
        if session.is_some() {
            self.update_busy_for(key);
            self.emit_threads_changed();
        }
        session
    }

    /// Splits the active tab of `key`, making room across other threads' idle terminals if needed.
    pub fn split(&mut self, key: &str, orientation: Orientation) -> Option<SessionHandle> {
        if !self.threads.contains_key(key) {
            return None;
        }
        let max_sessions = self.max_sessions;
        let mut thread = self.threads.remove(key)?;
        let session = {
            let current_in_thread = thread.session_count();
            let mut make_room =
                |pending: usize| self.make_room_excluding(key, current_in_thread + pending);
            thread.split_with_limit(
                orientation,
                Some(RoomLimit {
                    max_sessions,
                    make_room: &mut make_room,
                }),
            )
        };
        self.threads.insert(key.to_owned(), thread);
        if session.is_some() {
            self.update_busy_for(key);
            self.emit_threads_changed();
        }
        session
    }

    /// Closes a specific session in `key` and notifies layout/busy watchers.
    pub fn close_session(&mut self, key: &str, session: &SessionHandle, by_user: bool) {
        if let Some(thread) = self.threads.get_mut(key) {
            thread.close_session(session, by_user);
        }
        self.update_busy_for(key);
        self.emit_threads_changed();
        self.check_settle_progress();
    }

    /// Closes tab `index` in `key`.
    pub fn close_tab(&mut self, key: &str, index: usize, by_user: bool) {
        if let Some(thread) = self.threads.get_mut(key) {
            thread.close_tab(index, by_user);
        }
        self.update_busy_for(key);
        self.emit_threads_changed();
        self.check_settle_progress();
    }

    /// Sets the active tab index of `key` and marks layouts dirty.
    pub fn set_current_tab(&mut self, key: &str, index: usize) {
        let changed = if let Some(thread) = self.threads.get_mut(key) {
            let before = thread.current_index();
            thread.set_current_index(Some(index));
            thread.current_index() != before
        } else {
            false
        };
        if changed {
            self.layout_changed();
        }
    }

    /// Marks `key` as the thread currently shown in the panel (most recently shown), enforcing
    /// `max_threads` and pruning stale empty threads.
    pub fn shown(&mut self, key: &str) {
        self.shown = key.to_owned();
        self.touch(key);
        self.enforce_thread_limit();
        self.prune();
        self.emit_threads_changed();
    }

    /// Moves `from`'s terminals to `to` (first message creating a page, or thread rename).
    /// Returns `false` if `from` does not exist, `to` is empty/same, or `to` already has
    /// terminals.
    pub fn rekey(&mut self, from: &str, to: &str) -> bool {
        if !self.threads.contains_key(from) || to.is_empty() || from == to {
            return false;
        }
        if let Some(other) = self.threads.get(to) {
            if other.session_count() > 0 {
                return false;
            }
            self.forget(to);
        }
        let Some(mut thread) = self.threads.remove(from) else {
            return false;
        };
        thread.set_key(to);
        self.threads.insert(to.to_owned(), thread);
        if let Some(slot) = self.order.iter_mut().find(|k| k.as_str() == from) {
            *slot = to.to_owned();
        } else {
            self.order.insert(0, to.to_owned());
        }
        if self.shown == from {
            self.shown = to.to_owned();
        }
        let old_len = self.busy.len();
        self.busy.retain(|k| k != from);
        if self.busy.len() != old_len {
            self.busy.push(to.to_owned());
            self.events.push(RegistryEvent::BusyKeysChanged);
            self.events.push(RegistryEvent::BusyChanged {
                key: from.to_owned(),
                busy: false,
            });
            self.events.push(RegistryEvent::BusyChanged {
                key: to.to_owned(),
                busy: true,
            });
        }
        self.emit_threads_changed();
        true
    }

    /// Closes every terminal of `key` and forgets it unless it is the currently shown thread.
    pub fn close(&mut self, key: &str) {
        if let Some(thread) = self.threads.get_mut(key) {
            thread.close_all();
        } else {
            return;
        }
        if key != self.shown {
            self.forget(key);
        } else {
            self.update_busy_for(key);
        }
        self.emit_threads_changed();
        self.check_settle_progress();
    }

    /// Ends non-busy terminals of `key`.
    pub fn close_idle(&mut self, key: &str) {
        if let Some(thread) = self.threads.get_mut(key) {
            thread.close_idle();
            self.emit_threads_changed();
            self.check_settle_progress();
        }
    }

    pub fn is_busy(&self, key: &str) -> bool {
        self.busy.iter().any(|k| k == key)
    }

    /// Hangs up on every running program across all threads without removing sessions (used on
    /// quit after `save_layouts()`).
    pub fn hang_up_all(&mut self) {
        for thread in self.threads.values() {
            for session in thread.sessions() {
                session.borrow_mut().stop();
            }
        }
    }

    /// Hangs up on every program first, then closes all sessions across all threads.
    pub fn close_all(&mut self) {
        self.hang_up_all();
        let keys: Vec<String> = self.threads.keys().cloned().collect();
        for key in keys {
            if let Some(thread) = self.threads.get_mut(&key) {
                thread.close_all();
            }
            self.update_busy_for(&key);
        }
        self.emit_threads_changed();
        self.check_settle_progress();
    }

    /// Ensures room for `pending + 1` more terminals while excluding `asking_key` from eviction.
    pub fn make_room(&mut self, asking_key: &str, pending: usize) -> bool {
        self.make_room_excluding(asking_key, pending)
    }

    /// `extra_in_asking` counts sessions already belonging to `asking_key` when `asking_key` is
    /// temporarily removed from `self.threads`, plus `pending` not-yet-inserted sessions.
    fn make_room_excluding(&mut self, asking_key: &str, extra_in_asking: usize) -> bool {
        if self.session_count() + extra_in_asking < self.max_sessions {
            return true;
        }
        let victims = self.least_recent_keys(Some(asking_key));
        for key in victims {
            let sessions = match self.threads.get(&key) {
                Some(t) => t.sessions(),
                None => continue,
            };
            for session in &sessions {
                if session.borrow().is_busy() {
                    continue;
                }
                if let Some(thread) = self.threads.get_mut(&key) {
                    thread.close_session(session, false);
                }
                if self.session_count() + extra_in_asking < self.max_sessions {
                    return true;
                }
            }
        }
        self.session_count() + extra_in_asking < self.max_sessions
    }

    // ---- Notebook events (terminalwiring.cpp) ---------------------------------------------------

    pub fn path_renamed(&mut self, old_path: &str, new_path: &str) {
        if self.threads.contains_key(old_path) {
            self.rekey(old_path, new_path);
        }
        if self.saved.contains_key(old_path) && !self.saved.contains_key(new_path) {
            if let Some(mut layout) = self.saved.remove(old_path) {
                layout.insert("key", new_path);
                self.saved.insert(new_path.to_owned(), layout);
            }
            if let Some(slot) = self.saved_order.iter_mut().find(|k| k.as_str() == old_path) {
                *slot = new_path.to_owned();
            }
            self.layout_changed();
        }
    }

    pub fn path_removed(&mut self, path: &str) {
        self.close(path);
        if self.saved.remove(path).is_some() {
            self.saved_order.retain(|k| k != path);
            self.layout_changed();
        }
    }

    pub fn archived(&mut self, path: &str, on: bool) {
        if !on {
            return;
        }
        self.close_idle(path);
        if self.saved.remove(path).is_some() {
            self.saved_order.retain(|k| k != path);
            self.layout_changed();
        }
    }

    // ---- Settling (T3 Code's stopOnSettle / runOnSettle) ----------------------------------------

    /// Settles `key`: closes sessions running any of `stop_commands`, closes idle sessions and
    /// clears saved layouts (`archived(key, true)`), and if `folder` is non-empty queues `run`
    /// scripts to execute one at a time across all threads.
    pub fn settle(
        &mut self,
        key: &str,
        stop_commands: &[&str],
        folder: &str,
        run: &[SettleScript],
    ) {
        if let Some(thread) = self.threads.get_mut(key) {
            let sessions = thread.sessions();
            for session in &sessions {
                let cmd = session.borrow().command().to_owned();
                if !cmd.is_empty() && stop_commands.iter().any(|&c| c == cmd) {
                    thread.close_session(session, false);
                }
            }
            self.update_busy_for(key);
        }
        self.archived(key, true);
        if folder.is_empty() {
            return;
        }
        for script in run {
            self.settle_queue.push_back(SettleRun {
                key: key.to_owned(),
                folder: folder.to_owned(),
                script: script.clone(),
            });
        }
        self.run_next_settle();
    }

    pub fn settle_waiting(&self) -> usize {
        self.settle_queue.len()
    }

    pub fn settle_running(&self) -> bool {
        self.settle_session
            .as_ref()
            .is_some_and(|w| w.upgrade().is_some())
    }

    fn run_next_settle(&mut self) {
        while !self.settle_running() {
            let Some(next) = self.settle_queue.pop_front() else {
                break;
            };
            self.ensure_thread(&next.key, &next.folder);
            let session = self.open_tab(&next.key, &next.script.command, &next.script.label);
            let Some(session) = session else {
                self.events.push(RegistryEvent::SettleScriptEnded {
                    key: next.key,
                    label: next.script.label,
                    exit_code: -1,
                });
                continue;
            };
            self.settle_session = Some(Rc::downgrade(&session));
            self.settle_key = next.key;
            self.settle_label = next.script.label;
            // If the session already exited synchronously (e.g. instant fake PTY), handle it now.
            if session.borrow().has_exited() {
                let code = session.borrow().exit_code();
                self.settle_ended(code);
            }
        }
    }

    fn check_settle_progress(&mut self) {
        let Some(weak) = self.settle_session.clone() else {
            return;
        };
        match weak.upgrade() {
            Some(session) => {
                let exited = session.borrow().has_exited();
                if exited {
                    let code = session.borrow().exit_code();
                    self.settle_ended(code);
                }
            }
            None => {
                // Its tab was closed or thread deleted meanwhile: advance to next queued script.
                self.settle_session = None;
                self.run_next_settle();
            }
        }
    }

    fn settle_ended(&mut self, exit_code: i32) {
        let session = self.settle_session.take().and_then(|w| w.upgrade());
        let key = std::mem::take(&mut self.settle_key);
        let label = std::mem::take(&mut self.settle_label);
        if exit_code == 0
            && let Some(session) = session
            && let Some(thread) = self.threads.get_mut(&key)
        {
            thread.close_session(&session, false);
            self.update_busy_for(&key);
            self.emit_threads_changed();
        }
        self.events.push(RegistryEvent::SettleScriptEnded {
            key,
            label,
            exit_code,
        });
        self.run_next_settle();
    }

    // ---- Layout persistence ---------------------------------------------------------------------

    /// Configures layout storage: immediately loads from `load` and keeps `save` for debounced
    /// and explicit writes.
    pub fn set_layout_storage(
        &mut self,
        load: impl FnOnce() -> Vec<u8>,
        save: Option<LayoutSaver>,
    ) {
        self.save = save;
        let bytes = load();
        if !bytes.is_empty()
            && let Ok(Value::Object(obj)) = parse(&bytes)
        {
            self.set_layouts(&obj);
        }
    }

    /// Serializes all active and un-restored thread layouts into Qt JSON (`{"threads": [...]}`).
    pub fn layouts(&self) -> Object {
        let mut threads_arr: Vec<Value> = Vec::new();
        let mut sessions = 0usize;

        for key in &self.order {
            let Some(thread) = self.threads.get(key) else {
                continue;
            };
            if thread.session_count() == 0 {
                continue;
            }
            if threads_arr.len() >= self.max_threads {
                break;
            }
            let mut tabs_arr: Vec<Value> = Vec::new();
            for group in thread.groups() {
                let mut terminals_arr: Vec<Value> = Vec::new();
                for session in group.sessions() {
                    if sessions >= self.max_sessions {
                        break;
                    }
                    let s = session.borrow();
                    let folder = if s.is_running() {
                        s.current_directory()
                    } else {
                        s.folder().to_owned()
                    };
                    let command = if s.command().is_empty() {
                        s.typed_command().to_owned()
                    } else {
                        s.command().to_owned()
                    };
                    let mut term_obj = Object::new();
                    term_obj.insert("folder", folder);
                    term_obj.insert("label", s.label());
                    term_obj.insert("command", command);
                    terminals_arr.push(Value::Object(term_obj));
                    sessions += 1;
                }
                if terminals_arr.is_empty() {
                    continue;
                }
                let sizes_arr: Vec<Value> = (0..terminals_arr.len())
                    .map(|i| Value::from(group.share(i)))
                    .collect();
                let mut tab_obj = Object::new();
                tab_obj.insert(
                    "split",
                    if group.orientation() == Orientation::Vertical {
                        "down"
                    } else {
                        "right"
                    },
                );
                tab_obj.insert("focus", group.focus_index().map_or(-1i32, |i| i as i32));
                tab_obj.insert("sizes", Value::Array(sizes_arr));
                tab_obj.insert("terminals", Value::Array(terminals_arr));
                tabs_arr.push(Value::Object(tab_obj));
            }
            if !tabs_arr.is_empty() {
                let mut thread_obj = Object::new();
                thread_obj.insert("key", key.as_str());
                thread_obj.insert(
                    "current",
                    thread.current_index().map_or(-1i32, |i| i as i32),
                );
                thread_obj.insert("tabs", Value::Array(tabs_arr));
                threads_arr.push(Value::Object(thread_obj));
            }
        }

        // Saved layouts whose threads were not opened since restart follow after active ones.
        for key in &self.saved_order {
            if threads_arr.len() >= self.max_threads {
                break;
            }
            if self
                .threads
                .get(key)
                .is_some_and(|live| live.session_count() > 0)
            {
                continue;
            }
            let Some(layout) = self.saved.get(key) else {
                continue;
            };
            let count: usize = layout.value("tabs").as_array().map_or(0, |tabs| {
                tabs.iter()
                    .map(|tab| {
                        tab.as_object()
                            .and_then(|o| o.value("terminals").as_array())
                            .map_or(0, Vec::len)
                    })
                    .sum()
            });
            if sessions + count > self.max_sessions {
                continue;
            }
            sessions += count;
            threads_arr.push(Value::Object(layout.clone()));
        }

        let mut root = Object::new();
        root.insert("threads", Value::Array(threads_arr));
        root
    }

    /// Loads sanitized layouts (skipping malformed entries and enforcing limits).
    pub fn set_layouts(&mut self, layouts: &Object) {
        self.saved.clear();
        self.saved_order.clear();
        let mut sessions = 0usize;
        let Some(threads) = layouts.value("threads").as_array() else {
            return;
        };
        for value in threads {
            let Some(thread) = value.as_object() else {
                continue;
            };
            let key = thread.value("key").to_qstring();
            if key.is_empty()
                || self.saved.contains_key(&key)
                || self.saved_order.len() >= self.max_threads
            {
                continue;
            }
            let mut tabs: Vec<Value> = Vec::new();
            if let Some(raw_tabs) = thread.value("tabs").as_array() {
                for tab_value in raw_tabs {
                    let Some(tab) = tab_value.as_object() else {
                        continue;
                    };
                    let mut terminals: Vec<Value> = Vec::new();
                    if let Some(raw_terms) = tab.value("terminals").as_array() {
                        for t in raw_terms {
                            if !t.is_object()
                                || terminals.len() >= MAX_GROUP_SESSIONS
                                || sessions >= self.max_sessions
                            {
                                continue;
                            }
                            let Some(term_obj) = t.as_object() else {
                                continue;
                            };
                            let folder = term_obj.value("folder").to_qstring();
                            let raw_label = term_obj.value("label").to_qstring();
                            let label = brulion_qt::left(&raw_label, 200).to_owned();
                            let command = term_obj.value("command").to_qstring();
                            let mut clean_term = Object::new();
                            clean_term.insert("folder", folder);
                            clean_term.insert("label", label);
                            clean_term.insert("command", command);
                            terminals.push(Value::Object(clean_term));
                            sessions += 1;
                        }
                    }
                    if terminals.is_empty() {
                        continue;
                    }
                    let mut sizes: Vec<Value> = Vec::new();
                    if let Some(raw_sizes) = tab.value("sizes").as_array() {
                        for size in raw_sizes {
                            if size.is_double()
                                && size.to_double() > 0.0
                                && sizes.len() < terminals.len()
                            {
                                sizes.push(Value::from(size.to_double()));
                            }
                        }
                    }
                    let split = if tab.value("split").to_qstring() == "down" {
                        "down"
                    } else {
                        "right"
                    };
                    let focus = tab
                        .value("focus")
                        .to_int()
                        .clamp(0, (terminals.len() - 1) as i32);
                    let mut clean_tab = Object::new();
                    clean_tab.insert("split", split);
                    clean_tab.insert("focus", focus);
                    clean_tab.insert(
                        "sizes",
                        Value::Array(if sizes.len() == terminals.len() {
                            sizes
                        } else {
                            Vec::new()
                        }),
                    );
                    clean_tab.insert("terminals", Value::Array(terminals));
                    tabs.push(Value::Object(clean_tab));
                }
            }
            if tabs.is_empty() {
                continue;
            }
            let current = thread
                .value("current")
                .to_int()
                .clamp(0, (tabs.len() - 1) as i32);
            let mut clean_thread = Object::new();
            clean_thread.insert("key", key.as_str());
            clean_thread.insert("current", current);
            clean_thread.insert("tabs", Value::Array(tabs));
            self.saved.insert(key.clone(), clean_thread);
            self.saved_order.push(key);
        }
    }

    /// Writes `layouts()` as compact JSON to storage immediately and disarms the debounce timer.
    pub fn save_layouts(&mut self) {
        self.save_timer_due_ms = None;
        if self.save.is_none() {
            return;
        }
        let json = to_json(&Value::Object(self.layouts()), JsonFormat::Compact);
        if let Some(saver) = &mut self.save {
            saver(json.as_bytes());
        }
    }

    pub fn saved_count(&self) -> usize {
        self.saved.len()
    }

    pub fn save_timer_active(&self) -> bool {
        self.save_timer_due_ms.is_some()
    }

    // ---- Polling & timers -----------------------------------------------------------------------

    /// Polls every session's PTY/remote transport, runs due timers (including the layout save
    /// timer), propagates busy state changes, and advances settle scripts.
    pub fn poll(&mut self) {
        let keys: Vec<String> = self.threads.keys().cloned().collect();
        for key in &keys {
            let sessions = match self.threads.get(key) {
                Some(t) => t.sessions(),
                None => continue,
            };
            for session in sessions {
                session.borrow_mut().poll();
            }
            if let Some(thread) = self.threads.get_mut(key) {
                thread.sync();
            }
            self.update_busy_for(key);
        }
        self.check_settle_progress();
        self.run_save_timer();
    }

    /// Runs due timers across all sessions and the layout save debounce timer.
    pub fn run_timers(&mut self) {
        let keys: Vec<String> = self.threads.keys().cloned().collect();
        for key in &keys {
            let sessions = match self.threads.get(key) {
                Some(t) => t.sessions(),
                None => continue,
            };
            for session in sessions {
                session.borrow_mut().run_timers();
            }
            if let Some(thread) = self.threads.get_mut(key) {
                thread.sync();
            }
            self.update_busy_for(key);
        }
        self.check_settle_progress();
        self.run_save_timer();
    }

    /// Earliest monotonic timestamp (ms) when any registry or session timer is due.
    pub fn next_timer_ms(&self) -> Option<u64> {
        let mut min_due = self.save_timer_due_ms;
        for thread in self.threads.values() {
            for session in thread.sessions() {
                if let Some(due) = session.borrow().next_timer_ms() {
                    min_due = Some(min_due.map_or(due, |m| m.min(due)));
                }
            }
        }
        min_due
    }

    pub fn take_events(&mut self) -> Vec<RegistryEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- Internals ------------------------------------------------------------------------------

    fn run_save_timer(&mut self) {
        let now = self.host.monotonic_ms();
        if self.save_timer_due_ms.is_some_and(|due| due <= now) {
            self.save_layouts();
        }
    }

    fn layout_changed(&mut self) {
        if self.save.is_some() {
            self.save_timer_due_ms = Some(self.host.monotonic_ms().saturating_add(SAVE_DELAY_MS));
        }
    }

    fn emit_threads_changed(&mut self) {
        self.events.push(RegistryEvent::ThreadsChanged);
        self.layout_changed();
    }

    fn touch(&mut self, key: &str) {
        if !self.threads.contains_key(key) {
            return;
        }
        self.order.retain(|k| k != key);
        self.order.insert(0, key.to_owned());
    }

    fn least_recent_keys(&self, except: Option<&str>) -> Vec<String> {
        self.order
            .iter()
            .rev()
            .filter(|k| {
                self.threads.contains_key(k.as_str())
                    && except != Some(k.as_str())
                    && k.as_str() != self.shown
            })
            .cloned()
            .collect()
    }

    fn enforce_thread_limit(&mut self) {
        let count_with_terminals = |threads: &HashMap<String, TerminalThread>| {
            threads.values().filter(|t| t.session_count() > 0).count()
        };
        if count_with_terminals(&self.threads) <= self.max_threads {
            return;
        }
        for key in self.least_recent_keys(None) {
            if let Some(thread) = self.threads.get_mut(&key)
                && thread.session_count() > 0
            {
                thread.close_idle();
            }
            if count_with_terminals(&self.threads) <= self.max_threads {
                return;
            }
        }
    }

    fn prune(&mut self) {
        let mut kept = 0usize;
        let order = self.order.clone();
        for key in order {
            let Some(thread) = self.threads.get(&key) else {
                continue;
            };
            if thread.session_count() > 0 || key == self.shown {
                continue;
            }
            if !thread.auto_open() && kept < MAX_EMPTY_THREADS {
                kept += 1;
                continue;
            }
            self.forget(&key);
        }
    }

    fn forget(&mut self, key: &str) {
        if let Some(mut thread) = self.threads.remove(key) {
            thread.close_all();
        }
        self.order.retain(|k| k != key);
        let old_len = self.busy.len();
        self.busy.retain(|k| k != key);
        if self.busy.len() != old_len {
            self.events.push(RegistryEvent::BusyKeysChanged);
            self.events.push(RegistryEvent::BusyChanged {
                key: key.to_owned(),
                busy: false,
            });
        }
    }

    fn update_busy_for(&mut self, key: &str) {
        let busy = self.threads.get(key).is_some_and(TerminalThread::is_busy);
        let was_busy = self.busy.iter().any(|k| k == key);
        if busy == was_busy {
            return;
        }
        if busy {
            self.busy.push(key.to_owned());
        } else {
            self.busy.retain(|k| k != key);
        }
        self.events.push(RegistryEvent::BusyKeysChanged);
        self.events.push(RegistryEvent::BusyChanged {
            key: key.to_owned(),
            busy,
        });
    }

    fn restore(&mut self, key: &str, layout: &Object) {
        let Some(raw_tabs) = layout.value("tabs").as_array() else {
            return;
        };
        let max_sessions = self.max_sessions;
        let Some(mut thread) = self.threads.remove(key) else {
            return;
        };
        for tab_value in raw_tabs {
            let Some(tab) = tab_value.as_object() else {
                continue;
            };
            let mut terminals: Vec<Restored> = Vec::new();
            if let Some(raw_terms) = tab.value("terminals").as_array() {
                for t in raw_terms {
                    if let Some(term_obj) = t.as_object() {
                        terminals.push(Restored {
                            folder: term_obj.value("folder").to_qstring(),
                            label: term_obj.value("label").to_qstring(),
                            command: term_obj.value("command").to_qstring(),
                        });
                    }
                }
            }
            let mut shares: Vec<f64> = Vec::new();
            if let Some(raw_sizes) = tab.value("sizes").as_array() {
                for size in raw_sizes {
                    shares.push(size.to_double());
                }
            }
            let orientation = if tab.value("split").to_qstring() == "down" {
                Orientation::Vertical
            } else {
                Orientation::Horizontal
            };
            let focus = tab.value("focus").to_int().max(0) as usize;
            let current_in_thread = thread.session_count();
            let mut make_room =
                |pending: usize| self.make_room_excluding(key, current_in_thread + pending);
            if !thread.restore_tab(
                &terminals,
                orientation,
                focus,
                &shares,
                Some(RoomLimit {
                    max_sessions,
                    make_room: &mut make_room,
                }),
            ) {
                break;
            }
        }
        let current = layout.value("current").to_int();
        if current >= 0 {
            thread.set_current_index(Some(current as usize));
        }
        self.threads.insert(key.to_owned(), thread);
    }
}
