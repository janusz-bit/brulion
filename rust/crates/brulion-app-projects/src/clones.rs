//! Cloning repositories into Code mode projects (`src/app/shell/codeclones.cpp`, docs/CODE.md
//! "Cloning a repository"): source parsing, target folder selection, background `git clone
//! --progress` with automatic ssh ↔ https retry on authentication failure, cancellation and
//! cleanup, and GitHub repository listing via `gh repo list`.

use std::rc::Rc;
use std::sync::Arc;

use brulion_app_code::gitclient::Outcome;
use brulion_app_code::runtime::{GitOptions, RunResult};
use brulion_gitcli::{
    CloneProgress, CloneStage, HostedRepository, clone_stage_name, clone_url_for_protocol,
    is_authentication_failure, parse_clone_progress, parse_clone_source, parse_repository_list,
    repository_list_fields, without_url_credentials,
};
use brulion_qt::{clean_path, dir_file_path, eq_ignoring_case, left, starts_with_ignoring_case};
use brulion_tr::tr;

use crate::config::local_path_from_input;
use crate::host::{ProjectsFs, file_name, parent_dir, paths_equal, to_native_separators};
use crate::projects::{CloneEntry, CodeProjects, CodeProjectsEvent, MAX_PROJECTS};
use crate::worktrees::right_utf16;

/// One row of [`CodeProjects::clones`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CloneRow {
    pub folder: String,
    pub source: String,
    pub url: String,
    pub name: String,
    /// `"running"` or `"failed"`.
    pub phase: String,
    /// `"connecting"`, `"counting"`, `"receiving"`, `"resolving"`, or `"checkout"`.
    pub stage: String,
    /// `0..=100`, or `-1` when not reported yet.
    pub percent: i32,
    pub detail: String,
    pub status: String,
    pub error: String,
}

/// Parsed clone source info (`CodeProjects::cloneSource`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CloneSourceInfo {
    pub ok: bool,
    pub url: String,
    pub name: String,
    pub title: String,
    pub error: String,
}

/// One GitHub repository entry (`CodeProjects::listRepositories` / `knownRepositories`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostedRepoRow {
    pub name_with_owner: String,
    pub description: String,
    pub url: String,
    pub ssh_url: String,
    pub is_private: bool,
    pub is_fork: bool,
    pub is_archived: bool,
    pub updated_at: String,
}

impl From<HostedRepository> for HostedRepoRow {
    fn from(r: HostedRepository) -> Self {
        Self {
            name_with_owner: r.name_with_owner,
            description: r.description,
            url: r.url,
            ssh_url: r.ssh_url,
            is_private: r.is_private,
            is_fork: r.is_fork,
            is_archived: r.is_archived,
            updated_at: r.updated_at,
        }
    }
}

/// One picker item for a hosted repository (`CodeProjects::repositoryItems`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepoItem {
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub source: String,
    pub kind: String,
}

/// One dynamic clone offer for typed input (`CodeProjects::cloneOffers`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CloneOffer {
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub source: String,
    pub kind: String,
}

/// Formats [`CloneProgress`] in words: `"Receiving objects · 45% · 12.4 MiB | 3.1 MiB/s"`.
pub fn clone_status(p: &CloneProgress) -> String {
    let stage = match p.stage {
        CloneStage::Connecting => tr!("brulion::shell::CodeProjects", "Connecting…"),
        CloneStage::Counting => tr!("brulion::shell::CodeProjects", "Counting objects"),
        CloneStage::Receiving => tr!("brulion::shell::CodeProjects", "Receiving objects"),
        CloneStage::Resolving => tr!("brulion::shell::CodeProjects", "Resolving deltas"),
        CloneStage::Checkout => tr!("brulion::shell::CodeProjects", "Checking out files"),
    };
    let mut parts = vec![stage];
    if let Some(percent) = p.percent {
        parts.push(tr!("brulion::shell::CodeProjects", "%1%", percent));
    }
    if !p.detail.is_empty() {
        parts.push(p.detail.clone());
    }
    parts.join(" · ")
}

/// True when `folder` may be cloned into: missing (and not a dangling symlink), or an empty
/// non-symlink directory.
fn free_for_clone(fs: &dyn ProjectsFs, folder: &str) -> bool {
    if !fs.exists(folder) && !fs.is_symlink(folder) {
        return true;
    }
    fs.is_dir(folder) && !fs.is_symlink(folder) && fs.is_dir_empty(folder)
}

impl CodeProjects {
    pub fn clones_root(&self) -> String {
        let s = self.inner.borrow();
        if s.clones_root.is_empty() {
            dir_file_path(&s.fs.home_dir(), ".brulion/projects")
        } else {
            s.clones_root.clone()
        }
    }

    pub fn set_clones_root(&self, root: &str) {
        let mut clean = local_path_from_input(root);
        if !clean.is_empty() {
            clean = clean_path(&clean);
        }
        {
            let mut s = self.inner.borrow_mut();
            if clean == s.clones_root {
                return;
            }
            s.clones_root = clean;
        }
        self.save_state();
    }

    /// Normalizes `folder` (path, `~/…`, or `file:` URL) into a clean absolute clone key.
    pub fn clean_folder(&self, folder: &str) -> String {
        let mut path = local_path_from_input(folder);
        let fs = Arc::clone(&self.inner.borrow().fs);
        if path == "~" {
            path = fs.home_dir();
        } else if let Some(rest) = path.strip_prefix("~/") {
            path = dir_file_path(&fs.home_dir(), rest);
        }
        if path.is_empty() {
            return String::new();
        }
        clean_path(&fs.absolute_path(&path))
    }

    fn clone_index(&self, folder: &str) -> Option<usize> {
        let key = self.clean_folder(folder);
        let s = self.inner.borrow();
        s.clones
            .iter()
            .position(|c| paths_equal(s.fs.as_ref(), &c.folder, &key))
    }

    fn clone_row_of(c: &CloneEntry) -> CloneRow {
        CloneRow {
            folder: c.folder.clone(),
            source: c.source.clone(),
            url: without_url_credentials(&c.url),
            name: c.name.clone(),
            phase: if c.running {
                "running".to_owned()
            } else {
                "failed".to_owned()
            },
            stage: clone_stage_name(c.progress.stage).to_owned(),
            percent: c.progress.percent.map_or(-1, |p| p as i32),
            detail: c.progress.detail.clone(),
            status: if c.running {
                clone_status(&c.progress)
            } else {
                c.error.clone()
            },
            error: c.error.clone(),
        }
    }

    /// All currently running and un-dismissed failed clones, oldest first.
    pub fn clones(&self) -> Vec<CloneRow> {
        self.inner
            .borrow()
            .clones
            .iter()
            .map(Self::clone_row_of)
            .collect()
    }

    pub fn clone_of(&self, folder: &str) -> Option<CloneRow> {
        let idx = self.clone_index(folder)?;
        self.inner.borrow().clones.get(idx).map(Self::clone_row_of)
    }

    pub fn clone_source(&self, source: &str) -> CloneSourceInfo {
        let s = parse_clone_source(source);
        CloneSourceInfo {
            ok: s.is_valid(),
            url: without_url_credentials(&s.url),
            name: s.name.clone(),
            title: if s.is_valid() {
                s.display_name()
            } else {
                String::new()
            },
            error: s.error,
        }
    }

    /// Computes a free destination folder for cloning `source` under `parent` (`""` uses
    /// [`Self::clones_root`]).
    pub fn clone_folder(&self, source: &str, parent: &str) -> String {
        let s = parse_clone_source(source);
        if !s.is_valid() {
            return String::new();
        }
        let base = if parent.trim().is_empty() {
            self.clones_root()
        } else {
            self.clean_folder(parent)
        };
        let fs = Arc::clone(&self.inner.borrow().fs);
        if !parent.trim().is_empty()
            && eq_ignoring_case(file_name(&base), &s.name)
            && fs.is_dir(&base)
            && free_for_clone(fs.as_ref(), &base)
            && self.clone_index(&base).is_none()
        {
            return base;
        }
        let mut folder = clean_path(&dir_file_path(&base, &s.name));
        let mut n = 2usize;
        while (!free_for_clone(fs.as_ref(), &folder) || self.clone_index(&folder).is_some())
            && n < 1000
        {
            folder = clean_path(&dir_file_path(&base, &format!("{}-{n}", s.name)));
            n += 1;
        }
        folder
    }

    /// Starts cloning `source` into `folder`. Returns `""` on start, or an error explanation if
    /// refused immediately.
    pub fn clone_repository(&self, source: &str, folder: &str) -> String {
        let s = parse_clone_source(source);
        if !s.is_valid() {
            return if s.error.is_empty() {
                tr!(
                    "brulion::shell::CodeProjects",
                    "Type owner/name, a git address or a repository’s page."
                )
            } else {
                s.error
            };
        }
        let dest = self.clean_folder(folder);
        if dest.is_empty() {
            return tr!(
                "brulion::shell::CodeProjects",
                "Choose the folder the repository goes into."
            );
        }
        if !self.git_available() {
            return tr!(
                "brulion::shell::CodeProjects",
                "git is not on this computer."
            );
        }
        if let Some(i) = self.clone_index(&dest) {
            let mut st = self.inner.borrow_mut();
            if st.clones[i].running {
                return tr!(
                    "brulion::shell::CodeProjects",
                    "A clone into this folder is running already."
                );
            }
            st.clones.remove(i);
        }
        let fs = Arc::clone(&self.inner.borrow().fs);
        if !free_for_clone(fs.as_ref(), &dest) {
            return tr!(
                "brulion::shell::CodeProjects",
                "“%1” is there already and is not an empty folder.",
                to_native_separators(fs.as_ref(), &dest)
            );
        }
        if self.inner.borrow().projects.len() >= MAX_PROJECTS {
            return tr!(
                "brulion::shell::CodeProjects",
                "No more projects can be added: %1 is the most.",
                MAX_PROJECTS
            );
        }
        let existed = fs.is_dir(&dest);
        let name = if s.local {
            s.name.clone()
        } else {
            s.display_name()
        };
        let index = {
            let mut st = self.inner.borrow_mut();
            st.clones.push(CloneEntry {
                folder: dest,
                source: source.trim().to_owned(),
                url: s.url,
                name,
                running: false,
                retried: false,
                cancelled: false,
                existed,
                progress: CloneProgress::default(),
                error: String::new(),
            });
            st.clones.len() - 1
        };
        self.start_clone(index);
        self.inner
            .borrow_mut()
            .events
            .push(CodeProjectsEvent::ClonesChanged);
        String::new()
    }

    fn start_clone(&self, index: usize) {
        let (url, folder, fs, runner, git, clone_timeout) = {
            let mut s = self.inner.borrow_mut();
            let c = &mut s.clones[index];
            c.running = true;
            c.cancelled = false;
            c.error.clear();
            c.progress = CloneProgress::default();
            (
                c.url.clone(),
                c.folder.clone(),
                Arc::clone(&s.fs),
                Rc::clone(&s.runner),
                s.git.clone(),
                s.clone_timeout_ms,
            )
        };

        let projects = self.clone();
        let dest = clean_path(&fs.absolute_path(&folder));
        let dest_trimmed_url = url.trim().to_owned();
        if dest_trimmed_url.is_empty()
            || dest_trimmed_url.starts_with('-')
            || folder.trim().is_empty()
        {
            let folder_cb = folder.clone();
            runner.defer(move || {
                projects.clone_ended(
                    &folder_cb,
                    Outcome {
                        ok: false,
                        message: tr!("GitMessages", "Nothing to clone"),
                        url: String::new(),
                        value: String::new(),
                    },
                );
            });
            return;
        }
        let existed = fs.exists(&dest);
        if existed && (!fs.is_dir(&dest) || !fs.is_dir_empty(&dest)) {
            let msg = tr!(
                "GitMessages",
                "“%1” is there already and is not an empty folder.",
                to_native_separators(fs.as_ref(), &dest)
            );
            let folder_cb = folder.clone();
            runner.defer(move || {
                projects.clone_ended(
                    &folder_cb,
                    Outcome {
                        ok: false,
                        message: msg,
                        url: String::new(),
                        value: String::new(),
                    },
                );
            });
            return;
        }
        let parent = parent_dir(&dest);
        if !fs.mkpath(&parent) {
            let msg = tr!(
                "GitMessages",
                "The folder “%1” could not be made.",
                to_native_separators(fs.as_ref(), &parent)
            );
            let folder_cb = folder.clone();
            runner.defer(move || {
                projects.clone_ended(
                    &folder_cb,
                    Outcome {
                        ok: false,
                        message: msg,
                        url: String::new(),
                        value: String::new(),
                    },
                );
            });
            return;
        }

        let mut env = Vec::new();
        if fs
            .env_var("SSH_ASKPASS_REQUIRE")
            .unwrap_or_default()
            .is_empty()
        {
            env.push(("SSH_ASKPASS_REQUIRE".to_owned(), "force".to_owned()));
        }
        let opts = GitOptions {
            timeout_ms: clone_timeout,
            tag: format!("clone:{folder}"),
            env,
            ..GitOptions::default()
        };
        let args = vec![
            "clone".to_owned(),
            "--progress".to_owned(),
            "--".to_owned(),
            dest_trimmed_url,
            dest.clone(),
        ];
        let fs_done = Arc::clone(&fs);
        git.git(&parent, &args, &opts, move |r| {
            let outcome = if r.ok() {
                Outcome {
                    ok: true,
                    message: tr!(
                        "GitMessages",
                        "Cloned into %1",
                        to_native_separators(fs_done.as_ref(), &dest)
                    ),
                    url: String::new(),
                    value: dest,
                }
            } else {
                if !existed {
                    fs_done.remove_dir_all(&dest);
                } else if fs_done.is_dir(&dest) {
                    fs_done.remove_dir_contents(&dest);
                }
                let text = r.err.replace('\r', "\n");
                let shown = RunResult {
                    err: text.clone(),
                    ..r
                };
                let raw_msg = shown.message();
                let mut message = right_utf16(&raw_msg, 1000).to_owned();
                if !is_authentication_failure(&message) {
                    for line in text.split('\n') {
                        if !line.is_empty() && is_authentication_failure(line) {
                            message = format!("{}\n{message}", left(line.trim(), 300));
                            break;
                        }
                    }
                }
                Outcome {
                    ok: false,
                    message,
                    url: String::new(),
                    value: dest,
                }
            };
            projects.clone_ended(&folder, outcome);
        });
    }

    /// Host hook: reports a parsed [`CloneProgress`] update (or call
    /// [`Self::report_clone_stderr`]) for a running clone into `folder`.
    pub fn report_clone_progress(&self, folder: &str, progress: CloneProgress) {
        let Some(i) = self.clone_index(folder) else {
            return;
        };
        let mut s = self.inner.borrow_mut();
        let c = &mut s.clones[i];
        if !c.running || c.progress == progress {
            return;
        }
        c.progress = progress;
        s.clone_timer_active = true;
    }

    /// Host hook: parses stderr output from a running `git clone --progress` into progress state.
    pub fn report_clone_stderr(&self, folder: &str, stderr: &str) {
        self.report_clone_progress(folder, parse_clone_progress(stderr));
    }

    /// True when the 250 ms clone progress debounce timer is pending.
    pub fn clone_timer_active(&self) -> bool {
        self.inner.borrow().clone_timer_active
    }

    /// Host hook: fires the 250 ms clone progress debounce timer, emitting `ClonesChanged`.
    pub fn fire_clone_timer(&self) {
        let mut s = self.inner.borrow_mut();
        if !s.clone_timer_active {
            return;
        }
        s.clone_timer_active = false;
        s.events.push(CodeProjectsEvent::ClonesChanged);
    }

    fn clone_ended(&self, folder: &str, outcome: Outcome) {
        let Some(i) = self.clone_index(folder) else {
            return;
        };
        let action = {
            let mut s = self.inner.borrow_mut();
            let c = &mut s.clones[i];
            c.running = false;
            if c.cancelled {
                s.clones.remove(i);
                s.events.push(CodeProjectsEvent::ClonesChanged);
                s.events.push(CodeProjectsEvent::Cloned {
                    folder: folder.to_owned(),
                    project: String::new(),
                    error: String::new(),
                    cancelled: true,
                });
                return;
            }
            if !outcome.ok {
                if !c.retried && is_authentication_failure(&outcome.message) {
                    let ssh = c.url.contains("://") && !starts_with_ignoring_case(&c.url, "ssh://");
                    let other = clone_url_for_protocol(&c.url, ssh);
                    if !other.is_empty() && other != c.url {
                        c.retried = true;
                        c.url = other;
                        Some(true) // retry
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                Some(false) // succeeded
            }
        };

        match action {
            Some(true) => {
                self.start_clone(i);
                self.inner
                    .borrow_mut()
                    .events
                    .push(CodeProjectsEvent::ClonesChanged);
            }
            None => {
                let mut s = self.inner.borrow_mut();
                let err = if outcome.message.is_empty() {
                    tr!(
                        "brulion::shell::CodeProjects",
                        "git could not clone the repository."
                    )
                } else {
                    outcome.message
                };
                s.clones[i].error = err.clone();
                s.events.push(CodeProjectsEvent::ClonesChanged);
                s.events.push(CodeProjectsEvent::Cloned {
                    folder: folder.to_owned(),
                    project: String::new(),
                    error: err,
                    cancelled: false,
                });
            }
            Some(false) => {
                self.inner.borrow_mut().clones.remove(i);
                let id = self.add(folder);
                let fs = Arc::clone(&self.inner.borrow().fs);
                let err = if id.is_empty() {
                    tr!(
                        "brulion::shell::CodeProjects",
                        "The clone is in %1, but it could not be added as a project.",
                        to_native_separators(fs.as_ref(), folder)
                    )
                } else {
                    String::new()
                };
                let mut s = self.inner.borrow_mut();
                s.events.push(CodeProjectsEvent::ClonesChanged);
                s.events.push(CodeProjectsEvent::Cloned {
                    folder: folder.to_owned(),
                    project: id,
                    error: err,
                    cancelled: false,
                });
            }
        }
    }

    /// Cancels a running clone into `folder` (or dismisses a failed one).
    pub fn cancel_clone(&self, folder: &str) {
        let Some(i) = self.clone_index(folder) else {
            return;
        };
        let (running, clone_folder, runner) = {
            let mut s = self.inner.borrow_mut();
            let running = s.clones[i].running;
            if running {
                s.clones[i].cancelled = true;
            }
            (running, s.clones[i].folder.clone(), Rc::clone(&s.runner))
        };
        if !running {
            self.dismiss_clone(folder);
            return;
        }
        if !runner.stop(&format!("clone:{clone_folder}"))
            && let Some(idx) = self.clone_index(&clone_folder)
        {
            let mut s = self.inner.borrow_mut();
            s.clones.remove(idx);
            s.events.push(CodeProjectsEvent::ClonesChanged);
        }
    }

    /// Retries a failed clone into `folder`.
    pub fn retry_clone(&self, folder: &str) -> bool {
        let Some(i) = self.clone_index(folder) else {
            return false;
        };
        let (running, clone_folder, source, fs) = {
            let s = self.inner.borrow();
            (
                s.clones[i].running,
                s.clones[i].folder.clone(),
                s.clones[i].source.clone(),
                Arc::clone(&s.fs),
            )
        };
        if running || !self.git_available() {
            return false;
        }
        if !free_for_clone(fs.as_ref(), &clone_folder) {
            let mut s = self.inner.borrow_mut();
            s.clones[i].error = tr!(
                "brulion::shell::CodeProjects",
                "“%1” is there already and is not an empty folder.",
                to_native_separators(fs.as_ref(), &clone_folder)
            );
            s.events.push(CodeProjectsEvent::ClonesChanged);
            return false;
        }
        let parsed = parse_clone_source(&source);
        {
            let mut s = self.inner.borrow_mut();
            if parsed.is_valid() {
                s.clones[i].url = parsed.url;
            }
            s.clones[i].retried = false;
            s.clones[i].existed = fs.is_dir(&clone_folder);
        }
        self.start_clone(i);
        self.inner
            .borrow_mut()
            .events
            .push(CodeProjectsEvent::ClonesChanged);
        true
    }

    /// Dismisses a failed clone entry for `folder`.
    pub fn dismiss_clone(&self, folder: &str) {
        let Some(i) = self.clone_index(folder) else {
            return;
        };
        let mut s = self.inner.borrow_mut();
        if s.clones[i].running {
            return;
        }
        s.clones.remove(i);
        s.events.push(CodeProjectsEvent::ClonesChanged);
    }

    /// Lists up to 200 GitHub repositories via `gh repo list`.
    pub fn list_repositories(&self) -> bool {
        if !self.gh_available() {
            return false;
        }
        let (git, home) = {
            let mut s = self.inner.borrow_mut();
            if s.listing_repositories {
                return true;
            }
            s.listing_repositories = true;
            (s.git.clone(), s.fs.home_dir())
        };
        let weak = Rc::downgrade(&self.inner);
        let opts = GitOptions {
            read_only: true,
            ..GitOptions::default()
        };
        let args = vec![
            "repo".to_owned(),
            "list".to_owned(),
            "--limit".to_owned(),
            "200".to_owned(),
            "--json".to_owned(),
            repository_list_fields().to_owned(),
        ];
        git.gh(&home, &args, &opts, move |r| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let (out, error) = if r.ok() {
                (
                    parse_repository_list(&r.out)
                        .into_iter()
                        .map(HostedRepoRow::from)
                        .collect::<Vec<_>>(),
                    String::new(),
                )
            } else {
                (Vec::new(), r.message())
            };
            let mut s = rc.borrow_mut();
            s.listing_repositories = false;
            if error.is_empty() {
                s.repositories = out.clone();
            }
            let reported = if error.is_empty() {
                out
            } else {
                s.repositories.clone()
            };
            s.events.push(CodeProjectsEvent::RepositoriesListed {
                repositories: reported,
                error,
            });
        });
        true
    }

    pub fn known_repositories(&self) -> Vec<HostedRepoRow> {
        self.inner.borrow().repositories.clone()
    }

    /// Converts hosted repository rows into clone-picker display items.
    pub fn repository_items(&self, repositories: &[HostedRepoRow]) -> Vec<RepoItem> {
        let mut out = Vec::new();
        for r in repositories {
            if r.name_with_owner.is_empty() {
                continue;
            }
            let mut badges: Vec<String> = Vec::new();
            if r.is_private {
                badges.push(tr!("brulion::shell::CodeProjects", "private"));
            }
            if r.is_fork {
                badges.push(tr!("brulion::shell::CodeProjects", "fork"));
            }
            if r.is_archived {
                badges.push(tr!("brulion::shell::CodeProjects", "archived"));
            }
            if !r.description.is_empty() {
                badges.push(r.description.clone());
            }
            out.push(RepoItem {
                title: r.name_with_owner.clone(),
                subtitle: badges.join(" · "),
                icon: if r.is_private {
                    "lock".to_owned()
                } else {
                    "book-open".to_owned()
                },
                source: r.name_with_owner.clone(),
                kind: "repo".to_owned(),
            });
        }
        out
    }

    /// Produces a dynamic "Clone …" picker offer when `query` parses as a repository not already
    /// in `repositories`.
    pub fn clone_offers(&self, query: &str, repositories: &[HostedRepoRow]) -> Vec<CloneOffer> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let s = parse_clone_source(q);
        if !s.is_valid() {
            return Vec::new();
        }
        if s.host == "github.com"
            && repositories
                .iter()
                .any(|r| eq_ignoring_case(&r.name_with_owner, &s.path))
        {
            return Vec::new();
        }
        vec![CloneOffer {
            title: tr!(
                "brulion::shell::CodeProjects",
                "Clone “%1”",
                s.display_name()
            ),
            subtitle: without_url_credentials(&s.url),
            icon: "download".to_owned(),
            source: q.to_owned(),
            kind: "clone".to_owned(),
        }]
    }

    /// Explains why `query` is not a valid clone source when it looks like a repository address
    /// (contains `/`, `:`, or `@`); returns `""` for plain search words or valid addresses.
    pub fn clone_problem(&self, query: &str) -> String {
        let q = query.trim();
        if !q.contains(['/', ':', '@']) {
            return String::new();
        }
        parse_clone_source(q).error
    }
}
