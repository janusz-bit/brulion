//! git and the GitHub CLI run for the "Code" mode — `gitcli::Client` (`src/core/gitcli/client.cpp`,
//! `client_history.cpp`, `client_files.cpp`, `checkpoints.cpp`, `client_operations.cpp`,
//! `clone.cpp`; docs/CODE-GIT.md "The client"), on the parsers of `brulion-gitcli`. Every program
//! runs through [`Runner`] — never through a shell: the arguments are a list — and its result comes
//! to the callback from a later `Runner::poll`, never from inside the call (an early failure too).
//!
//! Additional method groups live in sibling modules on the same [`GitClient`]:
//!
//! * [`crate::gitfiles`] — `file_texts`, `stage`, `unstage`, `discard`, `resolve`, `apply_hunk`,
//!   `revert_hunk`, `stage_hunk_of`, `apply_lines`, `conflict_markers`, `commit`;
//! * [`crate::gitcheckpoints`] — `new_checkpoint_id`, `checkpoint_ref`, `checkpoint`,
//!   `changes_since`, `changes_between`, `revert_between`, `restore`, `drop_checkpoints`,
//!   `checkpoints`;
//! * [`crate::gitops`] — `operation_in`, `abort_operation`, `continue_operation`,
//!   `skip_operation`, `stashes`, `stash_push`, `stash_apply`, `stash_drop`, `clone_repository`,
//!   `repository_list`.
//!
//! # Differences from the C++
//!
//! * A run's output is read when the process has ended ([`Runner`]): `max_output` cuts it then,
//!   and `clone_repository` reports progress from the final standard error rather than per chunk.
//! * `GitClient` is reference-counted (`Rc`) and cloned into its callbacks, so dropping one handle
//!   does not kill in-flight runs; use [`GitClient::stop`] (or drop the owning [`crate::codegit::CodeGit`]).

use brulion_gitcli::{
    Branch, Commit, ForkTarget, PullRequestInfo, Remote, Status, Worktree, branch_format,
    fork_target, is_safe_revision, is_valid_branch_name, is_valid_repository_name, log_format,
    parse_branches, parse_log, parse_numstat, parse_pull_request_url, parse_pull_request_view,
    parse_remotes, parse_status, parse_worktrees, subject_of,
};
use brulion_tr::tr;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use crate::codegit::{FileChange, apply_numstat, file_change_of};
use crate::host::CodeFs;
use crate::runtime::{
    GitOptions, RunResult, RunSpec, Runner, gh_command, git_command, output_lines,
};
use brulion_codefiles::{FileStat, ViewerFs};
use brulion_gitcli::EntryKind;

/// The result of an action (commit, push, a branch …).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub ok: bool,
    /// For the user: what was done, or why it failed.
    pub message: String,
    /// A pull request's (or repository's) address.
    pub url: String,
    /// What it made: a commit's id, a worktree's folder.
    pub value: String,
}

pub(crate) fn failed(message: String) -> Outcome {
    Outcome {
        message,
        ..Outcome::default()
    }
}

pub(crate) fn succeeded(message: String) -> Outcome {
    Outcome {
        ok: true,
        message,
        ..Outcome::default()
    }
}

/// Where a folder is in git ([`GitClient::repository`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoInfo {
    pub is_repo: bool,
    pub error: String,
    /// The work tree's top-level folder.
    pub top_level: String,
    /// This work tree's git folder (".git", or ".git/worktrees/<name>" of a linked worktree).
    pub git_dir: String,
    /// The repository's shared git folder (the main ".git").
    pub common_dir: String,
    pub bare: bool,
}

/// `git status` with the lines added / deleted per file.
#[derive(Clone, Debug, Default)]
pub struct StatusReport {
    pub ok: bool,
    pub error: String,
    pub status: Status,
    /// Every entry but ignored ones, in git's order.
    pub changes: Vec<FileChange>,
}

/// The branches ([`GitClient::branches`]), the most recently committed first.
#[derive(Clone, Debug, Default)]
pub struct BranchList {
    pub ok: bool,
    pub error: String,
    pub branches: Vec<Branch>,
}

#[derive(Clone, Debug, Default)]
pub struct WorktreeList {
    pub ok: bool,
    pub error: String,
    pub worktrees: Vec<Worktree>,
}

#[derive(Clone, Debug, Default)]
pub struct CommitList {
    pub ok: bool,
    pub error: String,
    pub commits: Vec<Commit>,
}

#[derive(Clone, Debug, Default)]
pub struct RemoteList {
    pub ok: bool,
    pub error: String,
    pub remotes: Vec<Remote>,
}

/// The branch a repository's work goes into.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DefaultBranch {
    /// Found (origin/HEAD, else a branch main or master).
    pub ok: bool,
    /// The branch's name ("main").
    pub name: String,
    /// What to compare with: the remote-tracking branch when there is one ("origin/main"), else
    /// the local one ("main").
    pub reference: String,
}

/// The pull request of a branch.
#[derive(Clone, Debug, Default)]
pub struct PullRequestStatus {
    /// gh answered (a pull request or none).
    pub ok: bool,
    pub error: String,
    /// The branch has one (`pr` holds it).
    pub found: bool,
    pub pr: PullRequestInfo,
}

/// A pull request to open.
#[derive(Clone, Debug, Default)]
pub struct PullRequest {
    pub title: String,
    pub body: String,
    pub draft: bool,
    /// The branch it is from (`--head`): "branch", or "owner:branch" from a fork; "" gh's own
    /// choice (the current branch).
    pub head: String,
    /// The branch it goes into (`--base`); "" the repository's default.
    pub base: String,
    /// The repository it is opened in (`--repo`, "owner/name"); "" the folder's.
    pub repo: String,
}

struct ClientInner {
    runner: Rc<Runner>,
    fs: Arc<dyn CodeFs>,
    git: RefCell<String>,
    gh: RefCell<String>,
    local_timeout_ms: Cell<u64>,
    network_timeout_ms: Cell<u64>,
    commit_timeout_ms: Cell<u64>,
    clone_timeout_ms: Cell<u64>,
}

/// The most untracked files whose lines [`GitClient::status`] counts.
pub const MAX_COUNTED_UNTRACKED: usize = 2000;

/// A temporary folder on [`CodeFs`] removed automatically when the last handle drops.
pub(crate) struct TempDirGuard {
    fs: Arc<dyn CodeFs>,
    path: String,
}

impl TempDirGuard {
    pub(crate) fn new(fs: &Arc<dyn CodeFs>, prefix: &str) -> Result<Self, String> {
        let path = fs.make_temp_dir(prefix)?;
        Ok(Self {
            fs: Arc::clone(fs),
            path,
        })
    }

    pub(crate) fn file_path(&self, name: &str) -> String {
        in_tree(&self.path, name)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = self.fs.remove_dir_all(&self.path);
    }
}

/// `folder` + "/" + `path` (a '/'-separated path inside the work tree).
pub(crate) fn in_tree(folder: &str, path: &str) -> String {
    if folder.ends_with('/') {
        format!("{folder}{path}")
    } else {
        format!("{folder}/{path}")
    }
}

/// Parent relative folder of `path` ("" at the root).
pub(crate) fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

/// No folder on the way to `path` is a symbolic link (a deletion never leaves the work tree).
pub(crate) fn plain_way(fs: &Arc<dyn CodeFs>, root: &str, path: &str) -> bool {
    let mut dir = parent_of(path);
    while !dir.is_empty() {
        if fs.is_symlink(&in_tree(root, dir)) {
            return false;
        }
        dir = parent_of(dir);
    }
    true
}

pub(crate) fn nul_list(paths: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for p in paths {
        out.extend_from_slice(p.as_bytes());
        out.push(0);
    }
    out
}

/// git and gh for one app; cheap to clone (the callbacks hold a clone).
#[derive(Clone)]
pub struct GitClient {
    inner: Rc<ClientInner>,
}

impl std::fmt::Debug for GitClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitClient")
            .field("git", &*self.inner.git.borrow())
            .field("gh", &*self.inner.gh.borrow())
            .finish()
    }
}

/// An argument list.
pub fn args<const N: usize>(a: [&str; N]) -> Vec<String> {
    a.iter().map(|s| (*s).to_string()).collect()
}

/// A file's or folder's kind on disk.
pub(crate) fn stat_of(fs: &Arc<dyn CodeFs>, path: &str) -> FileStat {
    let fs: &dyn CodeFs = fs.as_ref();
    ViewerFs::stat(fs, path)
}

const DEFAULT_MAX_OUTPUT: usize = 256 * 1024 * 1024;

pub(crate) fn ro() -> GitOptions {
    GitOptions {
        read_only: true,
        ..GitOptions::default()
    }
}

/// gh's error for the user: how to sign in when it is that, else its own words.
fn gh_message(r: &RunResult) -> String {
    let err = &r.err;
    if r.failure.is_empty()
        && (err.contains("gh auth login")
            || brulion_qt::contains_ignoring_case(err, "not logged in")
            || err.contains("GH_TOKEN"))
    {
        return tr!(
            "GitMessages",
            "Sign in to GitHub first: run “gh auth login” in a terminal"
        );
    }
    r.message()
}

fn finish_status(
    mut report: StatusReport,
    numstat: Vec<brulion_gitcli::NumstatEntry>,
    done: Box<dyn FnOnce(StatusReport)>,
) {
    apply_numstat(&mut report.changes, &numstat);
    done(report);
}

fn status_with_base(
    client: GitClient,
    folder: String,
    untracked: Vec<String>,
    base: String,
    report: StatusReport,
    done: Box<dyn FnOnce(StatusReport)>,
) {
    let diff = vec![
        "diff".to_string(),
        base,
        "--numstat".to_string(),
        "-z".to_string(),
        "-M".to_string(),
        "--no-ext-diff".to_string(),
        "--no-textconv".to_string(),
    ];
    if untracked.is_empty() {
        client.git(&folder, &diff, &ro(), move |d| {
            let numstat = if d.ok() {
                parse_numstat(&d.out)
            } else {
                Vec::new()
            };
            finish_status(report, numstat, done);
        });
        return;
    }
    // The untracked files as intent-to-add in a copy of the index: `git diff` counts their lines
    // with the rest, and nothing of the user's index changes.
    let next = client.clone();
    let dir = folder.clone();
    client.git(
        &folder,
        &args(["rev-parse", "--path-format=absolute", "--git-path", "index"]),
        &ro(),
        move |p| {
            let temp = if p.ok() {
                TempDirGuard::new(next.fs(), "brulion-status-").ok()
            } else {
                None
            };
            let Some(temp) = temp else {
                next.git(&dir, &diff, &ro(), move |d| {
                    let numstat = if d.ok() {
                        parse_numstat(&d.out)
                    } else {
                        Vec::new()
                    };
                    finish_status(report, numstat, done);
                });
                return;
            };
            let index_path = brulion_qt::from_utf8(&p.out).trim().to_string();
            let temp_index = temp.file_path("index");
            // (With its time: what is racily clean in it stays so.)
            if stat_of(next.fs(), &index_path) != FileStat::Missing
                && !next.fs().copy_with_mtime(&index_path, &temp_index)
            {
                let _ = next.fs().remove_file(&temp_index);
            }
            let add = GitOptions {
                no_hooks: true,
                env: vec![
                    ("GIT_INDEX_FILE".to_string(), temp_index.clone()),
                    ("GIT_LITERAL_PATHSPECS".to_string(), "1".to_string()),
                ],
                input: nul_list(&untracked),
                ..GitOptions::default()
            };
            let last = next.clone();
            let place = dir.clone();
            next.git(
                &dir,
                &args([
                    "-c",
                    "core.splitIndex=false",
                    "add",
                    "--intent-to-add",
                    "--pathspec-from-file=-",
                    "--pathspec-file-nul",
                ]),
                &add,
                move |a| {
                    let mut o = ro();
                    if a.ok() {
                        o.env.push(("GIT_INDEX_FILE".to_string(), temp_index));
                    }
                    last.git(&place, &diff, &o, move |d| {
                        let _keep = temp;
                        let numstat = if d.ok() {
                            parse_numstat(&d.out)
                        } else {
                            Vec::new()
                        };
                        finish_status(report, numstat, done);
                    });
                },
            );
        },
    );
}

impl GitClient {
    /// `git` / `gh` are the programs ("" none: every call fails with a message).
    pub fn new(runner: Rc<Runner>, fs: Arc<dyn CodeFs>, git: &str, gh: &str) -> Self {
        Self {
            inner: Rc::new(ClientInner {
                runner,
                fs,
                git: RefCell::new(git.to_string()),
                gh: RefCell::new(gh.to_string()),
                local_timeout_ms: Cell::new(60_000),
                network_timeout_ms: Cell::new(180_000),
                commit_timeout_ms: Cell::new(300_000),
                clone_timeout_ms: Cell::new(3_600_000),
            }),
        }
    }

    pub fn git_program(&self) -> String {
        self.inner.git.borrow().clone()
    }

    pub fn set_git_program(&self, program: &str) {
        *self.inner.git.borrow_mut() = program.to_string();
    }

    pub fn gh_program(&self) -> String {
        self.inner.gh.borrow().clone()
    }

    pub fn set_gh_program(&self, program: &str) {
        *self.inner.gh.borrow_mut() = program.to_string();
    }

    /// Time limits: local commands (default 60 s), network ones (push, pull, gh: 180 s), a commit
    /// with its hooks (300 s).
    pub fn set_timeouts(&self, local_ms: u64, network_ms: u64, commit_ms: u64) {
        self.inner.local_timeout_ms.set(local_ms);
        self.inner.network_timeout_ms.set(network_ms);
        self.inner.commit_timeout_ms.set(commit_ms);
    }

    pub fn local_timeout_ms(&self) -> u64 {
        self.inner.local_timeout_ms.get()
    }

    pub fn set_local_timeout_ms(&self, ms: u64) {
        self.inner.local_timeout_ms.set(ms);
    }

    pub fn network_timeout_ms(&self) -> u64 {
        self.inner.network_timeout_ms.get()
    }

    pub fn set_network_timeout_ms(&self, ms: u64) {
        self.inner.network_timeout_ms.set(ms);
    }

    /// A commit's time limit (its hooks run).
    pub fn commit_timeout_ms(&self) -> u64 {
        self.inner.commit_timeout_ms.get()
    }

    pub fn set_commit_timeout_ms(&self, ms: u64) {
        self.inner.commit_timeout_ms.set(ms);
    }

    /// A clone's time limit (default 1 hour).
    pub fn clone_timeout_ms(&self) -> u64 {
        self.inner.clone_timeout_ms.get()
    }

    pub fn set_clone_timeout_ms(&self, ms: u64) {
        self.inner.clone_timeout_ms.set(ms);
    }

    /// Runs currently going on through this client's runner.
    pub fn running(&self) -> usize {
        self.inner.runner.running()
    }

    /// Stops the runs named `tag` (`GitOptions::tag`): each ends as failed, `"Stopped"`.
    pub fn stop(&self, tag: &str) -> bool {
        self.inner.runner.stop(tag)
    }

    /// The project's files the client reads (its folders, the conflict markers of a file).
    pub(crate) fn fs(&self) -> &Arc<dyn CodeFs> {
        &self.inner.fs
    }

    /// The runner the client runs its programs through.
    pub fn runner(&self) -> &Rc<Runner> {
        &self.inner.runner
    }

    pub(crate) fn later(&self, f: impl FnOnce() + 'static) {
        self.inner.runner.defer(f);
    }

    fn network(&self) -> GitOptions {
        GitOptions {
            timeout_ms: self.inner.network_timeout_ms.get(),
            ..GitOptions::default()
        }
    }

    fn start(
        &self,
        command: brulion_host::Command,
        options: &GitOptions,
        name: &str,
        done: impl FnOnce(RunResult) + 'static,
    ) {
        let spec = RunSpec {
            timeout_ms: if options.timeout_ms > 0 {
                options.timeout_ms
            } else {
                self.inner.local_timeout_ms.get()
            },
            max_output: if options.max_output > 0 {
                options.max_output
            } else {
                DEFAULT_MAX_OUTPUT
            },
            tag: options.tag.clone(),
            name: name.to_string(),
        };
        self.inner.runner.run(command, &spec, done);
    }

    /// `git -C <folder> <arguments>`.
    pub fn git(
        &self,
        folder: &str,
        arguments: &[String],
        options: &GitOptions,
        done: impl FnOnce(RunResult) + 'static,
    ) {
        let program = self.git_program();
        if program.is_empty() {
            let r = RunResult {
                exit_code: -1,
                failure: tr!(
                    "GitMessages",
                    "git is not installed (it was not found on PATH)"
                ),
                ..RunResult::default()
            };
            self.later(move || done(r));
            return;
        }
        let command = git_command(&program, folder, arguments, options);
        self.start(command, options, "git", done);
    }

    /// `gh <arguments>` in `folder`.
    pub fn gh(
        &self,
        folder: &str,
        arguments: &[String],
        options: &GitOptions,
        done: impl FnOnce(RunResult) + 'static,
    ) {
        let program = self.gh_program();
        if program.is_empty() {
            let r = RunResult {
                exit_code: -1,
                failure: tr!("GitMessages", "The GitHub CLI (gh) is not installed"),
                ..RunResult::default()
            };
            self.later(move || done(r));
            return;
        }
        let mut o = options.clone();
        if o.timeout_ms == 0 {
            o.timeout_ms = self.inner.network_timeout_ms.get();
        }
        let command = gh_command(&program, folder, arguments, &o);
        self.start(command, &o, "gh", done);
    }

    // ---- Reading ------------------------------------------------------------------------------

    /// Whether `folder` is in a work tree, and its folders.
    pub fn repository(&self, folder: &str, done: impl FnOnce(RepoInfo) + 'static) {
        let is_dir = !folder.is_empty() && stat_of(&self.inner.fs, folder) == FileStat::Folder;
        if !is_dir {
            let info = RepoInfo {
                error: if folder.is_empty() {
                    tr!("GitMessages", "No folder")
                } else {
                    tr!("GitMessages", "The folder does not exist")
                },
                ..RepoInfo::default()
            };
            self.later(move || done(info));
            return;
        }
        self.git(
            folder,
            &args([
                "rev-parse",
                "--is-bare-repository",
                "--path-format=absolute",
                "--absolute-git-dir",
                "--git-common-dir",
                "--show-toplevel",
            ]),
            &ro(),
            move |r| {
                let lines = output_lines(&r.out);
                let mut info = RepoInfo::default();
                if lines.first().map(String::as_str) == Some("true") {
                    info.bare = true;
                    info.git_dir = lines.get(1).cloned().unwrap_or_default();
                    info.common_dir = lines.get(2).cloned().unwrap_or_default();
                    info.error = tr!("GitMessages", "A bare repository has no working tree");
                    done(info);
                    return;
                }
                if !r.ok() || lines.len() < 4 {
                    info.error = r.message();
                    done(info);
                    return;
                }
                info.is_repo = true;
                info.git_dir = lines[1].clone();
                info.common_dir = lines[2].clone();
                info.top_level = lines[3].clone();
                done(info);
            },
        );
    }

    /// `git status` with the lines added / deleted per file against HEAD (untracked files counted
    /// through a temporary index with them as intent-to-add; at most [`MAX_COUNTED_UNTRACKED`]).
    pub fn status(&self, folder: &str, done: impl FnOnce(StatusReport) + 'static) {
        let client = self.clone();
        let folder = folder.to_string();
        self.git(
            &folder.clone(),
            &args([
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "--untracked-files=all",
            ]),
            &ro(),
            move |r| {
                let mut report = StatusReport::default();
                if !r.ok() {
                    report.error = r.message();
                    done(report);
                    return;
                }
                report.ok = true;
                report.status = parse_status(&r.out);
                let mut untracked: Vec<String> = Vec::new();
                for e in &report.status.entries {
                    if e.kind == EntryKind::Ignored {
                        continue;
                    }
                    report.changes.push(file_change_of(e));
                    // (An untracked folder — a repository inside — ends with '/': no lines to count.)
                    if e.kind == EntryKind::Untracked
                        && !e.path.ends_with('/')
                        && untracked.len() < MAX_COUNTED_UNTRACKED
                    {
                        untracked.push(e.path.clone());
                    }
                }
                if report.changes.is_empty() {
                    done(report);
                    return;
                }
                let done: Box<dyn FnOnce(StatusReport)> = Box::new(done);
                if !report.status.branch.initial {
                    status_with_base(client, folder, untracked, "HEAD".to_string(), report, done);
                    return;
                }
                let next = client.clone();
                let dir = folder.clone();
                client.git(
                    &folder,
                    &args(["hash-object", "-t", "tree", "--stdin"]),
                    &ro(),
                    move |e| {
                        let empty = brulion_qt::from_utf8(&e.out).trim().to_string();
                        if !e.ok() || empty.is_empty() {
                            finish_status(report, Vec::new(), done);
                            return;
                        }
                        status_with_base(next, dir, untracked, empty, report, done);
                    },
                );
            },
        );
    }

    /// Local and remote-tracking branches, the most recently committed first.
    pub fn branches(&self, folder: &str, done: impl FnOnce(BranchList) + 'static) {
        let mut a = args(["branch", "-a", "--sort=-committerdate"]);
        a.push(format!("--format={}", branch_format()));
        self.git(folder, &a, &ro(), move |r| {
            let mut list = BranchList {
                ok: r.ok(),
                ..BranchList::default()
            };
            if r.ok() {
                list.branches = parse_branches(&r.out);
            } else {
                list.error = r.message();
            }
            done(list);
        });
    }

    pub fn worktrees(&self, folder: &str, done: impl FnOnce(WorktreeList) + 'static) {
        let client = self.clone();
        let folder = folder.to_string();
        let finish = move |r: RunResult| {
            let mut list = WorktreeList {
                ok: r.ok(),
                ..WorktreeList::default()
            };
            if r.ok() {
                list.worktrees = parse_worktrees(&r.out);
            } else {
                list.error = r.message();
            }
            done(list);
        };
        // `-z` came with git 2.36: without it the porcelain is a line a field, which
        // parse_worktrees reads too.
        self.git(
            &folder.clone(),
            &args(["worktree", "list", "--porcelain", "-z"]),
            &ro(),
            move |r| {
                if !r.ok() && r.err.contains("unknown switch") {
                    client.git(
                        &folder,
                        &args(["worktree", "list", "--porcelain"]),
                        &ro(),
                        finish,
                    );
                    return;
                }
                finish(r);
            },
        );
    }

    // ---- Actions ------------------------------------------------------------------------------

    /// `git add -A`, then `git commit` with `message` (standard input; the repository's hooks
    /// run). `Outcome::value`: the new commit's id.
    pub fn commit_all(&self, folder: &str, message: &str, done: impl FnOnce(Outcome) + 'static) {
        if subject_of(message).is_empty() {
            self.later(move || done(failed(tr!("GitMessages", "Write a commit message first"))));
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let message = message.to_string();
        self.git(
            &folder.clone(),
            &args(["add", "-A"]),
            &GitOptions::default(),
            move |a| {
                if !a.ok() {
                    done(failed(a.message()));
                    return;
                }
                let c = GitOptions {
                    input: message.into_bytes(),
                    timeout_ms: client.inner.commit_timeout_ms.get(),
                    ..GitOptions::default()
                };
                let next = client.clone();
                let dir = folder.clone();
                client.git(&folder, &args(["commit", "--file=-"]), &c, move |r| {
                    if !r.ok() {
                        if r.failure.is_empty()
                            && brulion_qt::from_utf8(&r.out).contains("nothing to commit")
                        {
                            done(failed(tr!("GitMessages", "Nothing to commit")));
                        } else {
                            done(failed(r.message()));
                        }
                        return;
                    }
                    next.git(&dir, &args(["rev-parse", "HEAD"]), &ro(), move |h| {
                        let value = brulion_qt::from_utf8(&h.out).trim().to_string();
                        let message = if value.is_empty() {
                            tr!("GitMessages", "Committed")
                        } else {
                            tr!("GitMessages", "Committed %1", brulion_qt::left(&value, 7))
                        };
                        done(Outcome {
                            ok: true,
                            message,
                            value,
                            ..Outcome::default()
                        });
                    });
                });
            },
        );
    }

    /// `git push`; without an upstream `git push -u <remote> <branch>` (origin, else the only
    /// remote). Not on a detached HEAD.
    pub fn push(&self, folder: &str, done: impl FnOnce(Outcome) + 'static) {
        let client = self.clone();
        let folder = folder.to_string();
        self.git(
            &folder.clone(),
            &args(["symbolic-ref", "-q", "--short", "HEAD"]),
            &ro(),
            move |h| {
                let branch = brulion_qt::from_utf8(&h.out).trim().to_string();
                if !h.ok() || branch.is_empty() {
                    done(failed(if h.failure.is_empty() {
                        tr!(
                            "GitMessages",
                            "HEAD is detached: switch to a branch to push it"
                        )
                    } else {
                        h.failure.clone()
                    }));
                    return;
                }
                let net = client.network();
                let next = client.clone();
                client.git(
                    &folder.clone(),
                    &args([
                        "rev-parse",
                        "--abbrev-ref",
                        "--symbolic-full-name",
                        "@{upstream}",
                    ]),
                    &ro(),
                    move |u| {
                        let upstream = brulion_qt::from_utf8(&u.out).trim().to_string();
                        if u.ok() && !upstream.is_empty() {
                            next.git(&folder, &args(["push"]), &net, move |p| {
                                done(if p.ok() {
                                    succeeded(tr!(
                                        "GitMessages",
                                        "Pushed %1 to %2",
                                        branch,
                                        upstream
                                    ))
                                } else {
                                    failed(p.message())
                                });
                            });
                            return;
                        }
                        let last = next.clone();
                        next.git(&folder.clone(), &args(["remote"]), &ro(), move |rm| {
                            let remotes = output_lines(&rm.out);
                            if !rm.ok() || remotes.is_empty() {
                                done(failed(if rm.ok() {
                                    tr!("GitMessages", "The repository has no remote to push to")
                                } else {
                                    rm.message()
                                }));
                                return;
                            }
                            let remote = if remotes.iter().any(|r| r == "origin") {
                                "origin".to_string()
                            } else {
                                remotes[0].trim().to_string()
                            };
                            let push = vec![
                                "push".to_string(),
                                "-u".to_string(),
                                remote.clone(),
                                branch.clone(),
                            ];
                            last.git(&folder, &push, &net, move |p| {
                                done(if p.ok() {
                                    succeeded(tr!("GitMessages", "Pushed %1 to %2", branch, remote))
                                } else {
                                    failed(p.message())
                                });
                            });
                        });
                    },
                );
            },
        );
    }

    /// `git pull --ff-only`.
    pub fn pull(&self, folder: &str, done: impl FnOnce(Outcome) + 'static) {
        let net = self.network();
        self.git(folder, &args(["pull", "--ff-only"]), &net, move |r| {
            if !r.ok() {
                done(failed(r.message()));
                return;
            }
            done(succeeded(
                if brulion_qt::from_utf8(&r.out).contains("Already up to date") {
                    tr!("GitMessages", "Already up to date")
                } else {
                    tr!("GitMessages", "Pulled")
                },
            ));
        });
    }

    /// `git fetch --prune --quiet`: what ahead / behind and pull see, without touching the work
    /// tree.
    pub fn fetch(&self, folder: &str, done: impl FnOnce(Outcome) + 'static) {
        let net = self.network();
        self.git(
            folder,
            &args(["fetch", "--prune", "--quiet"]),
            &net,
            move |r| {
                done(if r.ok() {
                    succeeded(tr!("GitMessages", "Fetched"))
                } else {
                    failed(r.message())
                });
            },
        );
    }

    /// `git switch -c <name>`: a new branch from HEAD, the work tree's changes kept.
    pub fn create_branch(&self, folder: &str, name: &str, done: impl FnOnce(Outcome) + 'static) {
        if !is_valid_branch_name(name) {
            let name = name.to_string();
            self.later(move || {
                done(failed(tr!(
                    "GitMessages",
                    "“%1” cannot be a branch's name",
                    name
                )))
            });
            return;
        }
        let shown = name.to_string();
        self.git(
            folder,
            &args(["switch", "-c", name]),
            &GitOptions::default(),
            move |r| {
                done(if r.ok() {
                    succeeded(tr!("GitMessages", "Created the branch %1", shown))
                } else {
                    failed(r.message())
                });
            },
        );
    }

    /// `git switch <name>`; a remote-tracking branch ("origin/x") without a local one:
    /// `git switch --track <name>`.
    pub fn checkout(&self, folder: &str, name: &str, done: impl FnOnce(Outcome) + 'static) {
        if !is_valid_branch_name(name) {
            let name = name.to_string();
            self.later(move || {
                done(failed(tr!(
                    "GitMessages",
                    "“%1” cannot be a branch's name",
                    name
                )))
            });
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let name = name.to_string();
        let switch_to = {
            let client = client.clone();
            let folder = folder.clone();
            let name = name.clone();
            move |a: Vec<String>| {
                client.git(&folder, &a, &GitOptions::default(), move |r| {
                    done(if r.ok() {
                        succeeded(tr!("GitMessages", "Switched to %1", name))
                    } else {
                        failed(r.message())
                    });
                });
            }
        };
        let local = vec![
            "show-ref".to_string(),
            "--verify".to_string(),
            "--quiet".to_string(),
            format!("refs/heads/{name}"),
        ];
        self.git(&folder.clone(), &local, &ro(), move |l| {
            if l.ok() {
                switch_to(vec!["switch".to_string(), name]);
                return;
            }
            let remote = vec![
                "show-ref".to_string(),
                "--verify".to_string(),
                "--quiet".to_string(),
                format!("refs/remotes/{name}"),
            ];
            client.git(&folder, &remote, &ro(), move |r| {
                if r.ok() {
                    switch_to(vec!["switch".to_string(), "--track".to_string(), name]);
                } else {
                    switch_to(vec!["switch".to_string(), name]);
                }
            });
        });
    }

    fn target_of(folder: &str, path: &str) -> String {
        brulion_qt::clean_path(&if path.starts_with('/') {
            path.to_string()
        } else {
            format!("{}/{path}", brulion_qt::clean_path(folder))
        })
    }

    /// `git worktree add [-b <branch>] -- <path> [<base>]` (`path` relative to `folder` when not
    /// absolute). `Outcome::value`: the worktree's folder.
    pub fn add_worktree(
        &self,
        folder: &str,
        path: &str,
        branch: &str,
        base: &str,
        no_checkout: bool,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        let target = Self::target_of(folder, path);
        let bad_branch = !branch.is_empty() && !is_valid_branch_name(branch);
        if path.trim().is_empty() || bad_branch || base.starts_with('-') {
            let branch = branch.to_string();
            self.later(move || {
                done(failed(if bad_branch {
                    tr!("GitMessages", "“%1” cannot be a branch's name", branch)
                } else {
                    tr!("GitMessages", "No folder for the worktree")
                }))
            });
            return;
        }
        let mut a = args(["worktree", "add"]);
        if no_checkout {
            a.push("--no-checkout".to_string());
        }
        if !branch.is_empty() {
            a.push("-b".to_string());
            a.push(branch.to_string());
        }
        a.push("--".to_string());
        a.push(target.clone());
        if !base.is_empty() {
            a.push(base.to_string());
        }
        self.git(folder, &a, &GitOptions::default(), move |r| {
            let mut o = if r.ok() {
                succeeded(tr!("GitMessages", "Added a worktree at %1", target))
            } else {
                failed(r.message())
            };
            o.value = target;
            done(o);
        });
    }

    /// `git worktree remove [--force] -- <path>` (without force git refuses one with changes).
    pub fn remove_worktree(
        &self,
        folder: &str,
        path: &str,
        force: bool,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        let target = Self::target_of(folder, path);
        let mut a = args(["worktree", "remove"]);
        if force {
            a.push("--force".to_string());
        }
        a.push("--".to_string());
        a.push(target.clone());
        self.git(folder, &a, &GitOptions::default(), move |r| {
            done(if r.ok() {
                succeeded(tr!("GitMessages", "Removed the worktree %1", target))
            } else {
                failed(r.message())
            });
        });
    }

    /// `gh pr create --title … --body … [--draft] [--head …] [--base …] [--repo …]`;
    /// `Outcome::url` the pull request's address — also when one exists already for the branch
    /// (ok, with that message).
    pub fn create_pull_request(
        &self,
        folder: &str,
        request: &PullRequest,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        if request.title.trim().is_empty() {
            self.later(move || done(failed(tr!("GitMessages", "A pull request needs a title"))));
            return;
        }
        if self.gh_program().is_empty() {
            self.later(move || {
                done(failed(tr!(
                    "GitMessages",
                    "The GitHub CLI (gh) is not installed: install it to create pull requests"
                )))
            });
            return;
        }
        let mut a = vec![
            "pr".to_string(),
            "create".to_string(),
            "--title".to_string(),
            request.title.trim().to_string(),
            "--body".to_string(),
            request.body.clone(),
        ];
        if request.draft {
            a.push("--draft".to_string());
        }
        for (flag, value) in [
            ("--head", &request.head),
            ("--base", &request.base),
            ("--repo", &request.repo),
        ] {
            if !value.is_empty() {
                a.push(flag.to_string());
                a.push(value.clone());
            }
        }
        self.gh(folder, &a, &GitOptions::default(), move |r| {
            let all = format!("{}\n{}", brulion_qt::from_utf8(&r.out), r.err);
            let url = parse_pull_request_url(&all);
            let mut o = Outcome {
                url: url.clone(),
                ..Outcome::default()
            };
            if r.ok() {
                o.ok = true;
                o.message = tr!("GitMessages", "Created the pull request");
            } else if r.failure.is_empty() && r.err.contains("already exists") && !url.is_empty() {
                o.ok = true;
                o.message = tr!(
                    "GitMessages",
                    "A pull request for this branch exists already"
                );
            } else if r.failure.is_empty()
                && (r.err.contains("gh auth login")
                    || brulion_qt::contains_ignoring_case(&r.err, "not logged in")
                    || r.err.contains("GH_TOKEN"))
            {
                o.message = tr!(
                    "GitMessages",
                    "Sign in to GitHub first: run “gh auth login” in a terminal"
                );
            } else {
                o.message = r.message();
            }
            done(o);
        });
    }

    // ---- History, branches, remotes -------------------------------------------------------------

    /// The newest `max` commits of `revision` ("" HEAD), newest first. None in a new repository.
    pub fn log(
        &self,
        folder: &str,
        revision: &str,
        max: i32,
        done: impl FnOnce(CommitList) + 'static,
    ) {
        let rev = if revision.is_empty() {
            "HEAD".to_string()
        } else {
            revision.to_string()
        };
        if !is_safe_revision(&rev) {
            self.later(move || {
                done(CommitList {
                    error: tr!("GitMessages", "Not a revision: %1", rev),
                    ..CommitList::default()
                })
            });
            return;
        }
        let a = vec![
            "log".to_string(),
            "--no-color".to_string(),
            "-n".to_string(),
            max.clamp(1, 10_000).to_string(),
            format!("--format={}", log_format()),
            rev,
            "--".to_string(),
        ];
        let head = revision.is_empty();
        self.git(folder, &a, &ro(), move |r| {
            let mut list = CommitList::default();
            // (A new repository: no commits, not an error.)
            if !r.ok()
                && r.failure.is_empty()
                && head
                && (r.err.contains("does not have any commits")
                    || r.err.contains("bad revision 'HEAD'")
                    || r.err.contains("unknown revision"))
            {
                list.ok = true;
                done(list);
                return;
            }
            list.ok = r.ok();
            if r.ok() {
                list.commits = parse_log(&r.out);
            } else {
                list.error = r.message();
            }
            done(list);
        });
    }

    /// `git merge-base a b`: `Outcome::value` the commit ("" none in common: not ok).
    pub fn merge_base(&self, folder: &str, a: &str, b: &str, done: impl FnOnce(Outcome) + 'static) {
        if !is_safe_revision(a) || !is_safe_revision(b) {
            self.later(move || done(failed(tr!("GitMessages", "Not a revision to compare with"))));
            return;
        }
        let (a, b) = (a.to_string(), b.to_string());
        self.git(
            folder,
            &["merge-base".to_string(), a.clone(), b.clone()],
            &ro(),
            move |r| {
                let value = brulion_qt::from_utf8(&r.out).trim().to_string();
                let ok = r.ok() && !value.is_empty();
                let message = if ok {
                    String::new()
                } else if r.failure.is_empty() && r.exit_code == 1 {
                    tr!("GitMessages", "%1 and %2 have no commit in common", a, b)
                } else {
                    r.message()
                };
                done(Outcome {
                    ok,
                    message,
                    value,
                    ..Outcome::default()
                });
            },
        );
    }

    /// The repository's default branch: origin/HEAD's, else main or master (local or
    /// remote-tracking), else the branch init.defaultBranch names when it exists.
    pub fn default_branch(&self, folder: &str, done: impl FnOnce(DefaultBranch) + 'static) {
        let client = self.clone();
        let folder = folder.to_string();
        self.git(
            &folder.clone(),
            &args(["symbolic-ref", "-q", "--short", "refs/remotes/origin/HEAD"]),
            &ro(),
            move |head| {
                let remote_head = brulion_qt::from_utf8(&head.out).trim().to_string(); // "origin/main"
                if head.ok() && remote_head.starts_with("origin/") && remote_head.len() > 7 {
                    done(DefaultBranch {
                        ok: true,
                        name: remote_head[7..].to_string(),
                        reference: remote_head,
                    });
                    return;
                }
                // main / master, the remote-tracking ones first, and init.defaultBranch's name.
                let next = client.clone();
                client.git(
                    &folder.clone(),
                    &args([
                        "for-each-ref",
                        "--format=%(refname)",
                        "refs/heads/main",
                        "refs/heads/master",
                        "refs/remotes/origin/main",
                        "refs/remotes/origin/master",
                    ]),
                    &ro(),
                    move |refs| {
                        let found = output_lines(&refs.out);
                        for name in ["main", "master"] {
                            let remote = found.contains(&format!("refs/remotes/origin/{name}"));
                            if remote || found.contains(&format!("refs/heads/{name}")) {
                                done(DefaultBranch {
                                    ok: true,
                                    name: name.to_string(),
                                    reference: if remote {
                                        format!("origin/{name}")
                                    } else {
                                        name.to_string()
                                    },
                                });
                                return;
                            }
                        }
                        let last = next.clone();
                        next.git(
                            &folder.clone(),
                            &args(["config", "--get", "init.defaultBranch"]),
                            &ro(),
                            move |config| {
                                let name = brulion_qt::from_utf8(&config.out).trim().to_string();
                                if !config.ok() || !is_valid_branch_name(&name) {
                                    done(DefaultBranch::default());
                                    return;
                                }
                                let verify = vec![
                                    "show-ref".to_string(),
                                    "--verify".to_string(),
                                    "--quiet".to_string(),
                                    format!("refs/heads/{name}"),
                                ];
                                last.git(&folder, &verify, &ro(), move |exists| {
                                    let mut d = DefaultBranch {
                                        ok: exists.ok(),
                                        ..DefaultBranch::default()
                                    };
                                    if d.ok {
                                        d.name = name.clone();
                                        d.reference = name;
                                    }
                                    done(d);
                                });
                            },
                        );
                    },
                );
            },
        );
    }

    /// `git remote -v`.
    pub fn remotes(&self, folder: &str, done: impl FnOnce(RemoteList) + 'static) {
        self.git(folder, &args(["remote", "-v"]), &ro(), move |r| {
            let mut list = RemoteList {
                ok: r.ok(),
                ..RemoteList::default()
            };
            if r.ok() {
                list.remotes = parse_remotes(&r.out);
            } else {
                list.error = r.message();
            }
            done(list);
        });
    }

    /// Where a pull request of `branch` goes from a fork (the remotes and the branch's push
    /// remote, `%(push:remotename)`): an empty [`ForkTarget`] when it is no fork.
    pub fn pull_request_target(
        &self,
        folder: &str,
        branch: &str,
        done: impl FnOnce(ForkTarget) + 'static,
    ) {
        if !is_valid_branch_name(branch) {
            self.later(move || done(ForkTarget::default()));
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let branch = branch.to_string();
        self.remotes(&folder.clone(), move |list| {
            if !list.ok || list.remotes.len() < 2 {
                done(ForkTarget::default());
                return;
            }
            // The remote the branch is pushed to, by git's rules (branch.<name>.pushRemote,
            // remote.pushDefault, branch.<name>.remote); "" none set: origin.
            let a = vec![
                "for-each-ref".to_string(),
                "--format=%(push:remotename)".to_string(),
                format!("refs/heads/{branch}"),
            ];
            client.git(&folder, &a, &ro(), move |p| {
                let remote = if p.ok() {
                    brulion_qt::from_utf8(&p.out).trim().to_string()
                } else {
                    String::new()
                };
                done(fork_target(&list.remotes, &remote, &branch));
            });
        });
    }

    /// `gh pr view [<head>] [--repo <repo>] --json number,url,state,isDraft,title,baseRefName`:
    /// the branch's pull request (`head` "" the current branch's; "owner:branch" from a fork).
    pub fn pull_request_for(
        &self,
        folder: &str,
        head: &str,
        repo: &str,
        done: impl FnOnce(PullRequestStatus) + 'static,
    ) {
        if self.gh_program().is_empty() {
            self.later(move || {
                done(PullRequestStatus {
                    error: tr!("GitMessages", "The GitHub CLI (gh) is not installed"),
                    ..PullRequestStatus::default()
                })
            });
            return;
        }
        let mut a = args(["pr", "view"]);
        if !head.is_empty() {
            if head.starts_with('-') {
                self.later(move || done(PullRequestStatus::default()));
                return;
            }
            a.push(head.to_string());
        }
        if !repo.is_empty() {
            a.push("--repo".to_string());
            a.push(repo.to_string());
        }
        a.push("--json".to_string());
        a.push("number,url,state,isDraft,title,baseRefName".to_string());
        self.gh(folder, &a, &GitOptions::default(), move |r| {
            let mut s = PullRequestStatus::default();
            if r.ok() {
                s.pr = parse_pull_request_view(&r.out);
                s.ok = true;
                s.found = s.pr.is_valid();
                done(s);
                return;
            }
            // No pull request for the branch: an answer, not a failure.
            if r.failure.is_empty()
                && brulion_qt::contains_ignoring_case(&r.err, "no pull requests found")
            {
                s.ok = true;
                done(s);
                return;
            }
            s.error = gh_message(&r);
            done(s);
        });
    }

    /// `git init` in `folder` (it must exist).
    pub fn init_repository(&self, folder: &str, done: impl FnOnce(Outcome) + 'static) {
        if folder.is_empty() || stat_of(&self.inner.fs, folder) != FileStat::Folder {
            self.later(move || done(failed(tr!("GitMessages", "The folder does not exist"))));
            return;
        }
        self.git(folder, &args(["init"]), &GitOptions::default(), move |r| {
            done(Outcome {
                ok: r.ok(),
                message: if r.ok() {
                    tr!("GitMessages", "Made a git repository")
                } else {
                    r.message()
                },
                ..Outcome::default()
            });
        });
    }

    /// `gh repo create <name> --private|--public --source <folder> --remote origin --push`: a
    /// GitHub repository for a folder without a remote, pushed (`Outcome::url` its address).
    pub fn publish(
        &self,
        folder: &str,
        name: &str,
        is_public: bool,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        if !is_valid_repository_name(name) {
            let name = name.to_string();
            self.later(move || {
                done(failed(tr!(
                    "GitMessages",
                    "“%1” cannot be a repository's name",
                    name
                )))
            });
            return;
        }
        if self.gh_program().is_empty() {
            self.later(move || {
                done(failed(tr!(
                    "GitMessages",
                    "The GitHub CLI (gh) is not installed: install it to publish repositories"
                )))
            });
            return;
        }
        let a = vec![
            "repo".to_string(),
            "create".to_string(),
            name.to_string(),
            if is_public { "--public" } else { "--private" }.to_string(),
            "--source".to_string(),
            folder.to_string(),
            "--remote".to_string(),
            "origin".to_string(),
            "--push".to_string(),
        ];
        self.gh(folder, &a, &GitOptions::default(), move |r| {
            let mut o = Outcome {
                ok: r.ok(),
                ..Outcome::default()
            };
            if r.ok() {
                o.message = tr!("GitMessages", "Published the repository on GitHub");
                // gh prints the new repository's address ("https://github.com/owner/name").
                let all = format!("{}\n{}", brulion_qt::from_utf8(&r.out), r.err);
                for line in all.split('\n') {
                    if let Some(at) = line.find("https://")
                        && o.url.is_empty()
                    {
                        o.url = line[at..]
                            .split(' ')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                    }
                }
            } else {
                o.message = gh_message(&r);
            }
            done(o);
        });
    }
}
