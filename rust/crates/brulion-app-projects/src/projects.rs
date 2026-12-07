//! Code mode's project registry, settings persistence, scripts merging, `t3.json` watching/polling,
//! and deleted-thread undo (`src/app/shell/codeprojects.{h,cpp}`, docs/CODE.md).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_acp::project_slug;
use brulion_app_code::gitclient::GitClient;
use brulion_app_code::runtime::Runner;
use brulion_codeai::{BranchNaming, MAX_BRANCH_INSTRUCTIONS};
use brulion_gitcli::{CloneProgress, is_valid_branch_name};
use brulion_host::{Clock, Spawner};
use brulion_qt::{clean_path, dir_file_path, eq_ignoring_case, graphemes, left, simplified};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_tr::tr;
use brulion_util::unicode::{is_space, to_lower};
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

use crate::clones::HostedRepoRow;
use crate::config::{
    Config, MAX_CONFIG_BYTES, config_stamp, file_url_from_local_path, local_path_from_input,
    parse_config, preview_url_of,
};
use crate::host::{
    BranchNamer, Launcher, ProjectsCodeFs, ProjectsFs, Restorer, file_name, paths_equal,
};
use crate::remote::{RemoteProjects, RemoteProjectsEvent};
use crate::worktrees::{BranchRow, WorktreeRow};

/// Maximum number of local projects kept on one device (T3 Code's limit).
pub const MAX_PROJECTS: usize = 100;

/// Maximum number of scripts per project (T3 Code's limit).
pub const MAX_SCRIPTS: usize = 50;

/// Built-in pseudo-project id for threads without a project (T3 Code's scratch threads).
pub const SCRATCH_ID: &str = "scratch";

/// Built-in pseudo-project id for notebook conversations in Agenci (never kept, never in `list()`).
pub const NOTES_ID: &str = ":notes";

/// How long `create_worktree` waits for the AI branch namer before falling back to the title slug.
pub const BRANCH_NAME_TIMEOUT_MS: u64 = 20_000;

/// Default network timeout (ms) for git fetch, submodule update, and `gh` calls.
pub(crate) const DEFAULT_NETWORK_TIMEOUT_MS: u64 = 180_000;

/// Default clone timeout (ms) matching `gitcli::Client`.
pub(crate) const DEFAULT_CLONE_TIMEOUT_MS: u64 = 600_000;

/// Allowed T3 Code script icon names.
pub(crate) const T3_ICONS: [&str; 6] = ["play", "test", "lint", "configure", "build", "debug"];

/// A project script ("action" in T3 Code; `CodeProjects::Script`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Script {
    pub name: String,
    pub command: String,
    /// One of `"play"`, `"test"`, `"lint"`, `"configure"`, `"build"`, `"debug"`.
    pub icon: String,
    /// Portable keyboard shortcut text (`""` for none).
    pub shortcut: String,
    /// Runs in a terminal when a new worktree is created (`runOnWorktreeCreate`).
    pub on_worktree: bool,
    /// First message waits for this setup script to finish (`async: false` in `t3.json`).
    pub wait: bool,
    /// Stops its terminal when the thread settles (`stopOnSettle`).
    pub stop_on_settle: bool,
    /// Runs in the thread's worktree when the thread settles (`runOnSettle`).
    pub run_on_settle: bool,
    /// Served `http`/`https` URL (`""` for none).
    pub preview_url: String,
    /// Opens `preview_url` automatically when the script runs.
    pub auto_open_preview: bool,
}

/// A local project registered on this device (`CodeProjects::Project`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    /// Device-local scripts (`t3.json` scripts are merged on top by [`CodeProjects::scripts`]).
    pub scripts: Vec<Script>,
    pub pinned: bool,
    /// User-chosen single-grapheme icon (`""` for none).
    pub icon: String,
    /// Default agent/partner id for new threads (`""` for device default).
    pub agent: String,
    /// Default thread environment (`""`, `"local"`, or `"worktree"`).
    pub env: String,
}

/// One script row as returned by [`CodeProjects::scripts`] and [`CodeProjects::setup_scripts`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptRow {
    pub id: String,
    pub name: String,
    pub command: String,
    pub icon: String,
    pub icon_name: String,
    pub shortcut: String,
    pub run_on_worktree_create: bool,
    pub wait: bool,
    pub stop_on_settle: bool,
    pub run_on_settle: bool,
    pub preview_url: String,
    pub auto_open_preview: bool,
    /// `"device"` or `"t3json"`.
    pub source: String,
    /// True if this device script overrides a `t3.json` script of the same name.
    pub overrides: bool,
}

/// One project row as returned by [`CodeProjects::list`] and [`CodeProjects::project`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProjectRow {
    pub id: String,
    pub name: String,
    pub path: String,
    pub exists: bool,
    pub pinned: bool,
    pub icon: String,
    pub icon_url: String,
    pub agent: String,
    pub env: String,
    pub new_thread_env: String,
    pub scripts: Vec<ScriptRow>,
    pub config: bool,
    pub config_error: String,
    pub remote: bool,
    pub host: String,
    pub remote_path: String,
    pub scratch: bool,
}

/// Events emitted by [`CodeProjects`] (replacing its Qt signals and watcher/timer requests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeProjectsEvent {
    Changed,
    EditorsChanged,
    WorktreeCreated {
        project: String,
        folder: String,
        branch: String,
        error: String,
    },
    WorktreesListed {
        project: String,
        worktrees: Vec<WorktreeRow>,
        error: String,
    },
    BranchesListed {
        folder: String,
        branches: Vec<BranchRow>,
        error: String,
    },
    BranchSwitched {
        folder: String,
        branch: String,
        ok: bool,
        message: String,
    },
    PullRequestCheckedOut {
        project: String,
        number: i32,
        folder: String,
        branch: String,
        title: String,
        error: String,
    },
    ThreadDropped {
        path: String,
    },
    WorktreeChecked {
        folder: String,
        changes: i32,
        branch: String,
        error: String,
    },
    SubmodulesFailed {
        folder: String,
        message: String,
    },
    WorktreeRemoved {
        folder: String,
        ok: bool,
        message: String,
    },
    WorktreeRestored {
        folder: String,
        ok: bool,
        message: String,
    },
    ClonesChanged,
    Cloned {
        folder: String,
        project: String,
        error: String,
        cancelled: bool,
    },
    RepositoriesListed {
        repositories: Vec<HostedRepoRow>,
        error: String,
    },
    /// The set of project directories and `t3.json` files the host should watch for changes.
    WatchConfigs(Vec<String>),
}

pub(crate) struct UndoEntry {
    pub(crate) trash: Vec<String>,
    pub(crate) project: String,
    pub(crate) folder: String,
    pub(crate) branch: String,
    pub(crate) removed: bool,
}

pub(crate) struct CloneEntry {
    pub(crate) folder: String,
    pub(crate) source: String,
    pub(crate) url: String,
    pub(crate) name: String,
    pub(crate) running: bool,
    pub(crate) retried: bool,
    pub(crate) cancelled: bool,
    pub(crate) existed: bool,
    pub(crate) progress: CloneProgress,
    pub(crate) error: String,
}

pub(crate) struct NamerWait {
    pub(crate) over: bool,
    pub(crate) stop: Option<Box<dyn FnOnce()>>,
}

pub(crate) struct PendingNamer {
    pub(crate) id: u64,
    pub(crate) deadline_ms: u64,
    pub(crate) wait: Rc<RefCell<NamerWait>>,
    pub(crate) timeout_cb: Option<Box<dyn FnOnce()>>,
}

type LoadFn = Rc<dyn Fn() -> Vec<u8>>;
type SaveFn = Rc<dyn Fn(&[u8])>;

pub(crate) struct ProjectsState {
    pub(crate) fs: Arc<dyn ProjectsFs>,
    pub(crate) clock: Rc<dyn Clock>,
    pub(crate) runner: Rc<Runner>,
    pub(crate) git: GitClient,
    pub(crate) launcher: Option<Rc<dyn Launcher>>,
    pub(crate) projects: Vec<Project>,
    pub(crate) remote: Option<RemoteProjects>,
    pub(crate) configs: HashMap<String, Config>,
    pub(crate) worktrees_root: String,
    pub(crate) clones_root: String,
    pub(crate) scratch_root: String,
    pub(crate) editor: String,
    pub(crate) preferred_editor: String,
    pub(crate) branch_prefix: String,
    pub(crate) semantic_branches: bool,
    pub(crate) branch_instructions: String,
    pub(crate) deleted_worktrees: String,
    pub(crate) new_thread_env: String,
    pub(crate) thread_sort: String,
    pub(crate) load: Option<LoadFn>,
    pub(crate) save: Option<SaveFn>,
    pub(crate) restore: Option<Rc<Restorer>>,
    pub(crate) namer: Option<Rc<BranchNamer>>,
    pub(crate) namer_timeout_ms: u64,
    pub(crate) next_namer_id: u64,
    pub(crate) pending_namers: Vec<PendingNamer>,
    pub(crate) file_watching: bool,
    pub(crate) watched_paths: Vec<String>,
    pub(crate) config_seen: HashMap<String, String>,
    pub(crate) config_due: Vec<String>,
    pub(crate) config_timer_active: bool,
    pub(crate) config_poll_active: bool,
    pub(crate) config_reads: usize,
    pub(crate) drops: HashMap<String, (Vec<String>, String)>,
    pub(crate) found_editors: Vec<(String, String)>,
    pub(crate) scanned: bool,
    pub(crate) editor_paths: Vec<String>,
    pub(crate) undos: HashMap<i32, UndoEntry>,
    pub(crate) clones: Vec<CloneEntry>,
    pub(crate) clone_timer_active: bool,
    pub(crate) repositories: Vec<HostedRepoRow>,
    pub(crate) listing_repositories: bool,
    pub(crate) network_timeout_ms: u64,
    pub(crate) clone_timeout_ms: u64,
    pub(crate) events: Vec<CodeProjectsEvent>,
}

/// Code mode's project registry, worktree/branch/PR manager, cloner, `t3.json` reader, and editor
/// launcher (`src/app/shell/codeprojects.{h,cpp}`). Cheap to clone (shared single-threaded handle).
#[derive(Clone)]
pub struct CodeProjects {
    pub(crate) inner: Rc<RefCell<ProjectsState>>,
}

impl std::fmt::Debug for CodeProjects {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.inner.borrow();
        f.debug_struct("CodeProjects")
            .field("projects", &s.projects.len())
            .field("clones", &s.clones.len())
            .finish()
    }
}

/// Slugifies `text` using [`brulion_acp::project_slug`] (lowercase ASCII letters, digits, dashes;
/// Polish diacritics stripped; at most 40 chars; `"project"` fallback).
pub fn slug(text: &str) -> String {
    project_slug(text)
}

/// [`slug`] without its `"project"` fallback: returns `""` when nothing of `text` survives.
pub fn slug_or_empty(text: &str) -> String {
    let out = project_slug(text);
    if out == "project" && project_slug(&format!("{text} x")) == "x" {
        String::new()
    } else {
        out
    }
}

/// Cleans a project emoji/icon to a single grapheme cluster (at most 16 UTF-16 code units),
/// returning `""` for control or whitespace characters.
pub fn clean_icon(icon: &str) -> String {
    let trimmed = icon.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let first = graphemes(trimmed).next().unwrap_or(trimmed);
    let clean = left(first, 16);
    match clean.chars().next() {
        None => String::new(),
        Some(c) if c.general_category() == GeneralCategory::Control || is_space(c) => String::new(),
        Some(_) => clean.to_owned(),
    }
}

/// Maps a T3 Code icon name to Brulion's icon name (`"play"` for unknown names).
pub fn icon_of(t3_icon: &str) -> &'static str {
    match t3_icon {
        "test" => "circle-check",
        "lint" => "list-checks",
        "configure" => "sliders-horizontal",
        "build" => "layers",
        "debug" => "eye",
        _ => "play",
    }
}

/// Reads and cleans a [`Script`] from a JSON object (`CodeProjects::scriptFromMap`).
pub fn script_from_json(o: &Object) -> Script {
    let on_worktree = o.value("runOnWorktreeCreate").to_bool();
    let preview_url = preview_url_of(&o.value("previewUrl").to_qstring());
    Script {
        name: left(&simplified(&o.value("name").to_qstring()), 60).to_owned(),
        command: left(o.value("command").to_qstring().trim(), 4000).to_owned(),
        icon: o.value("icon").to_qstring().trim().to_owned(),
        shortcut: left(o.value("shortcut").to_qstring().trim(), 40).to_owned(),
        on_worktree,
        wait: on_worktree && o.value("wait").to_bool(),
        stop_on_settle: o.value("stopOnSettle").to_bool(),
        run_on_settle: o.value("runOnSettle").to_bool(),
        auto_open_preview: !preview_url.is_empty() && o.value("autoOpenPreview").to_bool(),
        preview_url,
    }
}

/// Serializes a [`Script`] to a JSON object matching C++'s storage format (`CodeProjects::scriptToMap`).
pub fn script_to_json(s: &Script) -> Object {
    let mut o = Object::new();
    o.insert("name", s.name.as_str());
    o.insert("command", s.command.as_str());
    o.insert("icon", s.icon.as_str());
    if !s.shortcut.is_empty() {
        o.insert("shortcut", s.shortcut.as_str());
    }
    if s.on_worktree {
        o.insert("runOnWorktreeCreate", true);
    }
    if s.wait {
        o.insert("wait", true);
    }
    if s.stop_on_settle {
        o.insert("stopOnSettle", true);
    }
    if s.run_on_settle {
        o.insert("runOnSettle", true);
    }
    if !s.preview_url.is_empty() {
        o.insert("previewUrl", s.preview_url.as_str());
    }
    if s.auto_open_preview {
        o.insert("autoOpenPreview", true);
    }
    o
}

/// Merges device scripts with `t3.json` scripts (`CodeProjects::mergeScripts`).
///
/// Each pair is `(script, source)` where `source` is `"override"`, `"device"`, or `"t3json"`.
pub fn merge_scripts(device: &[Script], file: &[Script]) -> Vec<(Script, &'static str)> {
    let mut out: Vec<(Script, &'static str)> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for s in device {
        let overrides = file.iter().any(|f| eq_ignoring_case(&f.name, &s.name));
        out.push((s.clone(), if overrides { "override" } else { "device" }));
        names.push(to_lower(&s.name));
    }
    for s in file {
        let lowered = to_lower(&s.name);
        if names.contains(&lowered) || out.len() >= MAX_SCRIPTS {
            continue;
        }
        names.push(lowered);
        out.push((s.clone(), "t3json"));
    }
    out
}

impl CodeProjects {
    /// Creates a new [`CodeProjects`] over the lent filesystem, clock, process spawner, and
    /// optional detached editor/folder launcher.
    pub fn new(
        fs: Arc<dyn ProjectsFs>,
        clock: Rc<dyn Clock>,
        spawner: Rc<dyn Spawner>,
        launcher: Option<Rc<dyn Launcher>>,
    ) -> Self {
        let runner = Runner::new(spawner, Rc::clone(&clock));
        let code_fs = Arc::new(ProjectsCodeFs(Arc::clone(&fs)));
        let git = GitClient::new(Rc::clone(&runner), code_fs, "", "");
        Self {
            inner: Rc::new(RefCell::new(ProjectsState {
                fs,
                clock,
                runner,
                git,
                launcher,
                projects: Vec::new(),
                remote: None,
                configs: HashMap::new(),
                worktrees_root: String::new(),
                clones_root: String::new(),
                scratch_root: String::new(),
                editor: String::new(),
                preferred_editor: String::new(),
                branch_prefix: "brulion/".to_owned(),
                semantic_branches: false,
                branch_instructions: String::new(),
                deleted_worktrees: "ask".to_owned(),
                new_thread_env: String::new(),
                thread_sort: "activity".to_owned(),
                load: None,
                save: None,
                restore: None,
                namer: None,
                namer_timeout_ms: BRANCH_NAME_TIMEOUT_MS,
                next_namer_id: 1,
                pending_namers: Vec::new(),
                file_watching: true,
                watched_paths: Vec::new(),
                config_seen: HashMap::new(),
                config_due: Vec::new(),
                config_timer_active: false,
                config_poll_active: false,
                config_reads: 0,
                drops: HashMap::new(),
                found_editors: Vec::new(),
                scanned: false,
                editor_paths: Vec::new(),
                undos: HashMap::new(),
                clones: Vec::new(),
                clone_timer_active: false,
                repositories: Vec::new(),
                listing_repositories: false,
                network_timeout_ms: DEFAULT_NETWORK_TIMEOUT_MS,
                clone_timeout_ms: DEFAULT_CLONE_TIMEOUT_MS,
                events: Vec::new(),
            })),
        }
    }

    /// Returns the underlying filesystem handle.
    pub fn fs(&self) -> Arc<dyn ProjectsFs> {
        Arc::clone(&self.inner.borrow().fs)
    }

    /// Runs completed process callbacks and deferred operations; returns how many ran.
    pub fn poll(&self) -> usize {
        let runner = Rc::clone(&self.inner.borrow().runner);
        runner.poll()
    }

    /// Enforces timeouts on running processes and pending AI branch-namer requests.
    pub fn tick(&self) {
        let runner = Rc::clone(&self.inner.borrow().runner);
        runner.tick();
        self.fire_namer_timeouts();
    }

    /// Returns all pending events and clears the queue.
    pub fn take_events(&self) -> Vec<CodeProjectsEvent> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }

    /// Cleans up any clones still running (stops git processes and removes newly created folders,
    /// matching `~CodeProjects()`).
    pub fn shutdown(&self) {
        let (remote, running_folders, runner, fs) = {
            let mut s = self.inner.borrow_mut();
            let remote = s.remote.take();
            let running: Vec<(String, bool)> = s
                .clones
                .iter()
                .filter(|c| c.running)
                .map(|c| (c.folder.clone(), c.existed))
                .collect();
            (remote, running, Rc::clone(&s.runner), Arc::clone(&s.fs))
        };
        if let Some(remote) = remote {
            remote.set_taken_here(None);
            remote.set_forwarder(None);
        }
        for (folder, existed) in running_folders {
            runner.stop(&format!("clone:{folder}"));
            if !existed {
                fs.remove_dir_all(&folder);
            }
        }
    }

    pub fn is_scratch(id: &str) -> bool {
        id == SCRATCH_ID
    }

    pub fn is_notes(id: &str) -> bool {
        id == NOTES_ID
    }

    pub fn notes_id(&self) -> &'static str {
        NOTES_ID
    }

    pub fn set_storage(
        &self,
        load: impl Fn() -> Vec<u8> + 'static,
        save: impl Fn(&[u8]) + 'static,
    ) {
        {
            let mut s = self.inner.borrow_mut();
            s.load = Some(Rc::new(load));
            s.save = Some(Rc::new(save));
        }
        self.load_state();
    }

    pub fn set_restorer(&self, restore: impl Fn(&[String]) + 'static) {
        self.inner.borrow_mut().restore = Some(Rc::new(Box::new(restore)));
    }

    /// Attaches (or detaches) a [`RemoteProjects`] instance whose projects appear after local ones.
    pub fn set_remote(&self, remote: Option<RemoteProjects>) {
        let old = {
            let mut s = self.inner.borrow_mut();
            s.remote.take()
        };
        if let Some(old_remote) = old {
            old_remote.set_taken_here(None);
            old_remote.set_forwarder(None);
        }
        if let Some(ref new_remote) = remote {
            let weak_taken: Weak<RefCell<ProjectsState>> = Rc::downgrade(&self.inner);
            new_remote.set_taken_here(Some(Box::new(move |id: &str| {
                if Self::is_scratch(id) {
                    return true;
                }
                weak_taken
                    .upgrade()
                    .is_some_and(|rc| rc.borrow().projects.iter().any(|p| p.id == id))
            })));
            let weak_fwd: Weak<RefCell<ProjectsState>> = Rc::downgrade(&self.inner);
            new_remote.set_forwarder(Some(Rc::new(move |ev: &RemoteProjectsEvent| {
                let Some(rc) = weak_fwd.upgrade() else {
                    return;
                };
                match ev {
                    RemoteProjectsEvent::Changed => {
                        rc.borrow_mut().events.push(CodeProjectsEvent::Changed);
                    }
                    RemoteProjectsEvent::WorktreeCreated {
                        project,
                        folder,
                        branch,
                        error,
                    } => {
                        rc.borrow_mut()
                            .events
                            .push(CodeProjectsEvent::WorktreeCreated {
                                project: project.clone(),
                                folder: folder.clone(),
                                branch: branch.clone(),
                                error: error.clone(),
                            });
                    }
                    RemoteProjectsEvent::BranchesListed {
                        folder,
                        branches,
                        error,
                    } => {
                        rc.borrow_mut()
                            .events
                            .push(CodeProjectsEvent::BranchesListed {
                                folder: folder.clone(),
                                branches: branches.clone(),
                                error: error.clone(),
                            });
                    }
                    _ => {}
                }
            })));
        }
        let mut s = self.inner.borrow_mut();
        s.remote = remote;
        s.events.push(CodeProjectsEvent::Changed);
    }

    pub fn remote(&self) -> Option<RemoteProjects> {
        self.inner.borrow().remote.clone()
    }

    pub fn is_remote(&self, id: &str) -> bool {
        let (has_local, remote) = {
            let s = self.inner.borrow();
            (s.projects.iter().any(|p| p.id == id), s.remote.clone())
        };
        !has_local && remote.is_some_and(|r| r.find(id).is_some())
    }

    /// Local projects in the user's storage order (pinned projects not reordered first).
    pub fn projects(&self) -> Vec<Project> {
        self.inner.borrow().projects.clone()
    }

    pub(crate) fn index_of(&self, id: &str) -> Option<usize> {
        self.inner.borrow().projects.iter().position(|p| p.id == id)
    }

    fn displayed(&self) -> Vec<Project> {
        let s = self.inner.borrow();
        let mut out = Vec::with_capacity(s.projects.len());
        out.extend(s.projects.iter().filter(|p| p.pinned).cloned());
        out.extend(s.projects.iter().filter(|p| !p.pinned).cloned());
        out
    }

    /// All projects in display order: pinned local projects, unpinned local projects, remote
    /// projects whose ids do not collide with local ones, and the built-in scratch project last.
    pub fn list(&self) -> Vec<ProjectRow> {
        let displayed = self.displayed();
        let mut out = Vec::new();
        for p in &displayed {
            if let Some(row) = self.project(&p.id) {
                out.push(row);
            }
        }
        let remote = self.inner.borrow().remote.clone();
        if let Some(remote) = remote {
            for r in remote.projects() {
                if self.index_of(&r.id).is_none()
                    && let Some(row) = self.project(&r.id)
                {
                    out.push(row);
                }
            }
        }
        out.push(self.scratch_project());
        out
    }

    /// Number of real projects (local plus non-colliding remote projects; excludes scratch).
    pub fn count(&self) -> usize {
        let (local_count, remote) = {
            let s = self.inner.borrow();
            (s.projects.len(), s.remote.clone())
        };
        let mut n = local_count;
        if let Some(remote) = remote {
            for r in remote.projects() {
                if self.index_of(&r.id).is_none() {
                    n += 1;
                }
            }
        }
        n
    }

    pub(crate) fn scratch_project(&self) -> ProjectRow {
        ProjectRow {
            id: SCRATCH_ID.to_owned(),
            name: self.name_of(SCRATCH_ID),
            path: self.scratch_root(),
            exists: true,
            new_thread_env: "worktree".to_owned(),
            scratch: true,
            ..ProjectRow::default()
        }
    }

    /// Returns the display row for project `id`, or `None` if unknown.
    pub fn project(&self, id: &str) -> Option<ProjectRow> {
        if Self::is_scratch(id) {
            return Some(self.scratch_project());
        }
        let local = {
            let s = self.inner.borrow();
            s.projects.iter().find(|p| p.id == id).cloned().map(|p| {
                (
                    p,
                    s.configs.get(id).cloned().unwrap_or_default(),
                    Arc::clone(&s.fs),
                )
            })
        };
        if let Some((p, c, fs)) = local {
            let icon_url = if c.icon_path.is_empty() {
                String::new()
            } else {
                file_url_from_local_path(&c.icon_path)
            };
            return Some(ProjectRow {
                id: p.id.clone(),
                name: p.name,
                exists: fs.is_dir(&p.path),
                path: p.path,
                pinned: p.pinned,
                icon: p.icon,
                icon_url,
                agent: p.agent,
                env: p.env,
                new_thread_env: self.new_thread_env(id),
                scripts: self.scripts(id),
                config: c.found && c.error.is_empty(),
                config_error: c.error,
                remote: false,
                host: String::new(),
                remote_path: String::new(),
                scratch: false,
            });
        }
        let remote = self.inner.borrow().remote.clone();
        if let Some(remote) = remote
            && let Some(r) = remote.find(id)
        {
            return Some(ProjectRow {
                id: r.id,
                name: r.name,
                path: String::new(),
                exists: false,
                scripts: Vec::new(),
                remote: true,
                host: r.host,
                remote_path: r.path,
                ..ProjectRow::default()
            });
        }
        None
    }

    pub fn folder_of(&self, id: &str) -> String {
        if Self::is_scratch(id) {
            return self.scratch_root();
        }
        let s = self.inner.borrow();
        s.projects
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.path.clone())
            .unwrap_or_default()
    }

    pub fn name_of(&self, id: &str) -> String {
        if Self::is_scratch(id) {
            return tr!("brulion::shell::CodeProjects", "No project");
        }
        let (local_name, remote) = {
            let s = self.inner.borrow();
            (
                s.projects
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.name.clone()),
                s.remote.clone(),
            )
        };
        if let Some(name) = local_name {
            return name;
        }
        if let Some(remote) = remote
            && let Some(r) = remote.find(id)
        {
            return r.name;
        }
        String::new()
    }

    pub fn contains(&self, id: &str) -> bool {
        Self::is_scratch(id) || self.index_of(id).is_some() || self.is_remote(id)
    }

    /// Returns the project id owning `folder` (either its root folder or a worktree under
    /// `worktrees_root`), or `""`.
    pub fn project_of_folder(&self, folder: &str) -> String {
        let clean = clean_path(folder);
        if clean.is_empty() || clean == "." {
            return String::new();
        }
        {
            let s = self.inner.borrow();
            for p in &s.projects {
                if clean_path(&p.path) == clean {
                    return p.id.clone();
                }
            }
        }
        let root = format!("{}/", clean_path(&self.worktrees_root()));
        if let Some(rest) = clean.strip_prefix(&root) {
            let id = rest.split('/').next().unwrap_or("");
            if self.contains(id) {
                return id.to_owned();
            }
        }
        String::new()
    }

    fn free_id(&self, base: &str) -> String {
        let s = self.inner.borrow();
        let mut id = base.to_owned();
        let mut n = 2usize;
        while s.projects.iter().any(|p| p.id == id) || Self::is_scratch(&id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    }

    /// Adds `folder` (path or `file:` URL) as a local project, returning its id (`""` if not a
    /// directory or at [`MAX_PROJECTS`]). Returns the existing id if already registered.
    pub fn add(&self, folder: &str) -> String {
        let raw = local_path_from_input(folder);
        let fs = Arc::clone(&self.inner.borrow().fs);
        if raw.is_empty() || !fs.is_dir(&raw) {
            return String::new();
        }
        let path = clean_path(&fs.absolute_path(&raw));
        {
            let s = self.inner.borrow();
            for p in &s.projects {
                if paths_equal(fs.as_ref(), &clean_path(&p.path), &path) {
                    return p.id.clone();
                }
            }
            if s.projects.len() >= MAX_PROJECTS {
                return String::new();
            }
        }
        let mut name = file_name(&path).to_owned();
        if name.is_empty() {
            name = path.clone();
        }
        let id = self.free_id(&slug(&name));
        let p = Project {
            id: id.clone(),
            name,
            path,
            ..Project::default()
        };
        self.inner.borrow_mut().projects.push(p);
        self.read_config(&id);
        self.watch_configs();
        self.save_state();
        id
    }

    pub fn remove(&self, id: &str) {
        {
            let mut s = self.inner.borrow_mut();
            let Some(i) = s.projects.iter().position(|p| p.id == id) else {
                return;
            };
            s.projects.remove(i);
            s.configs.remove(id);
            s.config_seen.remove(id);
        }
        self.watch_configs();
        self.save_state();
    }

    pub fn rename(&self, id: &str, name: &str) {
        let clean = left(&simplified(name), 80).to_owned();
        if clean.is_empty() {
            return;
        }
        {
            let mut s = self.inner.borrow_mut();
            let Some(p) = s.projects.iter_mut().find(|p| p.id == id) else {
                return;
            };
            if p.name == clean {
                return;
            }
            p.name = clean;
        }
        self.save_state();
    }

    /// Moves project `id` to `index` in `list()`, clamped within its pinned or unpinned section.
    pub fn move_project(&self, id: &str, index: usize) {
        let mut shown = self.displayed();
        let Some(from) = shown.iter().position(|p| p.id == id) else {
            return;
        };
        let pinned = shown.iter().filter(|p| p.pinned).count();
        let (first, last) = if shown[from].pinned {
            (0, pinned.saturating_sub(1))
        } else {
            (pinned, shown.len().saturating_sub(1))
        };
        let to = index.clamp(first, last);
        if from == to {
            return;
        }
        let item = shown.remove(from);
        shown.insert(to, item);
        self.inner.borrow_mut().projects = shown;
        self.save_state();
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) {
        {
            let mut s = self.inner.borrow_mut();
            let Some(p) = s.projects.iter_mut().find(|p| p.id == id) else {
                return;
            };
            if p.pinned == pinned {
                return;
            }
            p.pinned = pinned;
        }
        self.save_state();
    }

    pub fn set_icon(&self, id: &str, icon: &str) {
        let clean = clean_icon(icon);
        {
            let mut s = self.inner.borrow_mut();
            let Some(p) = s.projects.iter_mut().find(|p| p.id == id) else {
                return;
            };
            if p.icon == clean {
                return;
            }
            p.icon = clean;
        }
        self.save_state();
    }

    pub fn set_defaults(&self, id: &str, agent: &str, env: &str) {
        let clean_env = if env == "local" || env == "worktree" {
            env.to_owned()
        } else {
            String::new()
        };
        let clean_agent = left(agent.trim(), 200).to_owned();
        {
            let mut s = self.inner.borrow_mut();
            let Some(p) = s.projects.iter_mut().find(|p| p.id == id) else {
                return;
            };
            if p.agent == clean_agent && p.env == clean_env {
                return;
            }
            p.agent = clean_agent;
            p.env = clean_env;
        }
        self.save_state();
    }

    /// Resolves where a new thread of project `id` runs: project setting -> device default ->
    /// `t3.json`'s `defaultThreadEnvMode` -> `"local"` (scratch always returns `"worktree"`).
    pub fn new_thread_env(&self, id: &str) -> String {
        if Self::is_scratch(id) {
            return "worktree".to_owned();
        }
        let s = self.inner.borrow();
        if let Some(p) = s.projects.iter().find(|p| p.id == id)
            && !p.env.is_empty()
        {
            return p.env.clone();
        }
        if !s.new_thread_env.is_empty() {
            return s.new_thread_env.clone();
        }
        let from_file = s
            .configs
            .get(id)
            .map(|c| c.default_thread_env_mode.as_str())
            .unwrap_or("");
        if from_file.is_empty() {
            "local".to_owned()
        } else {
            from_file.to_owned()
        }
    }

    /// Replaces the device-local scripts for project `id`, cleaning, deduplicating by
    /// case-insensitive name, and capping at [`MAX_SCRIPTS`].
    pub fn set_scripts(&self, id: &str, scripts: &[Script]) {
        let mut out: Vec<Script> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for raw in scripts {
            // Re-run through the same normalization rules as `scriptFromMap`.
            let mut s = script_from_json(&script_to_json(raw));
            if s.command.is_empty() {
                continue;
            }
            if s.name.is_empty() {
                s.name = left(&simplified(&s.command), 60).to_owned();
            }
            if !T3_ICONS.contains(&s.icon.as_str()) {
                s.icon = "play".to_owned();
            }
            let lowered = to_lower(&s.name);
            if names.contains(&lowered) {
                continue;
            }
            names.push(lowered);
            out.push(s);
            if out.len() >= MAX_SCRIPTS {
                break;
            }
        }
        {
            let mut state = self.inner.borrow_mut();
            let Some(p) = state.projects.iter_mut().find(|p| p.id == id) else {
                return;
            };
            if p.scripts == out {
                return;
            }
            p.scripts = out;
        }
        self.save_state();
    }

    /// Returns merged scripts for project `id` (device scripts first, then non-overridden `t3.json`
    /// scripts), each with a unique slug id.
    pub fn scripts(&self, id: &str) -> Vec<ScriptRow> {
        let (device, file) = {
            let s = self.inner.borrow();
            let Some(p) = s.projects.iter().find(|p| p.id == id) else {
                return Vec::new();
            };
            let file = s
                .configs
                .get(id)
                .map(|c| c.scripts.clone())
                .unwrap_or_default();
            (p.scripts.clone(), file)
        };
        let mut out = Vec::new();
        let mut ids: Vec<String> = Vec::new();
        for (s, source) in merge_scripts(&device, &file) {
            let base = slug(&s.name);
            let mut sid = base.clone();
            let mut n = 2usize;
            while ids.contains(&sid) {
                sid = format!("{base}-{n}");
                n += 1;
            }
            ids.push(sid.clone());
            let icon_name = icon_of(&s.icon).to_owned();
            out.push(ScriptRow {
                id: sid,
                name: s.name,
                command: s.command,
                icon: s.icon,
                icon_name,
                shortcut: s.shortcut,
                run_on_worktree_create: s.on_worktree,
                wait: s.wait,
                stop_on_settle: s.stop_on_settle,
                run_on_settle: s.run_on_settle,
                preview_url: s.preview_url,
                auto_open_preview: s.auto_open_preview,
                source: if source == "t3json" {
                    "t3json".to_owned()
                } else {
                    "device".to_owned()
                },
                overrides: source == "override",
            });
        }
        out
    }

    pub fn setup_scripts(&self, id: &str) -> Vec<ScriptRow> {
        self.scripts(id)
            .into_iter()
            .filter(|s| s.run_on_worktree_create)
            .collect()
    }

    pub fn setup_count(&self, id: &str) -> usize {
        self.setup_scripts(id).len()
    }

    pub fn setup_list(&self, id: &str, field: &str, waited: bool) -> Vec<String> {
        self.setup_scripts(id)
            .into_iter()
            .filter(|s| s.wait == waited)
            .map(|s| script_row_field(&s, field))
            .collect()
    }

    pub fn script_field(&self, id: &str, script_id: &str, field: &str) -> String {
        self.scripts(id)
            .into_iter()
            .find(|s| s.id == script_id)
            .map(|s| script_row_field(&s, field))
            .unwrap_or_default()
    }

    pub fn script_icon(&self, t3_icon: &str) -> &'static str {
        icon_of(t3_icon)
    }

    // ---- t3.json config management --------------------------------------------------------------

    pub fn config(&self, id: &str) -> Config {
        self.inner
            .borrow()
            .configs
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn config_reads(&self) -> usize {
        self.inner.borrow().config_reads
    }

    pub fn watched_config_paths(&self) -> usize {
        self.inner.borrow().watched_paths.len()
    }

    pub fn watched_paths(&self) -> Vec<String> {
        self.inner.borrow().watched_paths.clone()
    }

    pub fn set_file_watching(&self, on: bool) {
        self.inner.borrow_mut().file_watching = on;
        self.watch_configs();
    }

    pub fn config_timer_active(&self) -> bool {
        self.inner.borrow().config_timer_active
    }

    pub fn config_poll_active(&self) -> bool {
        self.inner.borrow().config_poll_active
    }

    pub(crate) fn read_config(&self, id: &str) {
        let (folder, fs) = {
            let s = self.inner.borrow();
            let folder = s
                .projects
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.path.clone())
                .unwrap_or_default();
            (folder, Arc::clone(&s.fs))
        };
        if folder.is_empty() {
            self.inner.borrow_mut().configs.remove(id);
            return;
        }
        let stamp = config_stamp(fs.as_ref(), &folder);
        let file = dir_file_path(&folder, "t3.json");
        let parsed = if !fs.is_file(&file) {
            Config::default()
        } else if let Some(bytes) = fs.read_bytes(&file, MAX_CONFIG_BYTES + 1) {
            parse_config(&bytes, &folder, fs.as_ref())
        } else {
            Config::default()
        };
        let mut s = self.inner.borrow_mut();
        s.config_seen.insert(id.to_owned(), stamp);
        s.config_reads += 1;
        s.configs.insert(id.to_owned(), parsed);
    }

    pub fn reload_config(&self, id: &str) {
        let before = self.config(id);
        self.read_config(id);
        let after = self.config(id);
        if after != before {
            self.inner
                .borrow_mut()
                .events
                .push(CodeProjectsEvent::Changed);
        }
    }

    /// Host hook: called every [`crate::CONFIG_POLL_MS`] while [`Self::config_poll_active`] is true.
    pub fn poll_configs(&self) {
        let (projects, fs) = {
            let s = self.inner.borrow();
            (
                s.projects
                    .iter()
                    .map(|p| (p.id.clone(), p.path.clone()))
                    .collect::<Vec<_>>(),
                Arc::clone(&s.fs),
            )
        };
        let mut s = self.inner.borrow_mut();
        for (id, path) in projects {
            let stamp = config_stamp(fs.as_ref(), &path);
            if let Some(seen) = s.config_seen.get(&id)
                && *seen != stamp
                && !s.config_due.contains(&id)
            {
                s.config_due.push(id.clone());
                s.config_timer_active = true;
            }
            s.config_seen.insert(id, stamp);
        }
    }

    /// Host hook: called when the file watcher reports a change at `path`.
    pub fn config_changed(&self, path: &str) {
        let is_file = path.ends_with("/t3.json");
        let folder = clean_path(&if is_file {
            crate::host::parent_dir(path)
        } else {
            path.to_owned()
        });
        let fs = Arc::clone(&self.inner.borrow().fs);
        let mut s = self.inner.borrow_mut();
        let matching: Vec<String> = s
            .projects
            .iter()
            .filter(|p| clean_path(&p.path) == folder)
            .map(|p| p.id.clone())
            .collect();
        for id in matching {
            let found = s.configs.get(&id).is_some_and(|c| c.found);
            if !is_file && fs.is_file(&dir_file_path(&folder, "t3.json")) == found {
                continue;
            }
            if !s.config_due.contains(&id) {
                s.config_due.push(id);
            }
            s.config_timer_active = true;
        }
    }

    /// Host hook: called when the 250 ms config debounce timer fires.
    pub fn fire_config_timer(&self) {
        let due = {
            let mut s = self.inner.borrow_mut();
            s.config_timer_active = false;
            std::mem::take(&mut s.config_due)
        };
        let mut any = false;
        for id in due {
            let before = self.config(&id);
            self.read_config(&id);
            let after = self.config(&id);
            if after != before {
                any = true;
            }
        }
        self.watch_configs();
        if any {
            self.inner
                .borrow_mut()
                .events
                .push(CodeProjectsEvent::Changed);
        }
    }

    pub(crate) fn watch_configs(&self) {
        let (empty, watching, projects, fs) = {
            let mut s = self.inner.borrow_mut();
            let empty = s.projects.is_empty();
            s.config_poll_active = !empty;
            (
                empty,
                s.file_watching,
                s.projects
                    .iter()
                    .map(|p| p.path.clone())
                    .collect::<Vec<_>>(),
                Arc::clone(&s.fs),
            )
        };
        let wanted = if !watching || empty {
            Vec::new()
        } else {
            let mut out = Vec::new();
            for path in projects {
                if !fs.is_dir(&path) {
                    continue;
                }
                let dir = clean_path(&path);
                out.push(dir);
                let file = dir_file_path(&path, "t3.json");
                if fs.is_file(&file) {
                    out.push(file);
                }
            }
            out
        };
        let mut s = self.inner.borrow_mut();
        if s.watched_paths != wanted {
            s.watched_paths = wanted.clone();
            s.events.push(CodeProjectsEvent::WatchConfigs(wanted));
        }
    }

    // ---- Device settings ------------------------------------------------------------------------

    pub fn worktrees_root(&self) -> String {
        let s = self.inner.borrow();
        if s.worktrees_root.is_empty() {
            dir_file_path(&s.fs.home_dir(), ".brulion/worktrees")
        } else {
            s.worktrees_root.clone()
        }
    }

    pub fn set_worktrees_root(&self, root: &str) {
        let mut clean = local_path_from_input(root);
        if !clean.is_empty() {
            clean = clean_path(&clean);
        }
        {
            let mut s = self.inner.borrow_mut();
            if clean == s.worktrees_root {
                return;
            }
            s.worktrees_root = clean;
        }
        self.save_state();
    }

    pub fn scratch_root(&self) -> String {
        let s = self.inner.borrow();
        if s.scratch_root.is_empty() {
            dir_file_path(&s.fs.home_dir(), ".brulion/scratch")
        } else {
            s.scratch_root.clone()
        }
    }

    pub fn set_scratch_root(&self, root: &str) {
        self.inner.borrow_mut().scratch_root = root.to_owned();
    }

    pub fn editor_command(&self) -> String {
        self.inner.borrow().editor.clone()
    }

    pub fn set_editor_command(&self, command: &str) {
        let clean = command.trim().to_owned();
        {
            let mut s = self.inner.borrow_mut();
            if clean == s.editor {
                return;
            }
            s.editor = clean;
        }
        self.save_state();
        self.inner
            .borrow_mut()
            .events
            .push(CodeProjectsEvent::EditorsChanged);
    }

    pub fn branch_prefix(&self) -> String {
        self.inner.borrow().branch_prefix.clone()
    }

    pub fn set_branch_prefix(&self, prefix: &str) {
        let clean = prefix.trim().to_owned();
        if !clean.is_empty() && !is_valid_branch_name(&format!("{clean}x")) {
            return;
        }
        {
            let mut s = self.inner.borrow_mut();
            if clean == s.branch_prefix {
                return;
            }
            s.branch_prefix = clean;
        }
        self.save_state();
    }

    pub fn semantic_branches(&self) -> bool {
        self.inner.borrow().semantic_branches
    }

    pub fn set_semantic_branches(&self, on: bool) {
        {
            let mut s = self.inner.borrow_mut();
            if on == s.semantic_branches {
                return;
            }
            s.semantic_branches = on;
        }
        self.save_state();
    }

    pub fn branch_instructions(&self) -> String {
        self.inner.borrow().branch_instructions.clone()
    }

    pub fn set_branch_instructions(&self, text: &str) {
        let clean = left(text.trim(), MAX_BRANCH_INSTRUCTIONS).to_owned();
        {
            let mut s = self.inner.borrow_mut();
            if clean == s.branch_instructions {
                return;
            }
            s.branch_instructions = clean;
        }
        self.save_state();
    }

    pub fn branch_naming(&self) -> BranchNaming {
        let s = self.inner.borrow();
        BranchNaming {
            semantic: s.semantic_branches,
            instructions: s.branch_instructions.clone(),
        }
    }

    pub fn deleted_worktrees(&self) -> String {
        self.inner.borrow().deleted_worktrees.clone()
    }

    pub fn set_deleted_worktrees(&self, policy: &str) {
        let clean = if policy == "delete" || policy == "keep" {
            policy.to_owned()
        } else {
            "ask".to_owned()
        };
        {
            let mut s = self.inner.borrow_mut();
            if clean == s.deleted_worktrees {
                return;
            }
            s.deleted_worktrees = clean;
        }
        self.save_state();
    }

    pub fn new_thread_env_default(&self) -> String {
        self.inner.borrow().new_thread_env.clone()
    }

    pub fn set_new_thread_env_default(&self, env: &str) {
        let clean = if env == "local" || env == "worktree" {
            env.to_owned()
        } else {
            String::new()
        };
        {
            let mut s = self.inner.borrow_mut();
            if clean == s.new_thread_env {
                return;
            }
            s.new_thread_env = clean;
        }
        self.save_state();
    }

    pub fn thread_sort(&self) -> String {
        self.inner.borrow().thread_sort.clone()
    }

    pub fn set_thread_sort(&self, sort: &str) {
        let clean = if sort == "created" {
            "created".to_owned()
        } else {
            "activity".to_owned()
        };
        {
            let mut s = self.inner.borrow_mut();
            if clean == s.thread_sort {
                return;
            }
            s.thread_sort = clean;
        }
        self.save_state();
    }

    // ---- Deleted thread Undo --------------------------------------------------------------------

    pub fn keep_undo(
        &self,
        toast: i32,
        trash_paths: Vec<String>,
        id: &str,
        folder: &str,
        branch: &str,
        removed: bool,
    ) {
        if toast <= 0 {
            return;
        }
        self.inner.borrow_mut().undos.insert(
            toast,
            UndoEntry {
                trash: trash_paths,
                project: id.to_owned(),
                folder: folder.to_owned(),
                branch: branch.to_owned(),
                removed,
            },
        );
    }

    pub fn undo(&self, toast: i32) {
        let (entry, restore) = {
            let mut s = self.inner.borrow_mut();
            (s.undos.remove(&toast), s.restore.clone())
        };
        let Some(u) = entry else {
            return;
        };
        if let Some(restore) = restore
            && !u.trash.is_empty()
        {
            restore(&u.trash);
        }
        if u.removed && !u.folder.is_empty() && !u.branch.is_empty() {
            self.restore_worktree(&u.project, &u.folder, &u.branch);
        }
    }

    pub fn forget_undo(&self, toast: i32) {
        self.inner.borrow_mut().undos.remove(&toast);
    }

    // ---- Persistence (R8: byte-compatible JSON) -------------------------------------------------

    fn load_state(&self) {
        let loader = self.inner.borrow().load.clone();
        let bytes = loader.map(|f| f()).unwrap_or_default();
        let all = match parse(&bytes) {
            Ok(Value::Object(o)) => o,
            _ => Object::new(),
        };

        let mut projects: Vec<Project> = Vec::new();
        for v in all.value("projects").items() {
            let Some(o) = v.as_object() else {
                continue;
            };
            let raw_id = o.value("id").to_qstring();
            let id = slug(&raw_id);
            let mut name = left(&simplified(&o.value("name").to_qstring()), 80).to_owned();
            let path = o.value("path").to_qstring();
            if raw_id.is_empty() || path.is_empty() || projects.iter().any(|p| p.id == id) {
                continue;
            }
            if name.is_empty() {
                name = id.clone();
            }
            let mut scripts = Vec::new();
            let mut names = Vec::new();
            for sv in o.value("scripts").items() {
                if scripts.len() >= MAX_SCRIPTS {
                    break;
                }
                let Some(so) = sv.as_object() else {
                    continue;
                };
                let mut s = script_from_json(so);
                if s.command.is_empty() {
                    continue;
                }
                if s.name.is_empty() {
                    s.name = left(&simplified(&s.command), 60).to_owned();
                }
                if !T3_ICONS.contains(&s.icon.as_str()) {
                    s.icon = "play".to_owned();
                }
                let lowered = to_lower(&s.name);
                if names.contains(&lowered) {
                    continue;
                }
                names.push(lowered);
                scripts.push(s);
            }
            let env_raw = o.value("env").to_qstring();
            let env = if env_raw == "local" || env_raw == "worktree" {
                env_raw
            } else {
                String::new()
            };
            projects.push(Project {
                id,
                name,
                path,
                scripts,
                pinned: o.value("pinned").to_bool(),
                icon: clean_icon(&o.value("icon").to_qstring()),
                agent: left(&o.value("agent").to_qstring(), 200).to_owned(),
                env,
            });
            if projects.len() >= MAX_PROJECTS {
                break;
            }
        }

        let mut branch_prefix = if all.contains_key("branchPrefix") {
            all.value("branchPrefix").to_qstring()
        } else {
            "brulion/".to_owned()
        };
        if !branch_prefix.is_empty() && !is_valid_branch_name(&format!("{branch_prefix}x")) {
            branch_prefix = "brulion/".to_owned();
        }
        let deleted = all.value("deletedWorktrees").to_qstring();
        let deleted_worktrees = if deleted == "delete" || deleted == "keep" {
            deleted
        } else {
            "ask".to_owned()
        };
        let env = all.value("newThreadEnv").to_qstring();
        let new_thread_env = if env == "local" || env == "worktree" {
            env
        } else {
            String::new()
        };
        let thread_sort = if all.value("threadSort").to_qstring() == "created" {
            "created".to_owned()
        } else {
            "activity".to_owned()
        };

        let ids: Vec<String> = projects.iter().map(|p| p.id.clone()).collect();
        {
            let mut s = self.inner.borrow_mut();
            s.projects = projects;
            s.worktrees_root = all.value("worktreesRoot").to_qstring();
            s.clones_root = all.value("clonesRoot").to_qstring();
            s.editor = all.value("editor").to_qstring();
            s.preferred_editor = all.value("preferredEditor").to_qstring();
            s.branch_prefix = branch_prefix;
            s.semantic_branches = all.value("semanticBranches").to_bool();
            s.branch_instructions = left(
                &all.value("branchInstructions").to_qstring(),
                MAX_BRANCH_INSTRUCTIONS,
            )
            .to_owned();
            s.deleted_worktrees = deleted_worktrees;
            s.new_thread_env = new_thread_env;
            s.thread_sort = thread_sort;
            s.configs.clear();
        }
        for id in ids {
            self.read_config(&id);
        }
        self.watch_configs();
        let mut s = self.inner.borrow_mut();
        s.events.push(CodeProjectsEvent::Changed);
        s.events.push(CodeProjectsEvent::EditorsChanged);
    }

    pub(crate) fn save_state(&self) {
        let (saver, bytes) = {
            let s = self.inner.borrow();
            let mut projects = Vec::with_capacity(s.projects.len());
            for p in &s.projects {
                let scripts: Vec<Value> = p
                    .scripts
                    .iter()
                    .map(|sc| Value::Object(script_to_json(sc)))
                    .collect();
                let mut o = Object::new();
                o.insert("id", p.id.as_str());
                o.insert("name", p.name.as_str());
                o.insert("path", p.path.as_str());
                if !scripts.is_empty() {
                    o.insert("scripts", Value::Array(scripts));
                }
                if p.pinned {
                    o.insert("pinned", true);
                }
                if !p.icon.is_empty() {
                    o.insert("icon", p.icon.as_str());
                }
                if !p.agent.is_empty() {
                    o.insert("agent", p.agent.as_str());
                }
                if !p.env.is_empty() {
                    o.insert("env", p.env.as_str());
                }
                projects.push(Value::Object(o));
            }
            let mut all = Object::new();
            all.insert("projects", Value::Array(projects));
            if !s.worktrees_root.is_empty() {
                all.insert("worktreesRoot", s.worktrees_root.as_str());
            }
            if !s.clones_root.is_empty() {
                all.insert("clonesRoot", s.clones_root.as_str());
            }
            if !s.editor.is_empty() {
                all.insert("editor", s.editor.as_str());
            }
            if !s.preferred_editor.is_empty() {
                all.insert("preferredEditor", s.preferred_editor.as_str());
            }
            if s.branch_prefix != "brulion/" {
                all.insert("branchPrefix", s.branch_prefix.as_str());
            }
            if s.semantic_branches {
                all.insert("semanticBranches", true);
            }
            if !s.branch_instructions.is_empty() {
                all.insert("branchInstructions", s.branch_instructions.as_str());
            }
            if s.deleted_worktrees != "ask" {
                all.insert("deletedWorktrees", s.deleted_worktrees.as_str());
            }
            if !s.new_thread_env.is_empty() {
                all.insert("newThreadEnv", s.new_thread_env.as_str());
            }
            if s.thread_sort != "activity" {
                all.insert("threadSort", s.thread_sort.as_str());
            }
            let bytes = to_json(&Value::Object(all), JsonFormat::Compact).into_bytes();
            (s.save.clone(), bytes)
        };
        if let Some(saver) = saver {
            saver(&bytes);
        }
        self.inner
            .borrow_mut()
            .events
            .push(CodeProjectsEvent::Changed);
    }
}

fn script_row_field(row: &ScriptRow, field: &str) -> String {
    match field {
        "id" => row.id.clone(),
        "name" => row.name.clone(),
        "command" => row.command.clone(),
        "icon" => row.icon.clone(),
        "iconName" => row.icon_name.clone(),
        "shortcut" => row.shortcut.clone(),
        "previewUrl" => row.preview_url.clone(),
        "source" => row.source.clone(),
        _ => String::new(),
    }
}
