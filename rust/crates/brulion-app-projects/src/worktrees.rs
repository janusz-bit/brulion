//! Worktrees, branches, and pull requests for Code mode (`src/app/shell/codeworktrees.cpp`,
//! docs/CODE.md "Worktrees, branches, pull requests"): creating worktrees from HEAD or remote
//! branches (with optional AI branch naming, `t3.json` sparse checkouts, and submodules), listing
//! worktrees and branches, switching/creating branches, checking out pull requests with or without
//! `gh`, checking uncommitted changes, and removing/restoring worktrees.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use brulion_app_code::gitclient::args as git_args;
use brulion_app_code::runtime::GitOptions;
use brulion_codeai::read_branch_name;
use brulion_gitcli::{Change, PickedBranch, is_valid_branch_name, picker_branches};
use brulion_qt::{clean_path, dir_file_path, from_utf8, left, simplified};
use brulion_qtjson::{Value, parse};
use brulion_tr::tr;
use brulion_util::strings::utf16_len;
use regex::Regex;

use crate::host::{BranchNamer, file_name, parent_dir};
use crate::projects::{
    CodeProjects, CodeProjectsEvent, NamerWait, PendingNamer, SCRATCH_ID, slug, slug_or_empty,
};

/// Planned folder and branch for a new worktree (`CodeProjects::worktreeFor`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorktreeLocation {
    pub folder: String,
    pub branch: String,
}

/// One linked worktree row returned by `worktreesListed`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorktreeRow {
    pub folder: String,
    pub branch: String,
    pub detached: bool,
    pub exists: bool,
}

/// One branch row returned by `branchesListed` (`CodeProjects::branchRow`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchRow {
    pub name: String,
    pub remote: bool,
    pub current: bool,
    pub is_default: bool,
    pub worktree: String,
    pub upstream: String,
    pub ahead: i32,
    pub behind: i32,
}

/// One branch picker display row (`CodeProjects::branchItems`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchItem {
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub name: String,
    pub remote: bool,
    pub current: bool,
    pub worktree: String,
    pub kind: String,
}

/// Kind of dynamic offer in the branch picker (`CodeProjects::branchOffers`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchOfferKind {
    PullRequest,
    Create,
}

impl BranchOfferKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BranchOfferKind::PullRequest => "pr",
            BranchOfferKind::Create => "create",
        }
    }
}

/// One dynamic offer in the branch picker (`CodeProjects::branchOffers`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchOffer {
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub kind: BranchOfferKind,
    /// Pull request number (0 for `Create`).
    pub number: i32,
    /// New branch name (`""` for `PullRequest`).
    pub name: String,
}

/// Returns the first trimmed line of `out`.
fn first_line(out: &[u8]) -> String {
    from_utf8(out)
        .split('\n')
        .next()
        .unwrap_or("")
        .trim()
        .to_owned()
}

/// Returns the last `max` UTF-16 code units of `s` without splitting a character (`QString::right`).
pub(crate) fn right_utf16(s: &str, max: usize) -> &str {
    let total = utf16_len(s);
    if total <= max {
        return s;
    }
    let skip = total - max;
    let mut units = 0;
    for (byte, c) in s.char_indices() {
        if units >= skip {
            return &s[byte..];
        }
        units += c.len_utf16();
    }
    ""
}

/// Parses a pull request reference (`#123`, `123`, or `https://.../pull/123...`), returning `0`
/// if none (`CodeProjects::parsePullRequest`).
pub fn parse_pull_request(text: &str) -> i32 {
    static BARE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^#?([1-9][0-9]{0,8})$").expect("bare pr pattern"));
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^https?://[^ \t\n\r\x0B\x0C/]+/[^ \t\n\r\x0B\x0C]*?/pull/([1-9][0-9]{0,8})(?:[/?#][^ \t\n\r\x0B\x0C]*)?$")
            .expect("url pr pattern")
    });
    let t = text.trim();
    if let Some(caps) = BARE.captures(t) {
        return caps[1].parse().unwrap_or(0);
    }
    if let Some(caps) = URL.captures(t) {
        return caps[1].parse().unwrap_or(0);
    }
    0
}

/// Derives a new worktree's name from an AI answer (or falls back to the slug of `title`)
/// (`CodeProjects::worktreeName`).
pub fn worktree_name(answer: &str, title: &str, prefix: &str, semantic: bool) -> String {
    let read = read_branch_name(answer, semantic);
    let (head, tail) = match read.find('/') {
        Some(slash) => (Some(&read[..=slash]), &read[slash + 1..]),
        None => (None, read.as_str()),
    };
    let words = slug_or_empty(tail);
    let name = match (head, words.is_empty()) {
        (Some(kind), false) => format!("{kind}{words}"),
        _ => words,
    };
    if !name.is_empty() && is_valid_branch_name(&format!("{prefix}{name}")) {
        name
    } else {
        slug(title)
    }
}

/// Converts a [`PickedBranch`] into a [`BranchRow`] (`CodeProjects::branchRow`).
pub fn branch_row(p: &PickedBranch) -> BranchRow {
    let b = &p.branch;
    BranchRow {
        name: b.name.clone(),
        remote: b.remote,
        current: b.current,
        is_default: p.is_default,
        worktree: if b.worktree_path.is_empty() {
            String::new()
        } else {
            clean_path(&b.worktree_path)
        },
        upstream: b.upstream.clone(),
        ahead: b.ahead as i32,
        behind: b.behind as i32,
    }
}

fn ro_options() -> GitOptions {
    GitOptions {
        read_only: true,
        ..GitOptions::default()
    }
}

impl CodeProjects {
    pub fn git_available(&self) -> bool {
        !self.inner.borrow().git.git_program().is_empty()
    }

    pub fn gh_available(&self) -> bool {
        !self.inner.borrow().git.gh_program().is_empty()
    }

    /// Sets the `git` and `gh` executables (`""` disables).
    pub fn set_programs(&self, git_program: &str, gh_program: &str) {
        let git = self.inner.borrow().git.clone();
        git.set_git_program(git_program);
        git.set_gh_program(gh_program);
    }

    pub fn valid_branch_name(&self, name: &str) -> bool {
        is_valid_branch_name(name)
    }

    pub fn pull_request_number(&self, text: &str) -> i32 {
        parse_pull_request(text)
    }

    /// Installs the AI branch namer used by [`Self::create_worktree`].
    pub fn set_branch_namer(&self, namer: Option<BranchNamer>) {
        self.inner.borrow_mut().namer = namer.map(Rc::new);
    }

    /// Sets the timeout (ms) for waiting on the AI branch namer.
    pub fn set_branch_name_timeout(&self, ms: u64) {
        self.inner.borrow_mut().namer_timeout_ms = ms;
    }

    /// Computes a free folder and branch for a new worktree of project `id` (`None` if unknown).
    pub fn worktree_for(&self, id: &str, title: &str) -> Option<WorktreeLocation> {
        self.index_of(id)?;
        let base = slug(title);
        let dir = dir_file_path(&self.worktrees_root(), id);
        let (fs, prefix) = {
            let s = self.inner.borrow();
            (Arc::clone(&s.fs), s.branch_prefix.clone())
        };
        let mut name = base.clone();
        let mut n = 2usize;
        while fs.exists(&dir_file_path(&dir, &name)) {
            name = format!("{base}-{n}");
            n += 1;
        }
        Some(WorktreeLocation {
            folder: dir_file_path(&dir, &name),
            branch: format!("{prefix}{name}"),
        })
    }

    /// Checks pending AI branch-namer requests against the host clock and times out expired ones.
    pub fn fire_namer_timeouts(&self) {
        let expired: Vec<PendingNamer> = {
            let mut s = self.inner.borrow_mut();
            let now = s.clock.monotonic_ms();
            let mut due = Vec::new();
            let mut keep = Vec::new();
            for item in std::mem::take(&mut s.pending_namers) {
                if now >= item.deadline_ms {
                    due.push(item);
                } else {
                    keep.push(item);
                }
            }
            s.pending_namers = keep;
            due
        };
        for item in expired {
            if item.wait.borrow().over {
                continue;
            }
            let stop = item.wait.borrow_mut().stop.take();
            if let Some(stop) = stop {
                stop();
            }
            if let Some(cb) = item.timeout_cb {
                cb();
            }
        }
    }

    fn name_worktree(&self, title: &str, done: impl FnOnce(String) + 'static) {
        let (namer, timeout_ms, now_ms, namer_id) = {
            let mut s = self.inner.borrow_mut();
            let Some(namer) = s.namer.clone() else {
                drop(s);
                done(slug(title));
                return;
            };
            let id = s.next_namer_id;
            s.next_namer_id += 1;
            (namer, s.namer_timeout_ms, s.clock.monotonic_ms(), id)
        };

        let wait = Rc::new(RefCell::new(NamerWait {
            over: false,
            stop: None,
        }));
        let done_cell = Rc::new(RefCell::new(
            Some(Box::new(done) as Box<dyn FnOnce(String)>),
        ));
        let weak = Rc::downgrade(&self.inner);
        let title_owned = title.to_owned();
        let wait_cb = Rc::clone(&wait);
        let finish: Rc<dyn Fn(String)> = Rc::new(move |answer: String| {
            if wait_cb.borrow().over {
                return;
            }
            wait_cb.borrow_mut().over = true;
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let projects = CodeProjects { inner: rc };
            let (prefix, semantic) = {
                let mut s = projects.inner.borrow_mut();
                s.pending_namers.retain(|p| p.id != namer_id);
                (s.branch_prefix.clone(), s.semantic_branches)
            };
            let chosen = worktree_name(&answer, &title_owned, &prefix, semantic);
            if let Some(cb) = done_cell.borrow_mut().take() {
                cb(chosen);
            }
        });

        let finish_for_namer = Rc::clone(&finish);
        let stop = namer(title, Box::new(move |answer| finish_for_namer(answer)));
        if !wait.borrow().over {
            wait.borrow_mut().stop = stop;
            let finish_for_timeout = Rc::clone(&finish);
            self.inner.borrow_mut().pending_namers.push(PendingNamer {
                id: namer_id,
                deadline_ms: now_ms.saturating_add(timeout_ms),
                wait,
                timeout_cb: Some(Box::new(move || finish_for_timeout(String::new()))),
            });
        }
    }

    fn free_name(
        &self,
        folder: &str,
        dir: &str,
        base: &str,
        done: impl FnOnce(String, String) + 'static,
    ) {
        let git = self.inner.borrow().git.clone();
        let projects = self.clone();
        let dir_owned = dir.to_owned();
        let base_owned = base.to_owned();
        git.git(
            folder,
            &git_args(["for-each-ref", "--format=%(refname:short)", "refs/heads/"]),
            &ro_options(),
            move |r| {
                let mut taken: HashSet<String> = HashSet::new();
                for line in from_utf8(&r.out).split('\n') {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        taken.insert(trimmed.to_owned());
                    }
                }
                let (fs, prefix) = {
                    let s = projects.inner.borrow();
                    (Arc::clone(&s.fs), s.branch_prefix.clone())
                };
                let folder_of = |n: &str| n.replace('/', "-");
                let mut name = base_owned.clone();
                let mut n = 2usize;
                while fs.exists(&dir_file_path(&dir_owned, &folder_of(&name)))
                    || taken.contains(&format!("{prefix}{name}"))
                {
                    name = format!("{base_owned}-{n}");
                    n += 1;
                }
                let branch = format!("{prefix}{name}");
                let folder_name = folder_of(&name);
                done(branch, folder_name);
            },
        );
    }

    fn make_scratch_folder(&self, title: &str) -> bool {
        let words = left(&slug_or_empty(title), 40).to_owned();
        let (fs, clock, runner) = {
            let s = self.inner.borrow();
            (Arc::clone(&s.fs), Rc::clone(&s.clock), Rc::clone(&s.runner))
        };
        let today = clock.now_local().date();
        let date_str = format!(
            "{:04}-{:02}-{:02}",
            today.year(),
            today.month(),
            today.day()
        );
        let base = if words.is_empty() {
            format!("{date_str}-thread")
        } else {
            format!("{date_str}-{words}")
        };
        let root = self.scratch_root();
        let mut name = base.clone();
        let mut n = 2usize;
        while fs.exists(&dir_file_path(&root, &name)) {
            name = format!("{base}-{n}");
            n += 1;
        }
        let folder = dir_file_path(&root, &name);
        if !fs.mkpath(&folder) {
            return false;
        }
        let weak = Rc::downgrade(&self.inner);
        runner.defer(move || {
            if let Some(rc) = weak.upgrade() {
                rc.borrow_mut()
                    .events
                    .push(CodeProjectsEvent::WorktreeCreated {
                        project: SCRATCH_ID.to_owned(),
                        folder,
                        branch: String::new(),
                        error: String::new(),
                    });
            }
        });
        true
    }

    /// Creates a git worktree (or scratch folder, or remote worktree) for a new thread of project
    /// `id` from `base` (`""` for HEAD). Emits [`CodeProjectsEvent::WorktreeCreated`].
    pub fn create_worktree(&self, id: &str, title: &str, base: &str) -> bool {
        if self.is_remote(id) {
            let remote = self.inner.borrow().remote.clone();
            return remote.is_some_and(|r| r.create_worktree(id, title, base));
        }
        if Self::is_scratch(id) {
            return self.make_scratch_folder(title);
        }
        let repo = self.folder_of(id);
        if repo.is_empty() || !self.git_available() {
            return false;
        }
        let from = base.trim().to_owned();
        if from.starts_with('-') {
            let error = tr!("brulion::shell::CodeProjects", "“%1” is no branch.", from);
            let id_owned = id.to_owned();
            let weak = Rc::downgrade(&self.inner);
            let runner = Rc::clone(&self.inner.borrow().runner);
            runner.defer(move || {
                if let Some(rc) = weak.upgrade() {
                    rc.borrow_mut()
                        .events
                        .push(CodeProjectsEvent::WorktreeCreated {
                            project: id_owned,
                            folder: String::new(),
                            branch: String::new(),
                            error,
                        });
                }
            });
            return true;
        }
        let projects = self.clone();
        let id_owned = id.to_owned();
        self.name_worktree(title, move |name| {
            projects.make_worktree(id_owned, repo, from, name);
        });
        true
    }

    fn emit_worktree_error(&self, id: String, error: String) {
        self.inner
            .borrow_mut()
            .events
            .push(CodeProjectsEvent::WorktreeCreated {
                project: id,
                folder: String::new(),
                branch: String::new(),
                error,
            });
    }

    fn check_out_sparse(
        &self,
        folder: String,
        patterns: Vec<String>,
        then: impl FnOnce(String) + 'static,
    ) {
        if patterns.is_empty() {
            then(String::new());
            return;
        }
        let git = self.inner.borrow().git.clone();
        let set_opts = GitOptions {
            input: format!("{}\n", patterns.join("\n")).into_bytes(),
            ..GitOptions::default()
        };
        let git_next = git.clone();
        let folder_next = folder.clone();
        git.git(
            &folder,
            &git_args(["sparse-checkout", "set", "--no-cone", "--stdin"]),
            &set_opts,
            move |r| {
                if !r.ok() {
                    let msg = r.message();
                    then(tr!(
                        "brulion::shell::CodeProjects",
                        "git could not set the sparse checkout: %1",
                        right_utf16(&msg, 500)
                    ));
                    return;
                }
                git_next.git(
                    &folder_next,
                    &git_args(["checkout"]),
                    &GitOptions::default(),
                    move |c| {
                        if c.ok() {
                            then(String::new());
                        } else {
                            let msg = c.message();
                            then(tr!(
                                "brulion::shell::CodeProjects",
                                "git could not check out the files: %1",
                                right_utf16(&msg, 500)
                            ));
                        }
                    },
                );
            },
        );
    }

    fn check_out_submodules(&self, id: &str, folder: String, then: impl FnOnce() + 'static) {
        let (mode, fs, git, net_timeout) = {
            let s = self.inner.borrow();
            let mode = s
                .configs
                .get(id)
                .map(|c| c.worktree_submodules.clone())
                .unwrap_or_default();
            (mode, Arc::clone(&s.fs), s.git.clone(), s.network_timeout_ms)
        };
        if mode == "none" || !fs.is_file(&dir_file_path(&folder, ".gitmodules")) {
            then();
            return;
        }
        let mut a = git_args(["submodule", "update", "--init"]);
        if mode != "top-level" {
            a.push("--recursive".to_owned());
        }
        let net = GitOptions {
            timeout_ms: net_timeout,
            ..GitOptions::default()
        };
        let weak = Rc::downgrade(&self.inner);
        let folder_ev = folder.clone();
        git.git(&folder, &a, &net, move |r| {
            then();
            if !r.ok()
                && let Some(rc) = weak.upgrade()
            {
                let msg = r.message();
                rc.borrow_mut()
                    .events
                    .push(CodeProjectsEvent::SubmodulesFailed {
                        folder: folder_ev,
                        message: right_utf16(&msg, 500).to_owned(),
                    });
            }
        });
    }

    fn make_worktree(&self, id: String, repo: String, from: String, name: String) {
        let dir = dir_file_path(&self.worktrees_root(), &id);
        let projects = self.clone();
        let make_repo = repo.clone();
        let make_from = from.clone();
        let make = Rc::new(move || {
            let p1 = projects.clone();
            let id1 = id.clone();
            let repo1 = make_repo.clone();
            let from1 = make_from.clone();
            let dir1 = dir.clone();
            projects.free_name(&make_repo, &dir, &name, move |branch, folder_name| {
                let (fs, git, sparse) = {
                    let s = p1.inner.borrow();
                    let sparse = s
                        .configs
                        .get(&id1)
                        .map(|c| c.sparse_patterns.clone())
                        .unwrap_or_default();
                    (Arc::clone(&s.fs), s.git.clone(), sparse)
                };
                fs.mkpath(&dir1);
                let folder = dir_file_path(&dir1, &folder_name);
                let base_ref = if from1.is_empty() {
                    "HEAD".to_owned()
                } else {
                    from1
                };
                let no_checkout = !sparse.is_empty();
                let p2 = p1.clone();
                let folder_cb = folder.clone();
                let branch_cb = branch.clone();
                git.add_worktree(&repo1, &folder, &branch, &base_ref, no_checkout, move |o| {
                    if !o.ok {
                        let err = if o.message.is_empty() {
                            tr!(
                                "brulion::shell::CodeProjects",
                                "git could not make the worktree."
                            )
                        } else {
                            right_utf16(&o.message, 500).to_owned()
                        };
                        p2.emit_worktree_error(id1, err);
                        return;
                    }
                    let p3 = p2.clone();
                    let folder_sparse = folder_cb.clone();
                    p2.check_out_sparse(folder_cb, sparse, move |error| {
                        if !error.is_empty() {
                            p3.emit_worktree_error(id1, error);
                            return;
                        }
                        let p4 = p3.clone();
                        let id_done = id1.clone();
                        let folder_done = folder_sparse.clone();
                        p3.check_out_submodules(&id1, folder_sparse, move || {
                            p4.inner
                                .borrow_mut()
                                .events
                                .push(CodeProjectsEvent::WorktreeCreated {
                                    project: id_done,
                                    folder: folder_done,
                                    branch: branch_cb,
                                    error: String::new(),
                                });
                        });
                    });
                });
            });
        });

        if from.is_empty() {
            make();
            return;
        }
        let (git, net_timeout) = {
            let s = self.inner.borrow();
            (s.git.clone(), s.network_timeout_ms)
        };
        let git_fetch = git.clone();
        let repo_fetch = repo.clone();
        let verify = vec![
            "show-ref".to_owned(),
            "--verify".to_owned(),
            "--quiet".to_owned(),
            format!("refs/remotes/{from}"),
        ];
        git.git(&repo, &verify, &ro_options(), move |remote| {
            if !remote.ok() {
                make();
                return;
            }
            let Some((remote_name, branch_name)) = from.split_once('/') else {
                make();
                return;
            };
            let net = GitOptions {
                timeout_ms: net_timeout,
                ..GitOptions::default()
            };
            let fetch_args = vec![
                "fetch".to_owned(),
                "--".to_owned(),
                remote_name.to_owned(),
                branch_name.to_owned(),
            ];
            git_fetch.git(&repo_fetch, &fetch_args, &net, move |_| make());
        });
    }

    /// Lists all linked worktrees of project `id` (excluding the project's own root folder).
    pub fn list_worktrees(&self, id: &str) -> bool {
        let repo = self.folder_of(id);
        if repo.is_empty() || !self.git_available() {
            return false;
        }
        let (git, fs) = {
            let s = self.inner.borrow();
            (s.git.clone(), Arc::clone(&s.fs))
        };
        let weak = Rc::downgrade(&self.inner);
        let id_owned = id.to_owned();
        let repo_clean = clean_path(&repo);
        let repo_cb = repo.clone();
        git.worktrees(&repo, move |list| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let own = fs.canonical_path(&repo_cb).unwrap_or_default();
            let mut out = Vec::new();
            for w in list.worktrees {
                let w_clean = clean_path(&w.path);
                let w_canon = fs.canonical_path(&w.path).unwrap_or_default();
                if w.bare || w_clean == repo_clean || (!own.is_empty() && w_canon == own) {
                    continue;
                }
                out.push(WorktreeRow {
                    folder: w_clean,
                    branch: w.branch,
                    detached: w.detached,
                    exists: fs.is_dir(&w.path),
                });
            }
            rc.borrow_mut()
                .events
                .push(CodeProjectsEvent::WorktreesListed {
                    project: id_owned,
                    worktrees: out,
                    error: if list.ok { String::new() } else { list.error },
                });
        });
        true
    }

    /// Lists local and remote branches of `folder` (or delegates to [`RemoteProjects`] for a
    /// remote project's folder).
    pub fn list_branches(&self, folder: &str) -> bool {
        let (fs, remote) = {
            let s = self.inner.borrow();
            (Arc::clone(&s.fs), s.remote.clone())
        };
        if let Some(remote) = remote
            && !fs.is_dir(folder)
        {
            let remote_id = remote.project_at(folder);
            if !remote_id.is_empty() {
                return remote.list_branches(&remote_id, folder);
            }
        }
        if folder.is_empty() || !fs.is_dir(folder) || !self.git_available() {
            return false;
        }
        let git = self.inner.borrow().git.clone();
        let git_next = git.clone();
        let weak = Rc::downgrade(&self.inner);
        let folder_owned = folder.to_owned();
        git.git(
            folder,
            &git_args([
                "symbolic-ref",
                "--quiet",
                "--short",
                "refs/remotes/origin/HEAD",
            ]),
            &ro_options(),
            move |head| {
                let origin_head = if head.ok() {
                    first_line(&head.out)
                } else {
                    String::new()
                };
                let folder_ev = folder_owned.clone();
                git_next.branches(&folder_owned, move |list| {
                    let Some(rc) = weak.upgrade() else {
                        return;
                    };
                    let rows: Vec<BranchRow> = picker_branches(&list.branches, &origin_head)
                        .iter()
                        .map(branch_row)
                        .collect();
                    rc.borrow_mut()
                        .events
                        .push(CodeProjectsEvent::BranchesListed {
                            folder: folder_ev,
                            branches: rows,
                            error: if list.ok { String::new() } else { list.error },
                        });
                });
            },
        );
        true
    }

    /// True if `branches` contains a local branch named `name` or a remote branch `"<r>/<name>"`.
    pub fn has_branch(&self, branches: &[BranchRow], name: &str) -> bool {
        let wanted = name.trim();
        branches.iter().any(|b| {
            b.name == wanted
                || (b.remote && b.name.split_once('/').is_some_and(|(_, r)| r == wanted))
        })
    }

    /// Formats `branches` into branch-picker rows with human-readable badges.
    pub fn branch_items(&self, branches: &[BranchRow], project_folder: &str) -> Vec<BranchItem> {
        let own = clean_path(project_folder);
        let mut out = Vec::with_capacity(branches.len());
        for b in branches {
            let mut badges: Vec<String> = Vec::new();
            if b.current {
                badges.push(tr!("brulion::shell::CodeProjects", "current"));
            }
            if b.is_default {
                badges.push(tr!("brulion::shell::CodeProjects", "default"));
            }
            if b.remote {
                badges.push(tr!("brulion::shell::CodeProjects", "remote"));
            }
            if !b.worktree.is_empty() && !b.current {
                if !project_folder.is_empty() && clean_path(&b.worktree) == own {
                    badges.push(tr!(
                        "brulion::shell::CodeProjects",
                        "in the project's folder"
                    ));
                } else {
                    badges.push(tr!(
                        "brulion::shell::CodeProjects",
                        "in the worktree %1",
                        file_name(&b.worktree)
                    ));
                }
            }
            if b.ahead > 0 {
                badges.push(format!("↑{}", b.ahead));
            }
            if b.behind > 0 {
                badges.push(format!("↓{}", b.behind));
            }
            out.push(BranchItem {
                title: b.name.clone(),
                subtitle: badges.join(" · "),
                icon: if b.remote {
                    "globe".to_owned()
                } else {
                    "git-branch".to_owned()
                },
                name: b.name.clone(),
                remote: b.remote,
                current: b.current,
                worktree: b.worktree.clone(),
                kind: "branch".to_owned(),
            });
        }
        out
    }

    /// Computes dynamic branch-picker offers for `query` (check out PR `#N`, or create branch).
    pub fn branch_offers(
        &self,
        query: &str,
        branches: &[BranchRow],
        can_create: bool,
    ) -> Vec<BranchOffer> {
        let text = query.trim();
        if text.is_empty() {
            return Vec::new();
        }
        let number = parse_pull_request(text);
        if number > 0 {
            return vec![BranchOffer {
                title: tr!(
                    "brulion::shell::CodeProjects",
                    "Check out pull request #%1",
                    number
                ),
                subtitle: tr!(
                    "brulion::shell::CodeProjects",
                    "Locally or in a new worktree"
                ),
                icon: "git-pull-request".to_owned(),
                kind: BranchOfferKind::PullRequest,
                number,
                name: String::new(),
            }];
        }
        if !can_create || !self.valid_branch_name(text) || self.has_branch(branches, text) {
            return Vec::new();
        }
        vec![BranchOffer {
            title: tr!("brulion::shell::CodeProjects", "Create branch “%1”", text),
            subtitle: tr!(
                "brulion::shell::CodeProjects",
                "From the checked-out commit, and switch to it"
            ),
            icon: "plus".to_owned(),
            kind: BranchOfferKind::Create,
            number: 0,
            name: text.to_owned(),
        }]
    }

    pub fn switch_branch(&self, folder: &str, name: &str) -> bool {
        if folder.is_empty() || !self.git_available() {
            return false;
        }
        let git = self.inner.borrow().git.clone();
        let weak = Rc::downgrade(&self.inner);
        let folder_owned = folder.to_owned();
        let name_owned = name.to_owned();
        git.checkout(folder, name, move |o| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let branch = if o.ok {
                name_owned
                    .split_once('/')
                    .map(|(_, local)| local.to_owned())
                    .unwrap_or(name_owned)
            } else {
                name_owned
            };
            rc.borrow_mut()
                .events
                .push(CodeProjectsEvent::BranchSwitched {
                    folder: folder_owned,
                    branch,
                    ok: o.ok,
                    message: o.message,
                });
        });
        true
    }

    pub fn create_branch(&self, folder: &str, name: &str) -> bool {
        if folder.is_empty() || !self.git_available() {
            return false;
        }
        let trimmed = name.trim().to_owned();
        let git = self.inner.borrow().git.clone();
        let weak = Rc::downgrade(&self.inner);
        let folder_owned = folder.to_owned();
        let branch_ev = trimmed.clone();
        git.create_branch(folder, &trimmed, move |o| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            rc.borrow_mut()
                .events
                .push(CodeProjectsEvent::BranchSwitched {
                    folder: folder_owned,
                    branch: branch_ev,
                    ok: o.ok,
                    message: o.message,
                });
        });
        true
    }

    fn remote_of(&self, folder: &str, done: impl FnOnce(String, String) + 'static) {
        let git = self.inner.borrow().git.clone();
        git.git(folder, &git_args(["remote"]), &ro_options(), move |r| {
            let remotes: Vec<String> = from_utf8(&r.out)
                .split('\n')
                .map(|l| l.trim().to_owned())
                .filter(|l| !l.is_empty())
                .collect();
            if !r.ok() || remotes.is_empty() {
                let err = if r.ok() {
                    tr!(
                        "brulion::shell::CodeProjects",
                        "The repository has no remote to fetch the pull request from."
                    )
                } else {
                    r.message()
                };
                done(String::new(), err);
                return;
            }
            let picked = if remotes.iter().any(|name| name == "origin") {
                "origin".to_owned()
            } else {
                remotes[0].clone()
            };
            done(picked, String::new());
        });
    }

    /// Checks out pull request `number` of project `id` either in the project's own folder
    /// (refused if tracked files have uncommitted changes) or in a new worktree.
    pub fn checkout_pull_request(&self, id: &str, number: i32, in_worktree: bool) -> bool {
        let repo = self.folder_of(id);
        if repo.is_empty() || number <= 0 || !self.git_available() {
            return false;
        }
        let gh = self.gh_available();
        let n = number.to_string();
        let (git, net_timeout, prefix) = {
            let s = self.inner.borrow();
            (s.git.clone(), s.network_timeout_ms, s.branch_prefix.clone())
        };
        let net = GitOptions {
            timeout_ms: net_timeout,
            ..GitOptions::default()
        };

        let weak_fail = Rc::downgrade(&self.inner);
        let id_fail = id.to_owned();
        let fail: Rc<dyn Fn(String)> = Rc::new(move |error: String| {
            if let Some(rc) = weak_fail.upgrade() {
                rc.borrow_mut()
                    .events
                    .push(CodeProjectsEvent::PullRequestCheckedOut {
                        project: id_fail.clone(),
                        number,
                        folder: String::new(),
                        branch: String::new(),
                        title: String::new(),
                        error,
                    });
            }
        });

        let weak_fin = Rc::downgrade(&self.inner);
        let id_fin = id.to_owned();
        let git_fin = git.clone();
        let n_fin = n.clone();
        let net_fin = net.clone();
        let finish: Rc<dyn Fn(String, String)> =
            Rc::new(move |folder: String, where_dir: String| {
                let weak_b = weak_fin.clone();
                let id_b = id_fin.clone();
                let git_gh = git_fin.clone();
                let n_gh = n_fin.clone();
                let net_gh = net_fin.clone();
                let where_gh = where_dir.clone();
                git_fin.git(
                    &where_dir,
                    &git_args(["branch", "--show-current"]),
                    &ro_options(),
                    move |b| {
                        let branch = first_line(&b.out);
                        if !gh {
                            if let Some(rc) = weak_b.upgrade() {
                                rc.borrow_mut().events.push(
                                    CodeProjectsEvent::PullRequestCheckedOut {
                                        project: id_b,
                                        number,
                                        folder,
                                        branch,
                                        title: String::new(),
                                        error: String::new(),
                                    },
                                );
                            }
                            return;
                        }
                        let args = vec![
                            "pr".to_owned(),
                            "view".to_owned(),
                            n_gh,
                            "--json".to_owned(),
                            "title".to_owned(),
                        ];
                        git_gh.gh(&where_gh, &args, &net_gh, move |v| {
                            let title = match parse(&v.out) {
                                Ok(Value::Object(o)) => {
                                    left(&simplified(&o.value("title").to_qstring()), 200)
                                        .to_owned()
                                }
                                _ => String::new(),
                            };
                            if let Some(rc) = weak_b.upgrade() {
                                rc.borrow_mut().events.push(
                                    CodeProjectsEvent::PullRequestCheckedOut {
                                        project: id_b,
                                        number,
                                        folder,
                                        branch,
                                        title,
                                        error: String::new(),
                                    },
                                );
                            }
                        });
                    },
                );
            });

        if !in_worktree {
            let projects = self.clone();
            let repo_status = repo.clone();
            git.status(&repo, move |s| {
                if !s.ok {
                    fail(s.error);
                    return;
                }
                let dirty = s
                    .changes
                    .iter()
                    .any(|c| c.change != Change::Untracked && c.change != Change::Ignored);
                if dirty {
                    fail(tr!(
                        "brulion::shell::CodeProjects",
                        "The project's folder has uncommitted changes: commit them first, or check the pull request out in a new worktree."
                    ));
                    return;
                }
                if gh {
                    let g = projects.inner.borrow().git.clone();
                    let args = vec!["pr".to_owned(), "checkout".to_owned(), n];
                    let repo_done = repo_status.clone();
                    g.gh(&repo_status, &args, &net, move |r| {
                        if !r.ok() {
                            fail(r.message());
                        } else {
                            finish(String::new(), repo_done);
                        }
                    });
                    return;
                }
                let p_rem = projects.clone();
                let repo_rem = repo_status.clone();
                projects.remote_of(&repo_status, move |remote, error| {
                    if remote.is_empty() {
                        fail(error);
                        return;
                    }
                    let branch = format!("{prefix}pr-{n}");
                    let g = p_rem.inner.borrow().git.clone();
                    let g_co = g.clone();
                    let fetch_args = vec![
                        "fetch".to_owned(),
                        "--".to_owned(),
                        remote,
                        format!("pull/{n}/head:{branch}"),
                    ];
                    let repo_co = repo_rem.clone();
                    g.git(&repo_rem, &fetch_args, &net, move |r| {
                        if !r.ok() {
                            fail(r.message());
                            return;
                        }
                        let repo_done = repo_co.clone();
                        g_co.checkout(&repo_co, &branch, move |o| {
                            if !o.ok {
                                fail(o.message);
                            } else {
                                finish(String::new(), repo_done);
                            }
                        });
                    });
                });
            });
            return true;
        }

        let dir = dir_file_path(&self.worktrees_root(), id);
        let projects = self.clone();
        let repo_cb = repo.clone();
        let dir_cb = dir.clone();
        self.free_name(&repo, &dir, &format!("pr-{n}"), move |branch, name| {
            let (fs, git) = {
                let s = projects.inner.borrow();
                (Arc::clone(&s.fs), s.git.clone())
            };
            fs.mkpath(&dir_cb);
            let folder = dir_file_path(&dir_cb, &name);
            if gh {
                let add_args = vec![
                    "worktree".to_owned(),
                    "add".to_owned(),
                    "--detach".to_owned(),
                    "--".to_owned(),
                    folder.clone(),
                    "HEAD".to_owned(),
                ];
                let git_gh = git.clone();
                let repo_rm = repo_cb.clone();
                git.git(&repo_cb, &add_args, &GitOptions::default(), move |added| {
                    if !added.ok() {
                        fail(added.message());
                        return;
                    }
                    let gh_args = vec!["pr".to_owned(), "checkout".to_owned(), n];
                    let git_rm = git_gh.clone();
                    let folder_done = folder.clone();
                    git_gh.gh(&folder, &gh_args, &net, move |r| {
                        if r.ok() {
                            finish(folder_done.clone(), folder_done);
                            return;
                        }
                        let why = r.message();
                        git_rm.remove_worktree(&repo_rm, &folder_done, true, move |_| {
                            fail(why);
                        });
                    });
                });
                return;
            }
            let p_rem = projects.clone();
            let repo_rem = repo_cb.clone();
            projects.remote_of(&repo_cb, move |remote, error| {
                if remote.is_empty() {
                    fail(error);
                    return;
                }
                let g = p_rem.inner.borrow().git.clone();
                let g_wt = g.clone();
                let fetch_args = vec![
                    "fetch".to_owned(),
                    "--".to_owned(),
                    remote,
                    format!("pull/{n}/head:{branch}"),
                ];
                let repo_wt = repo_rem.clone();
                g.git(&repo_rem, &fetch_args, &net, move |r| {
                    if !r.ok() {
                        fail(r.message());
                        return;
                    }
                    let folder_done = folder.clone();
                    g_wt.add_worktree(&repo_wt, &folder, "", &branch, false, move |o| {
                        if !o.ok {
                            fail(o.message);
                        } else {
                            finish(folder_done.clone(), folder_done);
                        }
                    });
                });
            });
        });
        true
    }

    /// Checks uncommitted changes in `folder`, emitting [`CodeProjectsEvent::WorktreeChecked`].
    pub fn check_worktree(&self, folder: &str) -> bool {
        if folder.is_empty() || !self.git_available() {
            return false;
        }
        let weak = Rc::downgrade(&self.inner);
        let folder_owned = folder.to_owned();
        self.worktree_changes(folder, move |changes, branch, error| {
            if let Some(rc) = weak.upgrade() {
                rc.borrow_mut()
                    .events
                    .push(CodeProjectsEvent::WorktreeChecked {
                        folder: folder_owned,
                        changes,
                        branch,
                        error,
                    });
            }
        });
        true
    }

    /// Callback variant of [`Self::check_worktree`] used by [`crate::CodeThreads`].
    pub fn worktree_changes(&self, folder: &str, done: impl FnOnce(i32, String, String) + 'static) {
        let (fs, runner, git) = {
            let s = self.inner.borrow();
            (Arc::clone(&s.fs), Rc::clone(&s.runner), s.git.clone())
        };
        if !fs.is_dir(folder) {
            runner.defer(move || done(0, String::new(), String::new()));
            return;
        }
        git.status(folder, move |s| {
            let changes = s
                .changes
                .iter()
                .filter(|c| c.change != Change::Ignored)
                .count() as i32;
            done(
                if s.ok { changes } else { -1 },
                s.status.branch.head,
                if s.ok { String::new() } else { s.error },
            );
        });
    }

    /// Queries `gh` for the pull request state of `branch` in `folder` (`"open"`, `"draft"`,
    /// `"merged"`, `"closed"`, or `""`).
    pub fn pull_request_state(
        &self,
        folder: &str,
        branch: &str,
        done: impl FnOnce(String) + 'static,
    ) {
        let (fs, runner, git) = {
            let s = self.inner.borrow();
            (Arc::clone(&s.fs), Rc::clone(&s.runner), s.git.clone())
        };
        if !self.gh_available() || branch.is_empty() || !fs.is_dir(folder) {
            runner.defer(move || done(String::new()));
            return;
        }
        git.pull_request_for(folder, branch, "", move |s| {
            done(if s.ok && s.found {
                s.pr.state
            } else {
                String::new()
            });
        });
    }

    /// Removes the linked worktree `folder` of project `id` (never the project's root folder).
    pub fn remove_worktree(&self, id: &str, folder: &str, force: bool) -> bool {
        self.remove_worktree_with(id, folder, force, |_, _| {})
    }

    /// Removes the linked worktree `folder` of project `id`, emitting
    /// [`CodeProjectsEvent::WorktreeRemoved`] and invoking `done(ok, message)`.
    pub(crate) fn remove_worktree_with(
        &self,
        id: &str,
        folder: &str,
        force: bool,
        done: impl FnOnce(bool, String) + 'static,
    ) -> bool {
        let repo = self.folder_of(id);
        if repo.is_empty()
            || folder.is_empty()
            || clean_path(folder) == clean_path(&repo)
            || !self.git_available()
        {
            return false;
        }
        let git = self.inner.borrow().git.clone();
        let weak = Rc::downgrade(&self.inner);
        let folder_owned = folder.to_owned();
        git.remove_worktree(&repo, folder, force, move |o| {
            let msg = o.message.clone();
            if let Some(rc) = weak.upgrade() {
                rc.borrow_mut()
                    .events
                    .push(CodeProjectsEvent::WorktreeRemoved {
                        folder: folder_owned,
                        ok: o.ok,
                        message: o.message,
                    });
            }
            done(o.ok, msg);
        });
        true
    }

    /// Restores a previously removed worktree at `folder` from its surviving `branch`.
    pub fn restore_worktree(&self, id: &str, folder: &str, branch: &str) -> bool {
        let repo = self.folder_of(id);
        if repo.is_empty() || folder.is_empty() || branch.is_empty() || !self.git_available() {
            return false;
        }
        let (fs, runner, git) = {
            let s = self.inner.borrow();
            (Arc::clone(&s.fs), Rc::clone(&s.runner), s.git.clone())
        };
        let weak = Rc::downgrade(&self.inner);
        let folder_owned = folder.to_owned();
        if fs.is_dir(folder) {
            runner.defer(move || {
                if let Some(rc) = weak.upgrade() {
                    rc.borrow_mut()
                        .events
                        .push(CodeProjectsEvent::WorktreeRestored {
                            folder: folder_owned,
                            ok: true,
                            message: String::new(),
                        });
                }
            });
            return true;
        }
        fs.mkpath(&parent_dir(folder));
        let git_next = git.clone();
        let repo_next = repo.clone();
        let branch_owned = branch.to_owned();
        git.git(
            &repo,
            &git_args(["worktree", "prune"]),
            &GitOptions::default(),
            move |_| {
                let folder_ev = folder_owned.clone();
                git_next.add_worktree(
                    &repo_next,
                    &folder_owned,
                    "",
                    &branch_owned,
                    false,
                    move |o| {
                        if let Some(rc) = weak.upgrade() {
                            rc.borrow_mut()
                                .events
                                .push(CodeProjectsEvent::WorktreeRestored {
                                    folder: folder_ev,
                                    ok: o.ok,
                                    message: o.message,
                                });
                        }
                    },
                );
            },
        );
        true
    }
}
