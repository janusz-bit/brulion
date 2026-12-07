//! Remote Code mode projects shared by the user's other computers
//! (`src/app/shell/remoteprojects.{h,cpp}`, docs/CODE.md "Threads on the phone"): fetches project
//! lists over HTTP via `brulion-acp`, caches them in device-local storage, resolves id collisions
//! (`<id>~<computer-slug>`), and forwards worktree, branch, change, diff, and git requests.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

use brulion_acp::{
    GitKind, MAX_HOST_PROJECTS, RemoteError, RemoteErrorKind, RemoteGitRequest, RemoteGitResult,
    RemoteProject, create_remote_worktree, fetch_remote_branches, fetch_remote_changes,
    fetch_remote_diff, fetch_remote_projects, is_project_id, normalize_remote_base, project_slug,
    remote_git,
};
use brulion_host::Http;
use brulion_qt::{clean_path, left};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::Url;
use brulion_tr::tr;

use crate::worktrees::BranchRow;

/// A branch row as listed by a remote computer (same shape as [`BranchRow`]).
pub type RemoteBranchRow = BranchRow;

/// A computer paired with this device (`RemoteProjects::Computer`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Computer {
    pub url: String,
    pub token: String,
    pub host: String,
}

/// A project offered by a remote computer (`RemoteProjects::Project`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteProjectEntry {
    /// This device's id (the same as `remote_id`, or `<remote_id>~<host-slug>[-n]` on collision).
    pub id: String,
    pub name: String,
    /// The project's folder on the remote computer.
    pub path: String,
    /// The remote computer's display name (or URL host).
    pub host: String,
    /// The remote computer's normalized base URL.
    pub url: String,
    /// The project's id on that computer (used in all HTTP requests to it).
    pub remote_id: String,
}

/// One changed file row returned by [`RemoteProjects::request_changes`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteChangeRow {
    pub path: String,
    pub old_path: String,
    pub change: String,
    pub letter: String,
    pub name: String,
    pub dir: String,
    pub additions: i32,
    pub deletions: i32,
    pub binary: bool,
}

/// Events emitted by [`RemoteProjects`] (replacing its Qt signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteProjectsEvent {
    Changed,
    BranchesListed {
        folder: String,
        branches: Vec<RemoteBranchRow>,
        error: String,
    },
    GitDone {
        serial: i32,
        action: String,
        ok: bool,
        message: String,
        url: String,
    },
    WorktreeCreated {
        project: String,
        folder: String,
        branch: String,
        error: String,
    },
    ChangesReady {
        serial: i32,
        changes: Vec<RemoteChangeRow>,
        truncated: bool,
        error: String,
    },
    DiffReady {
        serial: i32,
        path: String,
        old_text: String,
        new_text: String,
        binary: bool,
        too_large: bool,
        error: String,
    },
}

/// Predicate reporting project ids already taken by local projects on this device.
pub type TakenHerePredicate = Box<dyn Fn(&str) -> bool>;

type TakenPredicate = Rc<dyn Fn(&str) -> bool>;
type LoadFn = Rc<dyn Fn() -> Vec<u8>>;
type SaveFn = Rc<dyn Fn(&[u8])>;
type EventForwarder = Rc<dyn Fn(&RemoteProjectsEvent)>;

struct RemoteState {
    http: Option<Rc<dyn Http>>,
    taken_here: Option<TakenPredicate>,
    load: Option<LoadFn>,
    save: Option<SaveFn>,
    forwarder: Option<EventForwarder>,
    computers: Vec<Computer>,
    lists: HashMap<String, Vec<RemoteProject>>,
    asking: HashSet<String>,
    failed: HashSet<String>,
    loaded: bool,
    serial: i32,
    events: Vec<RemoteProjectsEvent>,
}

/// Projects shared by the user's other computers (`src/app/shell/remoteprojects.{h,cpp}`).
/// Cheap to clone (shared single-threaded handle).
#[derive(Clone)]
pub struct RemoteProjects {
    inner: Rc<RefCell<RemoteState>>,
}

impl std::fmt::Debug for RemoteProjects {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.inner.borrow();
        f.debug_struct("RemoteProjects")
            .field("computers", &s.computers.len())
            .field("loading", &!s.asking.is_empty())
            .finish()
    }
}

impl Default for RemoteProjects {
    fn default() -> Self {
        Self::new()
    }
}

fn letter_of(change: &str) -> &'static str {
    match change {
        "added" => "A",
        "deleted" => "D",
        "renamed" => "R",
        "untracked" => "U",
        "conflicted" => "C",
        _ => "M",
    }
}

fn git_request_of(kind: GitKind, worktree: &str) -> RemoteGitRequest {
    RemoteGitRequest {
        kind,
        worktree: worktree.to_owned(),
        ..RemoteGitRequest::default()
    }
}

fn base_of(url: &str) -> String {
    normalize_remote_base(url).to_string_removing(false, false, false)
}

fn host_of(computer: &Computer) -> String {
    if computer.host.is_empty() {
        Url::new(&computer.url).host()
    } else {
        computer.host.clone()
    }
}

fn error_text(computer: &Computer, error: &RemoteError) -> String {
    let host = host_of(computer);
    match error.kind {
        RemoteErrorKind::Network => tr!(
            "brulion::shell::RemoteProjects",
            "%1 cannot be reached: %2",
            host,
            error.detail
        ),
        RemoteErrorKind::Unauthorized => tr!(
            "brulion::shell::RemoteProjects",
            "This device is no longer paired with %1: pair it again in Settings → AI → AI agents.",
            host
        ),
        _ => {
            if error.detail.is_empty() {
                tr!("brulion::shell::RemoteProjects", "%1 refused it.", host)
            } else {
                tr!(
                    "brulion::shell::RemoteProjects",
                    "%1: %2",
                    host,
                    error.detail
                )
            }
        }
    }
}

impl RemoteProjects {
    pub fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(RemoteState {
                http: None,
                taken_here: None,
                load: None,
                save: None,
                forwarder: None,
                computers: Vec::new(),
                lists: HashMap::new(),
                asking: HashSet::new(),
                failed: HashSet::new(),
                loaded: false,
                serial: 0,
                events: Vec::new(),
            })),
        }
    }

    /// Sets the HTTP transport used to contact paired computers.
    pub fn set_http(&self, http: Option<Rc<dyn Http>>) {
        self.inner.borrow_mut().http = http;
    }

    /// Sets the predicate reporting ids already taken by local projects on this device.
    pub fn set_taken_here(&self, taken: Option<TakenHerePredicate>) {
        self.inner.borrow_mut().taken_here = taken.map(Rc::from);
    }

    /// Internal: registers a listener used by [`crate::CodeProjects`] to mirror `Changed`,
    /// `WorktreeCreated`, and `BranchesListed` events.
    pub(crate) fn set_forwarder(&self, forwarder: Option<EventForwarder>) {
        self.inner.borrow_mut().forwarder = forwarder;
    }

    /// Sets the storage callbacks for caching remote project lists across sessions.
    pub fn set_storage(
        &self,
        load: impl Fn() -> Vec<u8> + 'static,
        save: impl Fn(&[u8]) + 'static,
    ) {
        {
            let mut s = self.inner.borrow_mut();
            s.load = Some(Rc::new(load));
            s.save = Some(Rc::new(save));
            s.loaded = false;
        }
        self.load();
    }

    /// Re-reads the cached project lists from storage (e.g. after switching notebooks).
    pub fn reload(&self) {
        self.inner.borrow_mut().loaded = false;
        self.load();
    }

    /// Returns all pending events and clears the queue.
    pub fn take_events(&self) -> Vec<RemoteProjectsEvent> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }

    fn emit(&self, event: RemoteProjectsEvent) {
        let forwarder = {
            let mut s = self.inner.borrow_mut();
            s.events.push(event.clone());
            s.forwarder.clone()
        };
        if let Some(fwd) = forwarder {
            fwd(&event);
        }
    }

    fn load(&self) {
        let loader = {
            let s = self.inner.borrow();
            if s.loaded {
                return;
            }
            s.load.clone()
        };
        let Some(loader) = loader else {
            return;
        };
        let json = loader();
        if json.is_empty() {
            return;
        }
        let mut s = self.inner.borrow_mut();
        s.loaded = true;
        let Ok(Value::Object(all)) = parse(&json) else {
            return;
        };
        for (key, value) in all.iter() {
            let url = key.as_str();
            if s.lists.contains_key(url) {
                continue;
            }
            let mut list = Vec::new();
            for v in value.items() {
                if list.len() >= MAX_HOST_PROJECTS {
                    break;
                }
                let Some(o) = v.as_object() else {
                    continue;
                };
                let p = RemoteProject {
                    id: o.value("id").to_qstring(),
                    name: o.value("name").to_qstring(),
                    path: o.value("path").to_qstring(),
                };
                if is_project_id(&p.id) {
                    list.push(p);
                }
            }
            s.lists.insert(url.to_owned(), list);
        }
    }

    fn save(&self) {
        let (saver, bytes) = {
            let s = self.inner.borrow();
            let Some(saver) = s.save.clone() else {
                return;
            };
            let mut all = Object::new();
            for c in &s.computers {
                let mut list = Vec::new();
                if let Some(projects) = s.lists.get(&c.url) {
                    for p in projects {
                        let mut o = Object::new();
                        o.insert("id", p.id.as_str());
                        o.insert("name", p.name.as_str());
                        o.insert("path", p.path.as_str());
                        list.push(Value::Object(o));
                    }
                }
                all.insert(c.url.as_str(), Value::Array(list));
            }
            let bytes = to_json(&Value::Object(all), JsonFormat::Compact).into_bytes();
            (saver, bytes)
        };
        saver(&bytes);
    }

    /// Replaces the list of paired computers (deduplicated by normalized base URL, skipping
    /// invalid URLs or empty tokens). Triggers a refresh when changed.
    pub fn set_computers(&self, computers: &[Computer]) {
        let mut clean: Vec<Computer> = Vec::new();
        for c in computers {
            let url = base_of(&c.url);
            if url.is_empty()
                || c.token.is_empty()
                || clean.iter().any(|existing| existing.url == url)
            {
                continue;
            }
            clean.push(Computer {
                url,
                token: c.token.clone(),
                host: c.host.clone(),
            });
        }
        {
            let mut s = self.inner.borrow_mut();
            if clean == s.computers {
                return;
            }
            s.computers = clean;
            let known_urls: HashSet<String> = s.computers.iter().map(|c| c.url.clone()).collect();
            s.lists.retain(|url, _| known_urls.contains(url));
        }
        self.load();
        self.emit(RemoteProjectsEvent::Changed);
        self.refresh();
    }

    pub fn computers(&self) -> Vec<Computer> {
        self.inner.borrow().computers.clone()
    }

    pub fn loading(&self) -> bool {
        !self.inner.borrow().asking.is_empty()
    }

    /// Comma-separated names of computers that failed the last refresh (`""` when all answered).
    pub fn unreachable(&self) -> String {
        let s = self.inner.borrow();
        let names: Vec<String> = s
            .computers
            .iter()
            .filter(|c| s.failed.contains(&c.url))
            .map(host_of)
            .collect();
        names.join(", ")
    }

    /// Every paired computer's projects in the computers' order, disambiguating colliding ids as
    /// `<id>~<host-slug>[-n]`.
    pub fn projects(&self) -> Vec<RemoteProjectEntry> {
        let (computers, lists, taken_here) = {
            let s = self.inner.borrow();
            (s.computers.clone(), s.lists.clone(), s.taken_here.clone())
        };
        let mut out: Vec<RemoteProjectEntry> = Vec::new();
        let is_taken = |id: &str, out: &[RemoteProjectEntry]| -> bool {
            taken_here.as_ref().is_some_and(|f| f(id)) || out.iter().any(|q| q.id == id)
        };
        for c in &computers {
            let host = host_of(c);
            let host_slug = project_slug(&host);
            let Some(list) = lists.get(&c.url) else {
                continue;
            };
            for p in list {
                let mut id = p.id.clone();
                let mut n = 1usize;
                while is_taken(&id, &out) {
                    id = if n > 1 {
                        format!("{}~{host_slug}-{n}", p.id)
                    } else {
                        format!("{}~{host_slug}", p.id)
                    };
                    n += 1;
                }
                out.push(RemoteProjectEntry {
                    id,
                    name: p.name.clone(),
                    path: p.path.clone(),
                    host: host.clone(),
                    url: c.url.clone(),
                    remote_id: p.id.clone(),
                });
            }
        }
        out
    }

    pub fn find(&self, id: &str) -> Option<RemoteProjectEntry> {
        self.projects().into_iter().find(|p| p.id == id)
    }

    /// Returns this device's id for project `remote_id` on the computer named `host`, or `""`.
    pub fn id_on(&self, host: &str, remote_id: &str) -> String {
        self.projects()
            .into_iter()
            .find(|p| p.host == host && p.remote_id == remote_id)
            .map(|p| p.id)
            .unwrap_or_default()
    }

    /// Returns the id that project `id` has on its remote computer (falls back to `id`).
    pub fn remote_id_of(&self, id: &str) -> String {
        self.find(id)
            .map(|p| p.remote_id)
            .unwrap_or_else(|| id.to_owned())
    }

    pub fn computer_of(&self, id: &str) -> Option<Computer> {
        let project = self.find(id)?;
        let s = self.inner.borrow();
        s.computers.iter().find(|c| c.url == project.url).cloned()
    }

    /// Asks every paired computer for its project list again.
    pub fn refresh(&self) {
        self.load();
        let computers = self.inner.borrow().computers.clone();
        for c in computers {
            self.ask(&c);
        }
    }

    fn ask(&self, computer: &Computer) {
        let http = {
            let mut s = self.inner.borrow_mut();
            let Some(http) = s.http.clone() else {
                return;
            };
            if s.asking.contains(&computer.url) {
                return;
            }
            s.asking.insert(computer.url.clone());
            http
        };
        self.emit(RemoteProjectsEvent::Changed);
        let weak: Weak<RefCell<RemoteState>> = Rc::downgrade(&self.inner);
        let url = computer.url.clone();
        let base = Url::new(&url);
        fetch_remote_projects(
            http.as_ref(),
            &base,
            &computer.token,
            Box::new(move |list, error| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let handle = RemoteProjects { inner: rc };
                let known = {
                    let mut s = handle.inner.borrow_mut();
                    s.asking.remove(&url);
                    s.computers.iter().any(|c| c.url == url)
                };
                if !known {
                    handle.emit(RemoteProjectsEvent::Changed);
                    return;
                }
                {
                    let mut s = handle.inner.borrow_mut();
                    if error.failed() && error.status == 404 {
                        s.failed.remove(&url);
                        s.lists.insert(url.clone(), Vec::new());
                    } else if error.failed() {
                        log::info!(
                            target: "brulion.app",
                            "Code mode: the projects of {url} not read: {}",
                            error.detail
                        );
                        s.failed.insert(url.clone());
                    } else {
                        s.failed.remove(&url);
                        s.lists.insert(url.clone(), list);
                    }
                }
                handle.save();
                handle.emit(RemoteProjectsEvent::Changed);
            }),
        );
    }

    /// Requests a new worktree on the remote computer for project `id`.
    pub fn create_worktree(&self, id: &str, title: &str, base: &str) -> bool {
        let Some(computer) = self.computer_of(id) else {
            return false;
        };
        let Some(http) = self.inner.borrow().http.clone() else {
            return false;
        };
        let remote_id = self.remote_id_of(id);
        let weak = Rc::downgrade(&self.inner);
        let project_id = id.to_owned();
        let base_url = Url::new(&computer.url);
        let token = computer.token.clone();
        create_remote_worktree(
            http.as_ref(),
            &base_url,
            &token,
            &remote_id,
            title,
            base.trim(),
            Box::new(move |w, error| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let handle = RemoteProjects { inner: rc };
                if error.failed() {
                    handle.emit(RemoteProjectsEvent::WorktreeCreated {
                        project: project_id,
                        folder: String::new(),
                        branch: String::new(),
                        error: error_text(&computer, &error),
                    });
                } else {
                    handle.emit(RemoteProjectsEvent::WorktreeCreated {
                        project: project_id,
                        folder: w.folder,
                        branch: w.branch,
                        error: String::new(),
                    });
                }
            }),
        );
        true
    }

    /// Returns the remote project id whose remote path matches `folder`, or `""`.
    pub fn project_at(&self, folder: &str) -> String {
        let clean = clean_path(folder);
        if clean.is_empty() {
            return String::new();
        }
        self.projects()
            .into_iter()
            .find(|p| clean_path(&p.path) == clean)
            .map(|p| p.id)
            .unwrap_or_default()
    }

    /// Requests the branch list of project `id` on its remote computer.
    pub fn list_branches(&self, id: &str, folder: &str) -> bool {
        let Some(computer) = self.computer_of(id) else {
            return false;
        };
        let Some(http) = self.inner.borrow().http.clone() else {
            return false;
        };
        let remote_id = self.remote_id_of(id);
        let weak = Rc::downgrade(&self.inner);
        let folder_owned = folder.to_owned();
        let base_url = Url::new(&computer.url);
        let token = computer.token.clone();
        fetch_remote_branches(
            http.as_ref(),
            &base_url,
            &token,
            &remote_id,
            Box::new(move |list, e| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let handle = RemoteProjects { inner: rc };
                let rows: Vec<RemoteBranchRow> = list
                    .into_iter()
                    .map(|b| RemoteBranchRow {
                        name: b.name,
                        remote: b.remote,
                        current: b.current,
                        is_default: b.is_default,
                        worktree: String::new(),
                        upstream: String::new(),
                        ahead: 0,
                        behind: 0,
                    })
                    .collect();
                handle.emit(RemoteProjectsEvent::BranchesListed {
                    folder: folder_owned,
                    branches: rows,
                    error: if e.failed() {
                        error_text(&computer, &e)
                    } else {
                        String::new()
                    },
                });
            }),
        );
        true
    }

    fn next_serial(&self) -> i32 {
        let mut s = self.inner.borrow_mut();
        s.serial += 1;
        s.serial
    }

    /// Requests changed files for project `id` (optionally in `worktree`, since checkpoint `since`).
    pub fn request_changes(&self, id: &str, worktree: &str, since: &str) -> i32 {
        let serial = self.next_serial();
        let computer = self.computer_of(id);
        let http = self.inner.borrow().http.clone();
        let (Some(computer), Some(http)) = (computer, http) else {
            self.emit(RemoteProjectsEvent::ChangesReady {
                serial,
                changes: Vec::new(),
                truncated: false,
                error: tr!(
                    "brulion::shell::RemoteProjects",
                    "No computer of yours has this project."
                ),
            });
            return serial;
        };
        let remote_id = self.remote_id_of(id);
        let weak = Rc::downgrade(&self.inner);
        let base_url = Url::new(&computer.url);
        let token = computer.token.clone();
        fetch_remote_changes(
            http.as_ref(),
            &base_url,
            &token,
            &remote_id,
            worktree,
            since,
            Box::new(move |changes, truncated, error| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let handle = RemoteProjects { inner: rc };
                let rows: Vec<RemoteChangeRow> = changes
                    .into_iter()
                    .map(|r| {
                        let (dir, name) = match r.path.rfind('/') {
                            Some(slash) => {
                                (r.path[..slash].to_owned(), r.path[slash + 1..].to_owned())
                            }
                            None => (String::new(), r.path.clone()),
                        };
                        let letter = letter_of(&r.change).to_owned();
                        RemoteChangeRow {
                            path: r.path,
                            old_path: r.old_path,
                            change: r.change,
                            letter,
                            name,
                            dir,
                            additions: r.additions,
                            deletions: r.deletions,
                            binary: r.binary,
                        }
                    })
                    .collect();
                handle.emit(RemoteProjectsEvent::ChangesReady {
                    serial,
                    changes: rows,
                    truncated,
                    error: if error.failed() {
                        error_text(&computer, &error)
                    } else {
                        String::new()
                    },
                });
            }),
        );
        serial
    }

    /// Requests old and new file texts for one changed file on the remote computer.
    pub fn request_diff(
        &self,
        id: &str,
        worktree: &str,
        since: &str,
        path: &str,
        old_path: &str,
    ) -> i32 {
        let serial = self.next_serial();
        let computer = self.computer_of(id);
        let http = self.inner.borrow().http.clone();
        let (Some(computer), Some(http)) = (computer, http) else {
            self.emit(RemoteProjectsEvent::DiffReady {
                serial,
                path: path.to_owned(),
                old_text: String::new(),
                new_text: String::new(),
                binary: false,
                too_large: false,
                error: tr!(
                    "brulion::shell::RemoteProjects",
                    "No computer of yours has this project."
                ),
            });
            return serial;
        };
        let remote_id = self.remote_id_of(id);
        let weak = Rc::downgrade(&self.inner);
        let base_url = Url::new(&computer.url);
        let token = computer.token.clone();
        fetch_remote_diff(
            http.as_ref(),
            &base_url,
            &token,
            &remote_id,
            worktree,
            since,
            path,
            old_path,
            Box::new(move |d, error| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let handle = RemoteProjects { inner: rc };
                handle.emit(RemoteProjectsEvent::DiffReady {
                    serial,
                    path: d.path,
                    old_text: d.old_text,
                    new_text: d.new_text,
                    binary: d.binary,
                    too_large: d.too_large,
                    error: if error.failed() {
                        error_text(&computer, &error)
                    } else {
                        String::new()
                    },
                });
            }),
        );
        serial
    }

    // ---- Git operations on the remote computer --------------------------------------------------

    /// Extracts the first trimmed line of a commit message as the default pull request title.
    pub fn subject_of(message: &str) -> String {
        let trimmed = message.trim();
        match trimmed.find('\n') {
            Some(nl) => trimmed[..nl].trim().to_owned(),
            None => trimmed.to_owned(),
        }
    }

    fn git_finished(&self, serial: i32, action: &str, ok: bool, message: String, url: String) {
        self.emit(RemoteProjectsEvent::GitDone {
            serial,
            action: action.to_owned(),
            ok,
            message,
            url,
        });
    }

    fn ask_git(
        &self,
        serial: i32,
        id: &str,
        action: &str,
        request: &RemoteGitRequest,
        failure_template: Option<String>,
        then: impl FnOnce(RemoteGitResult) + 'static,
    ) {
        let computer = self.computer_of(id);
        let http = self.inner.borrow().http.clone();
        let (Some(computer), Some(http)) = (computer, http) else {
            self.git_finished(
                serial,
                action,
                false,
                tr!(
                    "brulion::shell::RemoteProjects",
                    "No computer of yours has this project."
                ),
                String::new(),
            );
            return;
        };
        let remote_id = self.remote_id_of(id);
        let weak = Rc::downgrade(&self.inner);
        let action_owned = action.to_owned();
        let base_url = Url::new(&computer.url);
        let token = computer.token.clone();
        remote_git(
            http.as_ref(),
            &base_url,
            &token,
            &remote_id,
            request,
            Box::new(move |result, error| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let handle = RemoteProjects { inner: rc };
                if error.failed() {
                    let why = error_text(&computer, &error);
                    let msg = match failure_template {
                        Some(template) => brulion_tr::arg(&template, &[&why]),
                        None => why,
                    };
                    handle.git_finished(serial, &action_owned, false, msg, String::new());
                    return;
                }
                then(result);
            }),
        );
    }

    /// Commits changes on the remote computer, optionally pushing and/or opening a pull request.
    #[allow(clippy::too_many_arguments)]
    pub fn commit(
        &self,
        id: &str,
        worktree: &str,
        message: &str,
        files: Vec<String>,
        push: bool,
        create_pr: bool,
        pr_title: &str,
        pr_body: &str,
        draft: bool,
    ) -> i32 {
        let serial = self.next_serial();
        let request = RemoteGitRequest {
            kind: GitKind::Commit,
            worktree: worktree.to_owned(),
            message: message.to_owned(),
            files,
            ..RemoteGitRequest::default()
        };
        if request.problem() == "bad_message" {
            self.git_finished(
                serial,
                "commit",
                false,
                tr!(
                    "brulion::shell::RemoteProjects",
                    "Write a commit message first."
                ),
                String::new(),
            );
            return serial;
        }
        let handle = self.clone();
        let id_owned = id.to_owned();
        let worktree_owned = worktree.to_owned();
        let message_owned = message.to_owned();
        let pr_title_owned = pr_title.to_owned();
        let pr_body_owned = pr_body.to_owned();
        self.ask_git(serial, id, "commit", &request, None, move |c| {
            let short_commit = left(&c.commit, 7).to_owned();
            if !push && !create_pr {
                let msg = if c.branch.is_empty() {
                    tr!(
                        "brulion::shell::RemoteProjects",
                        "Committed %1",
                        short_commit
                    )
                } else {
                    tr!(
                        "brulion::shell::RemoteProjects",
                        "Committed %1 on %2",
                        short_commit,
                        c.branch
                    )
                };
                handle.git_finished(serial, "commit", true, msg, String::new());
                return;
            }
            if !create_pr {
                let next = git_request_of(GitKind::Push, &worktree_owned);
                let after = handle.clone();
                handle.ask_git(
                    serial,
                    &id_owned,
                    "commit",
                    &next,
                    Some(tr!(
                        "brulion::shell::RemoteProjects",
                        "Committed, but the push failed: %1"
                    )),
                    move |p| {
                        after.git_finished(
                            serial,
                            "commit",
                            true,
                            tr!(
                                "brulion::shell::RemoteProjects",
                                "Committed and pushed to %1",
                                p.remote
                            ),
                            String::new(),
                        );
                    },
                );
                return;
            }
            let title = if pr_title_owned.trim().is_empty() {
                Self::subject_of(&message_owned)
            } else {
                pr_title_owned.trim().to_owned()
            };
            let next = RemoteGitRequest {
                kind: GitKind::PullRequest,
                worktree: worktree_owned,
                title,
                body: pr_body_owned,
                draft,
                ..RemoteGitRequest::default()
            };
            let after = handle.clone();
            handle.ask_git(
                serial,
                &id_owned,
                "commit",
                &next,
                Some(tr!(
                    "brulion::shell::RemoteProjects",
                    "Committed, but no pull request: %1"
                )),
                move |p| {
                    let msg = if p.number > 0 {
                        tr!(
                            "brulion::shell::RemoteProjects",
                            "Committed, pushed and opened pull request #%1",
                            p.number
                        )
                    } else {
                        tr!(
                            "brulion::shell::RemoteProjects",
                            "Committed, pushed and opened the pull request"
                        )
                    };
                    after.git_finished(serial, "commit", true, msg, p.url);
                },
            );
        });
        serial
    }

    fn ask_git_once(
        &self,
        id: &str,
        request: &RemoteGitRequest,
        words: impl FnOnce(&RemoteGitResult) -> String + 'static,
    ) -> i32 {
        let serial = self.next_serial();
        let action = RemoteGitRequest::endpoint(request.kind);
        let handle = self.clone();
        self.ask_git(serial, id, action, request, None, move |r| {
            let msg = words(&r);
            handle.git_finished(serial, action, true, msg, r.url);
        });
        serial
    }

    /// Pushes the current branch on the remote computer.
    pub fn push(&self, id: &str, worktree: &str) -> i32 {
        let request = git_request_of(GitKind::Push, worktree);
        self.ask_git_once(id, &request, |p| {
            tr!(
                "brulion::shell::RemoteProjects",
                "Pushed %1 to %2",
                p.branch,
                p.remote
            )
        })
    }

    /// Opens a pull request on the remote computer.
    pub fn create_pull_request(
        &self,
        id: &str,
        worktree: &str,
        title: &str,
        body: &str,
        base: &str,
        draft: bool,
    ) -> i32 {
        let request = RemoteGitRequest {
            kind: GitKind::PullRequest,
            worktree: worktree.to_owned(),
            title: title.trim().to_owned(),
            body: body.to_owned(),
            base: base.trim().to_owned(),
            draft,
            ..RemoteGitRequest::default()
        };
        if request.problem() == "bad_title" {
            let serial = self.next_serial();
            self.git_finished(
                serial,
                "pr",
                false,
                tr!(
                    "brulion::shell::RemoteProjects",
                    "A pull request needs a title."
                ),
                String::new(),
            );
            return serial;
        }
        self.ask_git_once(id, &request, |p| {
            if p.number > 0 {
                tr!(
                    "brulion::shell::RemoteProjects",
                    "Opened pull request #%1",
                    p.number
                )
            } else {
                tr!("brulion::shell::RemoteProjects", "Opened the pull request")
            }
        })
    }

    /// Reverts the remote worktree back to `checkpoint`.
    pub fn revert_turn(&self, id: &str, worktree: &str, checkpoint: &str) -> i32 {
        let mut request = git_request_of(GitKind::Revert, worktree);
        request.checkpoint = checkpoint.to_owned();
        self.ask_git_once(id, &request, |r| {
            let count = r.restored.len() + r.removed.len();
            tr!(
                "brulion::shell::RemoteProjects",
                "The turn was reverted: %n file(s) put back"
            )
            .replace("%n", &count.to_string())
        })
    }
}
