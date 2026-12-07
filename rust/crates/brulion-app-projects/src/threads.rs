//! Code mode thread settling, snoozing, auto-settling, scratch promotion, and automatic worktree
//! cleanup (`src/app/shell/codethreads.{h,cpp}`, docs/CODE.md "Settling and snoozing").

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use brulion_chat::{Conversation, in_folder, parse as parse_chat, set_field};
use brulion_codethreads::{
    Cleanup, Facts, cleanup_of, format_time, pull_request_of, read_state, removes_idle_worktree,
    removes_worktree, set_never_auto_settle, settle as edit_settle, settles_from_inactivity,
    settles_from_pull_request, snooze as edit_snooze, snooze_end, unsettle as edit_unsettle,
    wake as edit_wake,
};
use brulion_qt::clean_path;
use brulion_tr::tr;
use jiff::civil::DateTime;

use crate::host::{ThreadFileStat, ThreadsHost};
use crate::projects::CodeProjects;

/// Default days of inactivity before a Code mode thread settles automatically.
pub const DEFAULT_AUTO_SETTLE_DAYS: i32 = 7;

/// Interval (ms) at which the host should invoke [`CodeThreads::fire_hourly_timer`] (1 hour).
pub const TIDY_INTERVAL_MS: u64 = 3_600 * 1000;

/// Current settling/snoozing state of a thread page (`CodeThreads::state`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ThreadStateView {
    /// `"yyyy-MM-dd HH:mm"` or `""`.
    pub settled: String,
    /// `"yyyy-MM-dd HH:mm"` or `""`.
    pub snoozed_until: String,
    /// True if `snoozed_until` is strictly ahead of `now`.
    pub snoozed: bool,
    /// True if `auto-settle: never` is set.
    pub never: bool,
}

/// Events emitted by [`CodeThreads`] (replacing its Qt signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeThreadsEvent {
    AutoSettleDaysChanged,
    SettledChanged {
        path: String,
        on: bool,
    },
    SnoozedChanged {
        path: String,
    },
    /// `days == 0`: settled because the thread's pull request was merged or closed.
    AutoSettled {
        paths: Vec<String>,
        days: i32,
    },
    WorktreeCleanupChanged,
    WorktreeCleaned {
        path: String,
        folder: String,
    },
    Tidied,
}

struct ThreadsState {
    projects: CodeProjects,
    host: Rc<dyn ThreadsHost>,
    auto_settle_days: i32,
    cleanup: String,
    idle_days: i32,
    tidying: usize,
    removing: HashSet<String>,
    events: Vec<CodeThreadsEvent>,
}

/// Manages settling, snoozing, auto-settling, and worktree cleanup for Code mode threads
/// (`src/app/shell/codethreads.{h,cpp}`). Cheap to clone (shared single-threaded handle).
#[derive(Clone)]
pub struct CodeThreads {
    inner: Rc<RefCell<ThreadsState>>,
}

impl std::fmt::Debug for CodeThreads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.inner.borrow();
        f.debug_struct("CodeThreads")
            .field("auto_settle_days", &s.auto_settle_days)
            .field("cleanup", &s.cleanup)
            .field("idle_days", &s.idle_days)
            .field("tidying", &s.tidying)
            .finish()
    }
}

impl CodeThreads {
    pub fn new(projects: CodeProjects, host: Rc<dyn ThreadsHost>) -> Self {
        Self {
            inner: Rc::new(RefCell::new(ThreadsState {
                projects,
                host,
                auto_settle_days: DEFAULT_AUTO_SETTLE_DAYS,
                cleanup: "never".to_owned(),
                idle_days: 0,
                tidying: 0,
                removing: HashSet::new(),
                events: Vec::new(),
            })),
        }
    }

    pub fn take_events(&self) -> Vec<CodeThreadsEvent> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }

    /// Host hook: called when the hourly timer fires.
    pub fn fire_hourly_timer(&self) {
        self.settle_untouched();
        self.tidy();
    }

    /// Host hook: called when `Workspace::ready` changes to true.
    pub fn on_ready_changed(&self) {
        let ready = self.inner.borrow().host.ready();
        if !ready {
            return;
        }
        self.settle_untouched();
        self.tidy();
    }

    fn thread_content(&self, path: &str) -> Option<String> {
        let host = Rc::clone(&self.inner.borrow().host);
        if path.is_empty() || !host.ready() || !in_folder(path) || !host.exists(path) {
            return None;
        }
        let content = host.read(path)?;
        if parse_chat(&content).project.is_empty() {
            return None;
        }
        Some(content)
    }

    fn edit(&self, path: &str, f: impl FnOnce(&str) -> String) -> bool {
        let Some(content) = self.thread_content(path) else {
            return false;
        };
        let changed = f(&content);
        if changed == content {
            return true;
        }
        let host = Rc::clone(&self.inner.borrow().host);
        host.write(path, &changed)
    }

    fn mark_settled(&self, path: &str, on: bool) -> bool {
        let now = self.inner.borrow().host.now().datetime;
        let done = self.edit(path, |c| {
            if on {
                edit_settle(c, now)
            } else {
                edit_unsettle(c)
            }
        });
        if done {
            self.inner
                .borrow_mut()
                .events
                .push(CodeThreadsEvent::SettledChanged {
                    path: path.to_owned(),
                    on,
                });
        }
        done
    }

    pub fn settle(&self, path: &str) -> bool {
        self.mark_settled(path, true)
    }

    pub fn unsettle(&self, path: &str) -> bool {
        self.mark_settled(path, false)
    }

    /// Snoozes `path` until `preset`'s resolved time; returns `""` on success or an error string.
    pub fn snooze(&self, path: &str, preset: &str) -> String {
        let now = self.inner.borrow().host.now();
        let Some(until) = snooze_end(preset, &now) else {
            return tr!(
                "brulion::shell::CodeThreads",
                "“%1” names no time ahead.",
                preset.trim()
            );
        };
        if !self.edit(path, |c| edit_snooze(c, Some(until))) {
            return tr!(
                "brulion::shell::CodeThreads",
                "This thread could not be snoozed."
            );
        }
        self.inner
            .borrow_mut()
            .events
            .push(CodeThreadsEvent::SnoozedChanged {
                path: path.to_owned(),
            });
        String::new()
    }

    pub fn wake(&self, path: &str) -> bool {
        if !self.edit(path, edit_wake) {
            return false;
        }
        self.inner
            .borrow_mut()
            .events
            .push(CodeThreadsEvent::SnoozedChanged {
                path: path.to_owned(),
            });
        true
    }

    pub fn set_never_auto_settle(&self, path: &str, never: bool) -> bool {
        self.edit(path, |c| set_never_auto_settle(c, never))
    }

    /// Promotes a scratch thread's folder into a full local project, updating its frontmatter
    /// (`project: <id>`, clearing `worktree:` and `branch:`). Returns the new project id or `""`.
    pub fn turn_into_project(&self, path: &str) -> String {
        let Some(content) = self.thread_content(path) else {
            return String::new();
        };
        let c = parse_chat(&content);
        let (projects, host) = {
            let s = self.inner.borrow();
            (s.projects.clone(), Rc::clone(&s.host))
        };
        if !CodeProjects::is_scratch(&c.project) || !projects.fs().is_dir(&c.worktree) {
            return String::new();
        }
        let id = projects.add(&c.worktree);
        if id.is_empty() {
            return String::new();
        }
        let changed = set_field(&content, "project", &id);
        let changed = set_field(&set_field(&changed, "worktree", ""), "branch", "");
        if host.write(path, &changed) {
            id
        } else {
            String::new()
        }
    }

    /// Returns the parsed settling/snoozing state of thread `path`.
    pub fn state(&self, path: &str) -> ThreadStateView {
        let content = self.thread_content(path).unwrap_or_default();
        let s = read_state(&content);
        let now = self.inner.borrow().host.now().datetime;
        ThreadStateView {
            settled: s.settled.map(format_time).unwrap_or_default(),
            snoozed_until: s.snoozed_until.map(format_time).unwrap_or_default(),
            snoozed: s.snoozed_until.is_some_and(|u| u > now),
            never: s.never_auto_settle,
        }
    }

    /// Human-readable label for when a snooze preset would end (`""` if invalid).
    pub fn snooze_label(&self, preset: &str) -> String {
        let host = Rc::clone(&self.inner.borrow().host);
        let now = host.now();
        let Some(end) = snooze_end(preset, &now) else {
            return String::new();
        };
        let time = host.format_short_time(end.time());
        if end.date() == now.date() {
            return time;
        }
        if now.date().tomorrow().ok() == Some(end.date()) {
            return tr!("brulion::shell::CodeThreads", "tomorrow %1", time);
        }
        format!("{} {time}", host.format_short_date(end.date()))
    }

    pub fn auto_settle_days(&self) -> i32 {
        self.inner.borrow().auto_settle_days
    }

    pub fn set_auto_settle_days(&self, days: i32) {
        let clean = days.max(0);
        let mut s = self.inner.borrow_mut();
        if clean == s.auto_settle_days {
            return;
        }
        s.auto_settle_days = clean;
        s.events.push(CodeThreadsEvent::AutoSettleDaysChanged);
    }

    pub fn worktree_cleanup(&self) -> String {
        self.inner.borrow().cleanup.clone()
    }

    pub fn set_worktree_cleanup(&self, cleanup: &str) {
        let value = match cleanup_of(cleanup) {
            Cleanup::Never => "never".to_owned(),
            Cleanup::Merged => "merged".to_owned(),
            Cleanup::Days(days) => days.to_string(),
        };
        let mut s = self.inner.borrow_mut();
        if value == s.cleanup {
            return;
        }
        s.cleanup = value;
        s.events.push(CodeThreadsEvent::WorktreeCleanupChanged);
    }

    pub fn worktree_idle_days(&self) -> i32 {
        self.inner.borrow().idle_days
    }

    pub fn set_worktree_idle_days(&self, days: i32) {
        let clean = days.max(0);
        let mut s = self.inner.borrow_mut();
        if clean == s.idle_days {
            return;
        }
        s.idle_days = clean;
        s.events.push(CodeThreadsEvent::WorktreeCleanupChanged);
    }

    fn last_activity(
        conversation: &Conversation,
        mtime_ms: i64,
        host: &dyn ThreadsHost,
    ) -> DateTime {
        conversation
            .messages
            .last()
            .and_then(|m| m.time)
            .unwrap_or_else(|| host.local_datetime_from_ms(mtime_ms))
    }

    fn untouched(&self, file: &ThreadFileStat) -> bool {
        let Some(content) = self.thread_content(&file.path) else {
            return false;
        };
        let conversation = parse_chat(&content);
        if conversation.messages.is_empty() {
            return false;
        }
        let (host, days) = {
            let s = self.inner.borrow();
            (Rc::clone(&s.host), s.auto_settle_days)
        };
        let facts = Facts {
            pinned: conversation.pinned,
            archived: conversation.archived,
            needs_user: false,
        };
        let last = Self::last_activity(&conversation, file.mtime_ms, host.as_ref());
        settles_from_inactivity(
            &read_state(&content),
            &facts,
            Some(last),
            host.now().datetime,
            i64::from(days),
            host.held_back(&file.path),
        )
    }

    /// Settles every thread untouched for [`Self::auto_settle_days`]; returns their paths.
    pub fn settle_untouched(&self) -> Vec<String> {
        let (days, host) = {
            let s = self.inner.borrow();
            (s.auto_settle_days, Rc::clone(&s.host))
        };
        if days <= 0 || !host.ready() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for f in host.markdown_files() {
            if in_folder(&f.path) && self.untouched(&f) && self.settle(&f.path) {
                out.push(f.path);
            }
        }
        if !out.is_empty() {
            self.inner
                .borrow_mut()
                .events
                .push(CodeThreadsEvent::AutoSettled {
                    paths: out.clone(),
                    days,
                });
        }
        out
    }

    fn last_activity_in(&self, folder: &str) -> Option<DateTime> {
        let host = Rc::clone(&self.inner.borrow().host);
        let mut last: Option<DateTime> = None;
        for path in host.threads_in(folder) {
            let content = self.thread_content(&path).unwrap_or_default();
            let c = parse_chat(&content);
            for m in c.messages {
                if let Some(t) = m.time
                    && last.is_none_or(|prev| t > prev)
                {
                    last = Some(t);
                }
            }
        }
        last
    }

    fn worktree_threads(&self) -> Vec<(String, Conversation)> {
        let (host, projects) = {
            let s = self.inner.borrow();
            (Rc::clone(&s.host), s.projects.clone())
        };
        let mut threads = Vec::new();
        for f in host.markdown_files() {
            if !in_folder(&f.path) {
                continue;
            }
            let Some(content) = self.thread_content(&f.path) else {
                continue;
            };
            let c = parse_chat(&content);
            if !c.worktree.is_empty() && !c.branch.is_empty() && projects.contains(&c.project) {
                threads.push((f.path, c));
            }
        }
        threads
    }

    /// Checks every thread with a local worktree: auto-settles merged/closed PRs and removes
    /// eligible clean worktrees. Returns the number of threads inspected.
    pub fn tidy(&self) -> usize {
        let (busy, ready, off, projects) = {
            let s = self.inner.borrow();
            (
                s.tidying > 0,
                s.host.ready(),
                s.auto_settle_days <= 0 && s.cleanup == "never" && s.idle_days <= 0,
                s.projects.clone(),
            )
        };
        if busy || !ready || off {
            return 0;
        }
        let threads = self.worktree_threads();
        let count = threads.len();
        self.inner.borrow_mut().tidying = count;
        for (path, c) in threads {
            let me = self.clone();
            let at = path.clone();
            projects.pull_request_state(&c.worktree, &c.branch, move |state| {
                me.pull_request_known(&at, &state);
            });
        }
        if count == 0 {
            self.inner
                .borrow_mut()
                .events
                .push(CodeThreadsEvent::Tidied);
        }
        count
    }

    fn pull_request_known(&self, path: &str, state: &str) {
        let Some(content) = self.thread_content(path) else {
            self.tidy_done();
            return;
        };
        let c = parse_chat(&content);
        let (days, cleanup, idle_days, host, projects) = {
            let s = self.inner.borrow();
            (
                s.auto_settle_days,
                s.cleanup.clone(),
                s.idle_days,
                Rc::clone(&s.host),
                s.projects.clone(),
            )
        };
        let facts = Facts {
            pinned: c.pinned,
            archived: c.archived,
            needs_user: false,
        };
        if days > 0
            && settles_from_pull_request(
                &read_state(&content),
                &facts,
                pull_request_of(state),
                host.held_back(path),
            )
            && self.settle(path)
        {
            self.inner
                .borrow_mut()
                .events
                .push(CodeThreadsEvent::AutoSettled {
                    paths: vec![path.to_owned()],
                    days: 0,
                });
        }
        if cleanup == "never" && idle_days <= 0 {
            self.tidy_done();
            return;
        }
        let me = self.clone();
        let path_owned = path.to_owned();
        let state_owned = state.to_owned();
        projects.worktree_changes(&c.worktree, move |changes, _, _| {
            me.changes_known(&path_owned, &state_owned, changes);
        });
    }

    fn changes_known(&self, path: &str, state: &str, changes: i32) {
        let Some(content) = self.thread_content(path) else {
            self.tidy_done();
            return;
        };
        let c = parse_chat(&content);
        let projects = self.inner.borrow().projects.clone();
        let folder_clean = clean_path(&c.worktree);
        let already_removing = self.inner.borrow().removing.contains(&folder_clean);
        if projects.fs().is_dir(&c.worktree)
            && !already_removing
            && self.removes(path, &content, &c.worktree, state, changes)
        {
            self.inner
                .borrow_mut()
                .removing
                .insert(folder_clean.clone());
            let me = self.clone();
            let path_owned = path.to_owned();
            let folder_owned = c.worktree.clone();
            let folder_key = folder_clean.clone();
            let started =
                projects.remove_worktree_with(&c.project, &c.worktree, false, move |done, _| {
                    {
                        let mut s = me.inner.borrow_mut();
                        s.removing.remove(&folder_key);
                        if done {
                            s.events.push(CodeThreadsEvent::WorktreeCleaned {
                                path: path_owned,
                                folder: folder_owned,
                            });
                        }
                    }
                    me.tidy_done();
                });
            if started {
                return;
            }
            self.inner.borrow_mut().removing.remove(&folder_clean);
        }
        self.tidy_done();
    }

    fn removes(&self, path: &str, content: &str, folder: &str, state: &str, changes: i32) -> bool {
        let (cleanup, idle_days, host) = {
            let s = self.inner.borrow();
            (s.cleanup.clone(), s.idle_days, Rc::clone(&s.host))
        };
        let now = host.now().datetime;
        removes_worktree(
            &read_state(content),
            pull_request_of(state),
            cleanup_of(&cleanup),
            now,
            i64::from(changes),
            self.others_active_in(path, folder),
        ) || removes_idle_worktree(
            self.last_activity_in(folder),
            i64::from(idle_days),
            now,
            i64::from(changes),
            host.running_in(folder),
        )
    }

    fn tidy_done(&self) {
        let mut s = self.inner.borrow_mut();
        if s.tidying > 0 {
            s.tidying -= 1;
            if s.tidying == 0 {
                s.events.push(CodeThreadsEvent::Tidied);
            }
        }
    }

    fn others_active_in(&self, path: &str, folder: &str) -> bool {
        let host = Rc::clone(&self.inner.borrow().host);
        for other in host.threads_in(folder) {
            if other == path {
                continue;
            }
            let Some(content) = self.thread_content(&other) else {
                return true;
            };
            if read_state(&content).settled.is_none() {
                return true;
            }
        }
        false
    }
}
