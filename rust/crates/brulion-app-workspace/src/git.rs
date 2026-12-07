//! `WorkspaceGit` (`src/app/shell/workspacegit.{h,cpp}`): the open notebook as a Git work tree,
//! synced through the `git` program via [`brulion_app_code::gitclient::GitClient`].

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use brulion_app_code::gitclient::{GitClient, Outcome, RepoInfo, StatusReport, args};
use brulion_app_code::runtime::{GitOptions, RunResult};
use brulion_tr::tr;

/// Events emitted by [`WorkspaceGit`] (replacing Qt signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitEvent {
    Changed,
    SyncFinished { ok: bool, message: String },
}

fn counted(text: String, n: usize) -> String {
    text.replace("%n", &n.to_string())
}

#[derive(Debug, Default)]
struct GitState {
    folder: String,
    generation: u64,
    checked: bool,
    available: bool,
    branch: String,
    changes: usize,
    ahead: i32,
    behind: i32,
    has_upstream: bool,
    busy: bool,
    last_message: String,
    last_ok: bool,
    events: Vec<GitEvent>,
}

impl GitState {
    fn new() -> Self {
        Self {
            last_ok: true,
            ..Self::default()
        }
    }
}

/// Sync controller for a notebook stored in a Git work tree.
#[derive(Clone)]
pub struct WorkspaceGit {
    client: Option<GitClient>,
    state: Rc<RefCell<GitState>>,
}

impl fmt::Debug for WorkspaceGit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.state.borrow();
        f.debug_struct("WorkspaceGit")
            .field("folder", &s.folder)
            .field("checked", &s.checked)
            .field("available", &s.available)
            .field("branch", &s.branch)
            .field("changes", &s.changes)
            .field("ahead", &s.ahead)
            .field("behind", &s.behind)
            .field("has_upstream", &s.has_upstream)
            .field("busy", &s.busy)
            .finish()
    }
}

impl Default for WorkspaceGit {
    fn default() -> Self {
        Self::new(None)
    }
}

impl WorkspaceGit {
    /// Create a controller backed by `client` (`None` where `git` cannot run, e.g. WASM/Android).
    pub fn new(client: Option<GitClient>) -> Self {
        Self {
            client,
            state: Rc::new(RefCell::new(GitState::new())),
        }
    }

    pub fn set_client(&mut self, client: Option<GitClient>) {
        self.client = client;
    }

    pub fn client(&self) -> Option<&GitClient> {
        self.client.as_ref()
    }

    pub fn attach(&self, folder: &str) {
        self.detach();
        if folder.is_empty() {
            return;
        }
        let Some(client) = self.client.clone() else {
            let mut s = self.state.borrow_mut();
            s.folder = folder.to_owned();
            s.checked = true;
            s.events.push(GitEvent::Changed);
            return;
        };
        let generation = {
            let mut s = self.state.borrow_mut();
            s.folder = folder.to_owned();
            s.generation
        };
        let me = self.clone();
        client.repository(folder, move |info: RepoInfo| {
            let matches = me.state.borrow().generation == generation;
            if !matches {
                return;
            }
            if !info.is_repo || info.bare {
                let mut s = me.state.borrow_mut();
                s.checked = true;
                s.events.push(GitEvent::Changed);
                return;
            }
            let me_done = me.clone();
            me.read_status(Some(Box::new(move || {
                let mut s = me_done.state.borrow_mut();
                if s.generation != generation {
                    return;
                }
                s.checked = true;
                s.available = true;
                s.events.push(GitEvent::Changed);
            })));
        });
    }

    pub fn detach(&self) {
        let mut s = self.state.borrow_mut();
        s.generation = s.generation.wrapping_add(1);
        s.folder.clear();
        let had = s.checked || s.available;
        s.checked = false;
        s.available = false;
        s.busy = false;
        s.has_upstream = false;
        s.branch.clear();
        s.changes = 0;
        s.ahead = 0;
        s.behind = 0;
        s.last_message.clear();
        s.last_ok = true;
        if had {
            s.events.push(GitEvent::Changed);
        }
    }

    pub fn checked(&self) -> bool {
        self.state.borrow().checked
    }

    pub fn available(&self) -> bool {
        self.state.borrow().available
    }

    pub fn branch(&self) -> String {
        self.state.borrow().branch.clone()
    }

    pub fn change_count(&self) -> usize {
        self.state.borrow().changes
    }

    pub fn ahead(&self) -> i32 {
        self.state.borrow().ahead
    }

    pub fn behind(&self) -> i32 {
        self.state.borrow().behind
    }

    pub fn has_upstream(&self) -> bool {
        self.state.borrow().has_upstream
    }

    pub fn busy(&self) -> bool {
        self.state.borrow().busy
    }

    pub fn last_message(&self) -> String {
        self.state.borrow().last_message.clone()
    }

    pub fn last_ok(&self) -> bool {
        self.state.borrow().last_ok
    }

    pub fn take_events(&self) -> Vec<GitEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    /// The message of a commit of `count` notes made by Sync.
    pub fn default_message(&self, count: usize) -> String {
        let n = count.max(1);
        counted(
            tr!(
                "brulion::shell::WorkspaceGit",
                "Update %n note(s) from Brulion"
            ),
            n,
        )
    }

    /// One translated status line describing the work tree.
    pub fn status_text(&self) -> String {
        let s = self.state.borrow();
        if !s.available {
            return String::new();
        }
        if s.busy {
            return tr!("brulion::shell::WorkspaceGit", "Syncing with Git…");
        }
        let mut parts = Vec::new();
        if s.changes > 0 {
            parts.push(counted(
                tr!("brulion::shell::WorkspaceGit", "%n change(s) not committed"),
                s.changes,
            ));
        }
        if s.ahead > 0 {
            parts.push(counted(
                tr!("brulion::shell::WorkspaceGit", "%n commit(s) to push"),
                s.ahead as usize,
            ));
        }
        if s.behind > 0 {
            parts.push(counted(
                tr!("brulion::shell::WorkspaceGit", "%n commit(s) to pull"),
                s.behind as usize,
            ));
        }
        if parts.is_empty() {
            tr!(
                "brulion::shell::WorkspaceGit",
                "Up to date on “%1”",
                &s.branch
            )
        } else {
            parts.join(" · ")
        }
    }

    /// Re-read the work tree's status (branch, changes, ahead / behind).
    pub fn refresh(&self) {
        if self.available() {
            self.read_status(None);
        }
    }

    /// Commit every change (`message`, or a default when empty), pull/rebase, and push.
    pub fn sync(&self, message: &str) {
        {
            let mut s = self.state.borrow_mut();
            if !s.available || s.busy {
                return;
            }
            s.busy = true;
            s.events.push(GitEvent::Changed);
        }
        let me = self.clone();
        let msg = message.to_owned();
        self.read_status(Some(Box::new(move || {
            me.commit_step(msg);
        })));
    }

    fn read_status(&self, then: Option<Box<dyn FnOnce()>>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let (folder, generation) = {
            let s = self.state.borrow();
            (s.folder.clone(), s.generation)
        };
        let me = self.clone();
        client.status(&folder, move |report: StatusReport| {
            {
                let mut s = me.state.borrow_mut();
                if s.generation != generation {
                    return;
                }
                if report.ok {
                    let b = &report.status.branch;
                    s.branch = b.head.clone();
                    s.changes = report.changes.len();
                    s.ahead = b.ahead as i32;
                    s.behind = b.behind as i32;
                    s.has_upstream = !b.upstream.is_empty();
                    s.events.push(GitEvent::Changed);
                }
            }
            if let Some(cb) = then {
                cb();
            }
        });
    }

    fn commit_step(&self, message: String) {
        let (changes, folder, generation) = {
            let s = self.state.borrow();
            (s.changes, s.folder.clone(), s.generation)
        };
        if changes == 0 {
            self.remote_step();
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let trimmed = message.trim();
        let text = if trimmed.is_empty() {
            self.default_message(changes)
        } else {
            trimmed.to_owned()
        };
        let me = self.clone();
        client.commit_all(&folder, &text, move |outcome: Outcome| {
            if me.state.borrow().generation != generation {
                return;
            }
            if !outcome.ok {
                me.finish(false, outcome.message);
                return;
            }
            me.remote_step();
        });
    }

    fn remote_step(&self) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let (folder, generation) = {
            let s = self.state.borrow();
            (s.folder.clone(), s.generation)
        };
        let read_only = GitOptions {
            read_only: true,
            ..GitOptions::default()
        };
        let me = self.clone();
        let client_fetch = client.clone();
        client.git(
            &folder,
            &args(["remote"]),
            &read_only,
            move |result: RunResult| {
                if me.state.borrow().generation != generation {
                    return;
                }
                let out = brulion_qt::from_utf8(&result.out);
                if !result.ok() || out.trim().is_empty() {
                    me.finish(
                        true,
                        tr!(
                            "brulion::shell::WorkspaceGit",
                            "Committed. This repository has no remote to send it to."
                        ),
                    );
                    return;
                }
                let folder_fetch = me.state.borrow().folder.clone();
                let me_fetch = me.clone();
                client_fetch.fetch(&folder_fetch, move |fetched: Outcome| {
                    if me_fetch.state.borrow().generation != generation {
                        return;
                    }
                    if !fetched.ok {
                        me_fetch.finish(false, fetched.message);
                        return;
                    }
                    let me_pull = me_fetch.clone();
                    me_fetch.read_status(Some(Box::new(move || {
                        me_pull.pull_step();
                    })));
                });
            },
        );
    }

    fn pull_step(&self) {
        let (behind, ahead, folder, generation) = {
            let s = self.state.borrow();
            (s.behind, s.ahead, s.folder.clone(), s.generation)
        };
        if behind == 0 {
            self.push_step();
            return;
        }
        if ahead > 0 {
            self.rebase_step();
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let me = self.clone();
        client.pull(&folder, move |outcome: Outcome| {
            if me.state.borrow().generation != generation {
                return;
            }
            if !outcome.ok {
                me.finish(false, outcome.message);
                return;
            }
            let me_push = me.clone();
            me.read_status(Some(Box::new(move || {
                me_push.push_step();
            })));
        });
    }

    fn rebase_step(&self) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let (folder, generation) = {
            let s = self.state.borrow();
            (s.folder.clone(), s.generation)
        };
        let me = self.clone();
        let client_abort = client.clone();
        client.git(
            &folder,
            &args(["rebase", "--quiet", "@{upstream}"]),
            &GitOptions::default(),
            move |result: RunResult| {
                if me.state.borrow().generation != generation {
                    return;
                }
                if result.ok() {
                    let me_push = me.clone();
                    me.read_status(Some(Box::new(move || {
                        me_push.push_step();
                    })));
                    return;
                }
                let folder_abort = me.state.borrow().folder.clone();
                let me_abort = me.clone();
                client_abort.git(
                    &folder_abort,
                    &args(["rebase", "--abort"]),
                    &GitOptions::default(),
                    move |_| {
                        if me_abort.state.borrow().generation != generation {
                            return;
                        }
                        me_abort.read_status(None);
                        me_abort.finish(
                            false,
                            tr!(
                                "brulion::shell::WorkspaceGit",
                                "A note changed on both sides: merge them in a Git program, then Sync again. Your commit is kept."
                            ),
                        );
                    },
                );
            },
        );
    }

    fn push_step(&self) {
        let (ahead, has_upstream, folder, generation) = {
            let s = self.state.borrow();
            (s.ahead, s.has_upstream, s.folder.clone(), s.generation)
        };
        if ahead == 0 && has_upstream {
            self.finish(true, tr!("brulion::shell::WorkspaceGit", "Up to date."));
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let me = self.clone();
        client.push(&folder, move |outcome: Outcome| {
            if me.state.borrow().generation != generation {
                return;
            }
            let me_done = me.clone();
            me.read_status(Some(Box::new(move || {
                let message = if outcome.ok {
                    tr!("brulion::shell::WorkspaceGit", "Synced with Git.")
                } else {
                    outcome.message
                };
                me_done.finish(outcome.ok, message);
            })));
        });
    }

    fn finish(&self, ok: bool, message: String) {
        let mut s = self.state.borrow_mut();
        s.busy = false;
        s.last_ok = ok;
        s.last_message = message.clone();
        log::info!(
            target: "brulion.sync",
            "Git: {} ({})",
            if ok { "synced" } else { "failed" },
            message
        );
        s.events.push(GitEvent::Changed);
        s.events.push(GitEvent::SyncFinished { ok, message });
    }
}
