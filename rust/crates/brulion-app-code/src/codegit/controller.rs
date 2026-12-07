//! The changes panel's asynchronous controller (`src/app/gitpanel/codegit.{h,cpp}`,
//! docs/CODE-GIT.md "The panel") over [`GitClient`].
//!
//! No Qt, no `QFileSystemWatcher`, no `QTimer` (docs/RUST.md R7): everything the C++ emitted as a
//! signal — and every watcher / timer change the host must apply — comes out as [`CodeGitEvent`]s
//! drained with [`CodeGit::take_events`], and the host drives disk changes and timer firings back
//! in through [`CodeGit::changed_on_disk`], [`CodeGit::fire_debounce`], [`CodeGit::fire_poll`],
//! [`CodeGit::fire_fetch_timer`] and [`CodeGit::fire_pr_wait_timeout`].

use brulion_codeai::{
    BranchRange, MAX_PATCH, MAX_TEMPLATE, PullRequestText, commit_message, pull_request,
    read_pull_request,
};
use brulion_codefiles::FileStat;
use brulion_gitcli::{Change as GitChange, is_safe_revision, subject_of};
use brulion_tr::tr;
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use crate::codegit::{
    BranchRow, PanelState, PullRequestState, branch_row, change_rows, row_of, when_text,
};
use crate::diffrows::{Change as ChangeRow, DiffRow, LineRanges, selected_ranges};
use crate::gitcheckpoints::ChangesReport;
use crate::gitclient::{GitClient, Outcome, PullRequest, RepoInfo, StatusReport, in_tree, ro};
use crate::gitfiles::{CommitRequest, FileTextsRequest, HunkAction, RangeHunkRequest, Resolution};
use crate::host::CodeFs;
use crate::runtime::{GitOptions, RunResult, Runner};

/// Debounce window (ms) after disk changes before refreshing.
pub const DEBOUNCE_MS: u64 = 300;
/// Maximum UTF-16 length of a patch sent to the AI (`codeai::MAX_PATCH`).
pub const MAX_PATCH_CHARS: usize = 60_000;
/// How long (ms) a commit waits for the AI to write its pull request before opening without it.
pub const MAX_PULL_REQUEST_WAIT_MS: u64 = 3 * 60 * 1000;

const _: () = assert!(MAX_PATCH_CHARS == MAX_PATCH);

/// One row of `worktreeList`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeRow {
    pub path: String,
    pub branch: String,
    pub head: String,
    pub bare: bool,
    pub detached: bool,
    pub locked: bool,
    pub prunable: bool,
    pub current: bool,
}

/// One row of `commitList`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitRow {
    pub oid: String,
    pub short_oid: String,
    pub subject: String,
    pub author: String,
    pub time: i64,
    pub when: String,
    pub parent_oid: String,
}

/// One row of `stashList`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StashRow {
    pub index: u32,
    pub oid: String,
    pub message: String,
    pub branch: String,
    pub time: i64,
    pub when: String,
}

/// A `{system, prompt}` question for the AI ([`CodeGit::commit_question`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiQuestion {
    pub system: String,
    pub prompt: String,
}

/// Arguments for [`CodeGit::commit`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeGitCommit {
    pub message: String,
    pub push: bool,
    pub create_pr: bool,
    pub pr_title: String,
    pub pr_body: String,
    pub draft: bool,
}

/// Arguments for [`CodeGit::commit_files`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeGitCommitFiles {
    pub message: String,
    pub paths: Vec<String>,
    pub new_branch: String,
    pub push: bool,
    pub create_pr: bool,
    pub pr_title: String,
    pub pr_body: String,
    pub draft: bool,
    pub pr_base: String,
}

/// Signals and host watcher / timer requests emitted by [`CodeGit`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodeGitEvent {
    FolderChanged,
    TurnCheckpointChanged,
    PollIntervalChanged,
    FetchIntervalChanged,
    WritesPullRequestsChanged,
    ConversationChanged,
    /// A commit's pull request waits for the AI's text (`writes_pull_requests`): ask it, then call
    /// [`CodeGit::pull_request_written`].
    PullRequestToWrite {
        system: String,
        prompt: String,
    },
    StateChanged,
    TurnChangesChanged,
    BranchListChanged,
    WorktreeListChanged,
    BusyChanged,
    RefreshingChanged,
    LastErrorChanged,
    RevisionChanged,
    ToolsChanged,
    PullRequestChanged,
    CompareChanged,
    CommitListChanged,
    StashListChanged,

    /// [`CodeGit::request_diff`] / [`CodeGit::request_diff_between`] answer.
    DiffReady {
        path: String,
        old_text: String,
        new_text: String,
        binary: bool,
        too_large: bool,
    },
    DiffFailed {
        path: String,
        message: String,
    },
    PatchReady {
        text: String,
    },
    PullRequestQuestionReady {
        system: String,
        prompt: String,
        error: String,
    },
    ActionFinished {
        action: String,
        ok: bool,
        message: String,
        url: String,
    },
    CheckpointMade {
        id: String,
        ok: bool,
        message: String,
    },
    ChangesSinceReady {
        checkpoint: String,
        rows: Vec<ChangeRow>,
    },
    BranchesReady {
        rows: Vec<BranchRow>,
    },
    WorktreesReady {
        rows: Vec<WorktreeRow>,
    },

    /// Host watcher update: the exact set of files and folders to watch (empty = unwatch all).
    Watch(Vec<String>),
    /// Start a single-shot debounce timer for `ms` ms, then call [`CodeGit::fire_debounce`].
    StartDebounceTimer(u64),
    /// Start (`> 0`) or stop (`0`) the periodic poll timer (`CodeGit::fire_poll`).
    SetPollTimer(u64),
    /// Start (`> 0`) or stop (`0`) the periodic quiet-fetch timer (`CodeGit::fire_fetch_timer`).
    SetFetchTimer(u64),
    /// Start a single-shot timer for the AI pull request text (`CodeGit::fire_pr_wait_timeout`).
    StartPrWaitTimer(u64),
    /// Stop any running AI pull request wait timer.
    StopPrWaitTimer,
}

struct Task {
    action: String,
    run: Box<dyn FnOnce()>,
    /// A checkpoint task's id (`CheckpointMade` emitted when dropped on folder change).
    checkpoint_id: String,
}

struct WaitingPullRequest {
    root: String,
    pr: PullRequest,
}

struct AfterCommit {
    push: bool,
    create_pr: bool,
    message: String,
    pr_title: String,
    pr_body: String,
    draft: bool,
    pr_base: String,
}

struct Inner {
    client: GitClient,
    date_formatter: Rc<dyn Fn(i64) -> String>,
    events: Vec<CodeGitEvent>,
    watched: Vec<String>,
    debounce_active: bool,

    folder: String,
    turn_checkpoint: String,
    poll_interval: u64,
    fetch_interval: u64,
    fetching: bool,
    last_fetch_error: String,
    writes_pull_requests: bool,
    conversation: String,
    pr_question_error: String,
    pr_to_write: Option<WaitingPullRequest>,

    generation: u64,
    info: RepoInfo,
    info_folder: String,

    loaded: bool,
    branch: String,
    upstream: String,
    ahead: u32,
    behind: u32,
    detached: bool,
    has_commits: bool,
    head_oid: String,
    changes: Vec<ChangeRow>,
    change_count: usize,
    turn_changes: Vec<ChangeRow>,
    turn_loaded: bool,
    turn_error: String,
    branch_list: Vec<BranchRow>,
    worktree_list: Vec<WorktreeRow>,
    change_paths: Vec<String>,
    staged_paths: Vec<String>,
    conflict_paths: Vec<String>,
    operation: String,
    default_branch: String,
    default_branch_ref: String,
    remote_names: Vec<String>,
    facts_branch: String,
    facts_known: bool,
    pr_branch: String,
    pull_request: PullRequestState,
    pr_serial: u64,

    compare_on: bool,
    compare_base: String,
    compare_target: String,
    compare_merge_base: bool,
    comparison_base: String,
    compare_changes: Vec<ChangeRow>,
    compare_loaded: bool,
    compare_error: String,
    compare_serial: u64,

    commit_list: Vec<CommitRow>,
    stash_list: Vec<StashRow>,

    queue: VecDeque<Task>,
    task_running: bool,
    current_action: String,
    refresh_running: bool,
    refresh_again: bool,
    refresh_error: String,
    action_error: String,
    revision: u64,
}

/// Default UTC `YYYY-MM-DD` formatter for timestamps older than 30 days.
fn iso_date(secs: i64) -> String {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn path_exists(fs: &Arc<dyn CodeFs>, path: &str) -> bool {
    !path.is_empty() && (fs.is_symlink(path) || fs.stat(path) != FileStat::Missing)
}

fn question_of(request: brulion_ai::Request) -> AiQuestion {
    AiQuestion {
        system: request.system,
        prompt: request
            .messages
            .into_iter()
            .next()
            .map_or_else(String::new, |m| m.content),
    }
}

fn read_options() -> GitOptions {
    GitOptions {
        read_only: true,
        max_output: 4 * MAX_PATCH_CHARS,
        ..GitOptions::default()
    }
}

fn output_of(r: &RunResult) -> String {
    if r.ok() || r.output_cut {
        brulion_qt::from_utf8(&r.out)
    } else {
        String::new()
    }
}

/// The refs a pull request's base `named` may be, in the order tried: a base the user `chosen` as
/// the default branch's remote has it first (what the pull request goes into), then as named.
fn base_candidates(named: &str, chosen: bool, default_ref: &str) -> Vec<String> {
    let remote = default_ref.split('/').find(|s| !s.is_empty()).unwrap_or("");
    let mut out = Vec::new();
    if chosen
        && default_ref.contains('/')
        && !remote.is_empty()
        && !named.starts_with(&format!("{remote}/"))
    {
        out.push(format!("{remote}/{named}"));
    }
    out.push(named.to_string());
    out
}

/// Reads the repository's pull request template through [`CodeFs`], matching
/// `brulion_codeai::pull_request_template_in`.
fn pull_request_template_in_fs(fs: &Arc<dyn CodeFs>, root: &str) -> String {
    if root.is_empty() {
        return String::new();
    }
    for folder in [".github/", "", "docs/"] {
        for name in ["pull_request_template.md", "PULL_REQUEST_TEMPLATE.md"] {
            let full = in_tree(root, &format!("{folder}{name}"));
            if !matches!(fs.stat(&full), FileStat::File { .. }) {
                continue;
            }
            if let Some(bytes) = fs.read_start(&full, MAX_TEMPLATE as i64 * 4) {
                return brulion_qt::left(&brulion_qt::from_utf8(&bytes), MAX_TEMPLATE + 1)
                    .to_string();
            }
        }
    }
    String::new()
}

struct SeqRun {
    client: GitClient,
    root: String,
    commands: VecDeque<Vec<String>>,
    options: GitOptions,
    wanted: Rc<dyn Fn() -> bool>,
    results: Vec<RunResult>,
    done: Box<dyn FnOnce(Vec<RunResult>)>,
}

fn run_each(mut run: SeqRun) {
    if !(run.wanted)() {
        return;
    }
    let Some(args) = run.commands.pop_front() else {
        (run.done)(run.results);
        return;
    };
    let client = run.client.clone();
    let root = run.root.clone();
    let options = run.options.clone();
    client.git(&root, &args, &options, move |r| {
        run.results.push(r);
        run_each(run);
    });
}

impl Inner {
    fn new(client: GitClient) -> Self {
        Self {
            client,
            date_formatter: Rc::new(iso_date),
            events: Vec::new(),
            watched: Vec::new(),
            debounce_active: false,

            folder: String::new(),
            turn_checkpoint: String::new(),
            poll_interval: 0,
            fetch_interval: 0,
            fetching: false,
            last_fetch_error: String::new(),
            writes_pull_requests: false,
            conversation: String::new(),
            pr_question_error: String::new(),
            pr_to_write: None,

            generation: 0,
            info: RepoInfo::default(),
            info_folder: String::new(),

            loaded: false,
            branch: String::new(),
            upstream: String::new(),
            ahead: 0,
            behind: 0,
            detached: false,
            has_commits: false,
            head_oid: String::new(),
            changes: Vec::new(),
            change_count: 0,
            turn_changes: Vec::new(),
            turn_loaded: false,
            turn_error: String::new(),
            branch_list: Vec::new(),
            worktree_list: Vec::new(),
            change_paths: Vec::new(),
            staged_paths: Vec::new(),
            conflict_paths: Vec::new(),
            operation: String::new(),
            default_branch: String::new(),
            default_branch_ref: String::new(),
            remote_names: Vec::new(),
            facts_branch: String::new(),
            facts_known: false,
            pr_branch: String::new(),
            pull_request: PullRequestState::default(),
            pr_serial: 0,

            compare_on: false,
            compare_base: String::new(),
            compare_target: String::new(),
            compare_merge_base: false,
            comparison_base: String::new(),
            compare_changes: Vec::new(),
            compare_loaded: false,
            compare_error: String::new(),
            compare_serial: 0,

            commit_list: Vec::new(),
            stash_list: Vec::new(),

            queue: VecDeque::new(),
            task_running: false,
            current_action: String::new(),
            refresh_running: false,
            refresh_again: false,
            refresh_error: String::new(),
            action_error: String::new(),
            revision: 0,
        }
    }

    fn emit(&mut self, event: CodeGitEvent) {
        self.events.push(event);
    }

    fn bump(&mut self) {
        self.revision += 1;
        self.emit(CodeGitEvent::RevisionChanged);
    }

    fn busy(&self) -> bool {
        self.task_running || !self.queue.is_empty()
    }

    fn last_error(&self) -> &str {
        if self.action_error.is_empty() {
            &self.refresh_error
        } else {
            &self.action_error
        }
    }

    fn set_refresh_error(&mut self, error: String) {
        if error == self.refresh_error {
            return;
        }
        let before = self.last_error().to_string();
        self.refresh_error = error;
        if self.last_error() != before {
            self.emit(CodeGitEvent::LastErrorChanged);
        }
    }

    fn set_action_error(&mut self, error: String) {
        if error == self.action_error {
            return;
        }
        let before = self.last_error().to_string();
        self.action_error = error;
        if self.last_error() != before {
            self.emit(CodeGitEvent::LastErrorChanged);
        }
    }

    fn set_not_repo(&mut self, error: String, was_repo: bool) {
        let changed = !self.loaded
            || was_repo
            || self.info.is_repo
            || !self.changes.is_empty()
            || !self.branch.is_empty();
        self.info.is_repo = false;
        self.loaded = true;
        self.branch.clear();
        self.upstream.clear();
        self.ahead = 0;
        self.behind = 0;
        self.detached = false;
        self.has_commits = false;
        self.head_oid.clear();
        self.changes.clear();
        self.change_count = 0;
        self.change_paths.clear();
        self.staged_paths.clear();
        self.conflict_paths.clear();
        self.operation.clear();
        self.facts_known = false;
        self.set_refresh_error(error);
        if changed {
            self.emit(CodeGitEvent::StateChanged);
            self.bump();
        }
    }

    fn update_watches(&mut self) {
        let fs = self.client.fs();
        let mut wanted = Vec::new();
        let mut want = |path: String| {
            if !path.is_empty() && path_exists(fs, &path) && !wanted.contains(&path) {
                wanted.push(path);
            }
        };
        if self.info.is_repo {
            // HEAD and the index are replaced (renamed over) by git: the folder that holds them
            // sees that too, and the files are watched again after each refresh.
            want(self.info.git_dir.clone());
            want(format!("{}/HEAD", self.info.git_dir));
            want(format!("{}/index", self.info.git_dir));
            want(self.info.top_level.clone());
        } else if !self.folder.is_empty() {
            want(self.folder.clone());
        }
        if wanted != self.watched {
            self.watched = wanted.clone();
            self.emit(CodeGitEvent::Watch(wanted));
        }
    }

    fn apply_turn(&mut self, checkpoint: &str, report: &ChangesReport) -> Vec<ChangeRow> {
        let rows = if report.ok {
            change_rows(&report.changes)
        } else {
            Vec::new()
        };
        if checkpoint != self.turn_checkpoint {
            return rows;
        }
        let error = if report.ok {
            String::new()
        } else {
            report.error.clone()
        };
        if self.turn_loaded && rows == self.turn_changes && error == self.turn_error {
            return rows;
        }
        self.turn_changes = rows.clone();
        self.turn_error = error;
        self.turn_loaded = true;
        self.emit(CodeGitEvent::TurnChangesChanged);
        self.bump();
        rows
    }

    fn panel_state(&self) -> PanelState {
        let folder_is_dir =
            !self.folder.is_empty() && self.client.fs().stat(&self.folder) == FileStat::Folder;
        PanelState {
            loaded: self.loaded,
            has_folder: !self.folder.is_empty(),
            folder_is_dir,
            is_repo: self.info.is_repo,
            git_available: !self.client.git_program().is_empty(),
            gh_available: !self.client.gh_program().is_empty(),
            busy: self.busy(),
            operation: self.operation.clone(),
            change_count: self.change_count,
            change_paths: self.change_paths.clone(),
            staged_paths: self.staged_paths.clone(),
            has_commits: self.has_commits,
            detached: self.detached,
            has_remote: !self.remote_names.is_empty(),
            upstream: self.upstream.clone(),
            ahead: self.ahead,
            behind: self.behind,
            branch: self.branch.clone(),
            default_branch: self.default_branch.clone(),
            pull_request: self.pull_request.clone(),
        }
    }

    fn when(&self, time: i64) -> String {
        let now = self.client.runner().clock().now_utc_ms() / 1000;
        let fmt = Rc::clone(&self.date_formatter);
        when_text(now, time, &*fmt)
    }
}

/// One folder's git controller for the "Code" mode's changes panel (`src/app/gitpanel/codegit.h`).
pub struct CodeGit {
    inner: Rc<RefCell<Inner>>,
}

impl fmt::Debug for CodeGit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let inner = self.inner.borrow();
        f.debug_struct("CodeGit")
            .field("folder", &inner.folder)
            .field("is_repo", &inner.info.is_repo)
            .field("branch", &inner.branch)
            .field("busy", &inner.busy())
            .field("refreshing", &inner.refresh_running)
            .field("revision", &inner.revision)
            .finish()
    }
}

impl CodeGit {
    pub fn new(runner: Rc<Runner>, fs: Arc<dyn CodeFs>, git: &str, gh: &str) -> Self {
        Self::with_client(GitClient::new(runner, fs, git, gh))
    }

    pub fn with_client(client: GitClient) -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner::new(client))),
        }
    }

    /// Underlying [`GitClient`] handle (programs, time limits, direct commands in tests).
    pub fn client(&self) -> GitClient {
        self.inner.borrow().client.clone()
    }

    /// Drains all events emitted since the previous call, in order.
    pub fn take_events(&self) -> Vec<CodeGitEvent> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }

    /// Overrides the short-date formatter used by [`Self::commits`] and [`Self::stashes`] for
    /// timestamps older than thirty days.
    pub fn set_date_formatter(&self, formatter: impl Fn(i64) -> String + 'static) {
        self.inner.borrow_mut().date_formatter = Rc::new(formatter);
    }

    /// Paths currently requested for host watching.
    pub fn watched_paths(&self) -> Vec<String> {
        self.inner.borrow().watched.clone()
    }

    // ---- Host watcher & timer inputs -------------------------------------------------------------

    /// Host callback when any watched file or directory changes on disk.
    pub fn changed_on_disk(&self) {
        let mut inner = self.inner.borrow_mut();
        if !inner.debounce_active {
            inner.debounce_active = true;
            inner.emit(CodeGitEvent::StartDebounceTimer(DEBOUNCE_MS));
        }
    }

    /// Host callback when the debounce timer requested by [`CodeGitEvent::StartDebounceTimer`]
    /// fires.
    pub fn fire_debounce(&self) {
        self.inner.borrow_mut().debounce_active = false;
        refresh_rc(&self.inner);
    }

    /// Host callback when the poll timer requested by [`CodeGitEvent::SetPollTimer`] ticks.
    pub fn fire_poll(&self) {
        if !self.inner.borrow().refresh_running {
            refresh_rc(&self.inner);
        }
    }

    /// Host callback when the quiet-fetch timer requested by [`CodeGitEvent::SetFetchTimer`]
    /// ticks.
    pub fn fire_fetch_timer(&self) {
        self.fetch_quietly();
    }

    /// Host callback when [`CodeGitEvent::StartPrWaitTimer`] expires without an AI answer.
    pub fn fire_pr_wait_timeout(&self) {
        open_written_pull_request(&self.inner, String::new(), String::new());
    }

    // ---- Properties (getters) --------------------------------------------------------------------

    pub fn folder(&self) -> String {
        self.inner.borrow().folder.clone()
    }

    pub fn turn_checkpoint(&self) -> String {
        self.inner.borrow().turn_checkpoint.clone()
    }

    pub fn poll_interval(&self) -> u64 {
        self.inner.borrow().poll_interval
    }

    pub fn fetch_interval(&self) -> u64 {
        self.inner.borrow().fetch_interval
    }

    pub fn last_fetch_error(&self) -> String {
        self.inner.borrow().last_fetch_error.clone()
    }

    pub fn writes_pull_requests(&self) -> bool {
        self.inner.borrow().writes_pull_requests
    }

    pub fn conversation(&self) -> String {
        self.inner.borrow().conversation.clone()
    }

    pub fn loaded(&self) -> bool {
        self.inner.borrow().loaded
    }

    pub fn is_repo(&self) -> bool {
        self.inner.borrow().info.is_repo
    }

    pub fn top_level(&self) -> String {
        self.inner.borrow().info.top_level.clone()
    }

    pub fn branch(&self) -> String {
        self.inner.borrow().branch.clone()
    }

    pub fn upstream(&self) -> String {
        self.inner.borrow().upstream.clone()
    }

    pub fn ahead(&self) -> u32 {
        self.inner.borrow().ahead
    }

    pub fn behind(&self) -> u32 {
        self.inner.borrow().behind
    }

    pub fn detached(&self) -> bool {
        self.inner.borrow().detached
    }

    pub fn has_commits(&self) -> bool {
        self.inner.borrow().has_commits
    }

    pub fn head_oid(&self) -> String {
        self.inner.borrow().head_oid.clone()
    }

    pub fn changes(&self) -> Vec<ChangeRow> {
        self.inner.borrow().changes.clone()
    }

    pub fn change_count(&self) -> usize {
        self.inner.borrow().change_count
    }

    pub fn turn_changes(&self) -> Vec<ChangeRow> {
        self.inner.borrow().turn_changes.clone()
    }

    pub fn turn_loaded(&self) -> bool {
        self.inner.borrow().turn_loaded
    }

    pub fn turn_error(&self) -> String {
        self.inner.borrow().turn_error.clone()
    }

    pub fn branch_list(&self) -> Vec<BranchRow> {
        self.inner.borrow().branch_list.clone()
    }

    pub fn worktree_list(&self) -> Vec<WorktreeRow> {
        self.inner.borrow().worktree_list.clone()
    }

    pub fn busy(&self) -> bool {
        self.inner.borrow().busy()
    }

    pub fn busy_action(&self) -> String {
        self.inner.borrow().current_action.clone()
    }

    pub fn refreshing(&self) -> bool {
        self.inner.borrow().refresh_running
    }

    pub fn last_error(&self) -> String {
        self.inner.borrow().last_error().to_string()
    }

    pub fn revision(&self) -> u64 {
        self.inner.borrow().revision
    }

    pub fn git_available(&self) -> bool {
        !self.inner.borrow().client.git_program().is_empty()
    }

    pub fn gh_available(&self) -> bool {
        !self.inner.borrow().client.gh_program().is_empty()
    }

    pub fn change_paths(&self) -> Vec<String> {
        self.inner.borrow().change_paths.clone()
    }

    pub fn staged_paths(&self) -> Vec<String> {
        self.inner.borrow().staged_paths.clone()
    }

    pub fn conflict_count(&self) -> usize {
        self.inner.borrow().conflict_paths.len()
    }

    pub fn conflict_paths(&self) -> Vec<String> {
        self.inner.borrow().conflict_paths.clone()
    }

    pub fn operation(&self) -> String {
        self.inner.borrow().operation.clone()
    }

    pub fn default_branch(&self) -> String {
        self.inner.borrow().default_branch.clone()
    }

    pub fn default_branch_ref(&self) -> String {
        self.inner.borrow().default_branch_ref.clone()
    }

    pub fn on_default_branch(&self) -> bool {
        let inner = self.inner.borrow();
        !inner.branch.is_empty() && inner.branch == inner.default_branch
    }

    pub fn has_remote(&self) -> bool {
        !self.inner.borrow().remote_names.is_empty()
    }

    pub fn remote_names(&self) -> Vec<String> {
        self.inner.borrow().remote_names.clone()
    }

    pub fn pull_request(&self) -> PullRequestState {
        self.inner.borrow().pull_request.clone()
    }

    pub fn panel_state(&self) -> PanelState {
        self.inner.borrow().panel_state()
    }

    pub fn primary_action(&self) -> &'static str {
        self.inner.borrow().panel_state().primary_action()
    }

    pub fn commit_mode_for(&self, paths: &[String]) -> &'static str {
        self.inner.borrow().panel_state().commit_mode_for(paths)
    }

    pub fn unavailable_reason(&self, action: &str) -> String {
        self.inner.borrow().panel_state().unavailable_reason(action)
    }

    pub fn compare_active(&self) -> bool {
        self.inner.borrow().compare_on
    }

    pub fn compare_base(&self) -> String {
        self.inner.borrow().compare_base.clone()
    }

    pub fn compare_target(&self) -> String {
        self.inner.borrow().compare_target.clone()
    }

    pub fn comparison_base(&self) -> String {
        self.inner.borrow().comparison_base.clone()
    }

    pub fn compare_changes(&self) -> Vec<ChangeRow> {
        self.inner.borrow().compare_changes.clone()
    }

    pub fn compare_loaded(&self) -> bool {
        self.inner.borrow().compare_loaded
    }

    pub fn compare_error(&self) -> String {
        self.inner.borrow().compare_error.clone()
    }

    pub fn commit_list(&self) -> Vec<CommitRow> {
        self.inner.borrow().commit_list.clone()
    }

    pub fn stash_list(&self) -> Vec<StashRow> {
        self.inner.borrow().stash_list.clone()
    }

    pub fn last_pull_request_question_error(&self) -> String {
        self.inner.borrow().pr_question_error.clone()
    }

    // ---- Inputs & configuration ------------------------------------------------------------------

    pub fn set_git_program(&self, program: &str) {
        let mut inner = self.inner.borrow_mut();
        inner.client.set_git_program(program);
        inner.emit(CodeGitEvent::ToolsChanged);
    }

    pub fn set_gh_program(&self, program: &str) {
        let mut inner = self.inner.borrow_mut();
        inner.client.set_gh_program(program);
        inner.emit(CodeGitEvent::ToolsChanged);
    }

    pub fn set_folder(&self, folder: &str) {
        let cleaned = if folder.is_empty() {
            String::new()
        } else {
            brulion_qt::clean_path(folder)
        };
        {
            let mut inner = self.inner.borrow_mut();
            if cleaned == inner.folder {
                return;
            }
            inner.folder = cleaned;
            inner.generation += 1;
            // What waits for the old folder is dropped; an action running there ends there.
            let dropped = std::mem::take(&mut inner.queue);
            inner.refresh_running = false;
            inner.refresh_again = false;
            inner.info = RepoInfo::default();
            inner.info_folder.clear();
            inner.loaded = false;
            inner.branch.clear();
            inner.upstream.clear();
            inner.ahead = 0;
            inner.behind = 0;
            inner.detached = false;
            inner.has_commits = false;
            inner.head_oid.clear();
            inner.changes.clear();
            inner.change_count = 0;
            inner.turn_changes.clear();
            inner.turn_error.clear();
            inner.turn_loaded = false;
            inner.branch_list.clear();
            inner.worktree_list.clear();
            inner.change_paths.clear();
            inner.staged_paths.clear();
            inner.conflict_paths.clear();
            inner.operation.clear();
            inner.default_branch.clear();
            inner.default_branch_ref.clear();
            inner.remote_names.clear();
            inner.facts_branch.clear();
            inner.facts_known = false;
            inner.pr_branch.clear();
            inner.pull_request = PullRequestState::default();
            inner.pr_serial += 1;
            inner.comparison_base.clear();
            inner.compare_changes.clear();
            inner.compare_loaded = false;
            inner.compare_error.clear();
            inner.compare_serial += 1;
            inner.commit_list.clear();
            inner.stash_list.clear();
            inner.refresh_error.clear();
            inner.action_error.clear();
            if !inner.watched.is_empty() {
                inner.watched.clear();
                inner.emit(CodeGitEvent::Watch(Vec::new()));
            }
            inner.emit(CodeGitEvent::FolderChanged);
            inner.emit(CodeGitEvent::StateChanged);
            inner.emit(CodeGitEvent::TurnChangesChanged);
            inner.emit(CodeGitEvent::BranchListChanged);
            inner.emit(CodeGitEvent::WorktreeListChanged);
            inner.emit(CodeGitEvent::PullRequestChanged);
            inner.emit(CodeGitEvent::CompareChanged);
            inner.emit(CodeGitEvent::CommitListChanged);
            inner.emit(CodeGitEvent::StashListChanged);
            inner.emit(CodeGitEvent::RefreshingChanged);
            inner.emit(CodeGitEvent::LastErrorChanged);
            inner.emit(CodeGitEvent::BusyChanged);
            for t in dropped {
                let why = tr!(
                    "brulion::gitpanel::CodeGit",
                    "The folder changed before it ran"
                );
                if !t.checkpoint_id.is_empty() {
                    inner.emit(CodeGitEvent::CheckpointMade {
                        id: t.checkpoint_id,
                        ok: false,
                        message: why.clone(),
                    });
                }
                inner.emit(CodeGitEvent::ActionFinished {
                    action: t.action,
                    ok: false,
                    message: why,
                    url: String::new(),
                });
            }
            inner.bump();
        }
        refresh_rc(&self.inner);
    }

    pub fn set_turn_checkpoint(&self, id: &str) {
        let should_load = {
            let mut inner = self.inner.borrow_mut();
            if id == inner.turn_checkpoint {
                return;
            }
            inner.turn_checkpoint = id.to_string();
            inner.turn_changes.clear();
            inner.turn_error.clear();
            inner.turn_loaded = false;
            inner.emit(CodeGitEvent::TurnCheckpointChanged);
            inner.emit(CodeGitEvent::TurnChangesChanged);
            inner.bump();
            !id.is_empty() && !inner.folder.is_empty()
        };
        if should_load {
            changes_since_rc(&self.inner, id.to_string());
        }
    }

    pub fn set_poll_interval(&self, ms: u64) {
        let mut inner = self.inner.borrow_mut();
        if ms == inner.poll_interval {
            return;
        }
        inner.poll_interval = ms;
        inner.emit(CodeGitEvent::SetPollTimer(ms));
        inner.emit(CodeGitEvent::PollIntervalChanged);
    }

    pub fn set_fetch_interval(&self, ms: u64) {
        let mut inner = self.inner.borrow_mut();
        if ms == inner.fetch_interval {
            return;
        }
        inner.fetch_interval = ms;
        inner.emit(CodeGitEvent::SetFetchTimer(ms));
        inner.emit(CodeGitEvent::FetchIntervalChanged);
    }

    pub fn set_writes_pull_requests(&self, on: bool) {
        let mut inner = self.inner.borrow_mut();
        if on == inner.writes_pull_requests {
            return;
        }
        inner.writes_pull_requests = on;
        inner.emit(CodeGitEvent::WritesPullRequestsChanged);
    }

    pub fn set_conversation(&self, text: &str) {
        let mut inner = self.inner.borrow_mut();
        if text == inner.conversation {
            return;
        }
        inner.conversation = text.to_string();
        inner.emit(CodeGitEvent::ConversationChanged);
    }

    /// Quiet periodic fetch: no `ActionFinished`, failure recorded in `last_fetch_error`.
    pub fn fetch_quietly(&self) {
        let (client, root, generation) = {
            let mut inner = self.inner.borrow_mut();
            if inner.fetching
                || inner.busy()
                || inner.upstream.is_empty()
                || inner.info.top_level.is_empty()
            {
                return;
            }
            inner.fetching = true;
            (
                inner.client.clone(),
                inner.info.top_level.clone(),
                inner.generation,
            )
        };
        let weak = Rc::downgrade(&self.inner);
        client.fetch(&root, move |o| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let ok = {
                let mut inner = rc.borrow_mut();
                inner.fetching = false;
                if generation != inner.generation {
                    return;
                }
                inner.last_fetch_error = if o.ok { String::new() } else { o.message };
                inner.emit(CodeGitEvent::FetchIntervalChanged);
                o.ok
            };
            if ok {
                refresh_rc(&rc);
            }
        });
    }

    // ---- Refresh & reading -----------------------------------------------------------------------

    pub fn refresh(&self) {
        refresh_rc(&self.inner);
    }

    pub fn request_diff(&self, path: &str, checkpoint: &str) {
        let generation = self.inner.borrow().generation;
        let path = path.to_string();
        let checkpoint = checkpoint.to_string();
        let weak = Rc::downgrade(&self.inner);
        with_repo(&self.inner, move |is_repo| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let (client, root, request) = {
                let mut inner = rc.borrow_mut();
                if generation != inner.generation {
                    return;
                }
                if !is_repo {
                    inner.emit(CodeGitEvent::DiffFailed {
                        path,
                        message: tr!("brulion::gitpanel::CodeGit", "Not a git repository"),
                    });
                    return;
                }
                let rows = if !checkpoint.is_empty() && checkpoint == inner.turn_checkpoint {
                    &inner.turn_changes
                } else {
                    &inner.changes
                };
                let row = row_of(rows, &path);
                let mut request = FileTextsRequest {
                    path: path.clone(),
                    ..FileTextsRequest::default()
                };
                if let Some(row) = row
                    && row.status == "renamed"
                {
                    request.old_path = row.old_path.clone();
                }
                if !checkpoint.is_empty() {
                    request.base = GitClient::checkpoint_ref(&checkpoint);
                } else if !inner.has_commits {
                    request.base.clear();
                }
                (inner.client.clone(), inner.info.top_level.clone(), request)
            };
            let weak2 = Rc::downgrade(&rc);
            client.file_texts(&root, &request, move |t| {
                let Some(rc) = weak2.upgrade() else {
                    return;
                };
                let mut inner = rc.borrow_mut();
                if generation != inner.generation {
                    return;
                }
                if !t.ok {
                    inner.emit(CodeGitEvent::DiffFailed {
                        path,
                        message: t.error,
                    });
                } else {
                    inner.emit(CodeGitEvent::DiffReady {
                        path,
                        old_text: t.old_text,
                        new_text: t.new_text,
                        binary: t.binary,
                        too_large: t.too_large,
                    });
                }
            });
        });
    }

    pub fn request_patch(&self, paths: &[String]) {
        let generation = self.inner.borrow().generation;
        let paths = paths.to_vec();
        let weak = Rc::downgrade(&self.inner);
        with_repo(&self.inner, move |is_repo| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let (client, root, has_commits, tracked, added) = {
                let mut inner = rc.borrow_mut();
                if generation != inner.generation {
                    return;
                }
                if !is_repo || paths.is_empty() {
                    inner.emit(CodeGitEvent::PatchReady {
                        text: String::new(),
                    });
                    return;
                }
                let fs = inner.client.fs();
                let root = inner.info.top_level.clone();
                let mut tracked = Vec::new();
                let mut added = String::new();
                for path in &paths {
                    let row = row_of(&inner.changes, path);
                    if row.is_none_or(|r| r.status != "untracked") {
                        tracked.push(path.clone());
                        continue;
                    }
                    let binary = row.is_some_and(|r| r.binary);
                    let head = if !binary {
                        fs.read_start(&in_tree(&root, path), 4000)
                            .map_or_else(String::new, |b| brulion_qt::from_utf8(&b))
                    } else {
                        String::new()
                    };
                    added.push_str("New file ");
                    added.push_str(path);
                    added.push_str(":\n");
                    added.push_str(&head);
                    if !head.is_empty() && !head.ends_with('\n') {
                        added.push('\n');
                    }
                }
                (
                    inner.client.clone(),
                    root,
                    inner.has_commits,
                    tracked,
                    added,
                )
            };
            if tracked.is_empty() {
                finish_patch(&rc, generation, &added, "");
                return;
            }
            let options = GitOptions {
                read_only: true,
                max_output: 4 * MAX_PATCH_CHARS,
                ..GitOptions::default()
            };
            let mut args: Vec<String> = [
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "-U2",
            ]
            .into_iter()
            .map(str::to_string)
            .collect();
            if has_commits {
                args.push("HEAD".to_string());
            }
            args.push("--".to_string());
            args.extend(tracked);
            let weak2 = Rc::downgrade(&rc);
            client.git(&root, &args, &options, move |r| {
                let Some(rc) = weak2.upgrade() else {
                    return;
                };
                // (A diff cut where it was too long still says the most of it.)
                let diff = if r.failure.is_empty() || r.output_cut {
                    brulion_qt::from_utf8(&r.out)
                } else {
                    String::new()
                };
                finish_patch(&rc, generation, &added, &diff);
            });
        });
    }

    pub fn commit_question(&self, patch: &str) -> AiQuestion {
        let branch = self.inner.borrow().branch.clone();
        question_of(commit_message(&branch, patch))
    }

    pub fn request_pull_request_question(&self, base: &str) {
        request_pull_request_question_rc(&self.inner, base.to_string());
    }

    pub fn pull_request_text(&self, answer: &str) -> PullRequestText {
        read_pull_request(answer)
    }

    pub fn pull_request_written(&self, ok: bool, answer: &str) {
        if self.inner.borrow().pr_to_write.is_none() {
            return;
        }
        let text = if ok {
            read_pull_request(answer)
        } else {
            PullRequestText::default()
        };
        open_written_pull_request(&self.inner, text.title, text.body);
    }

    pub fn branches(&self) {
        let generation = self.inner.borrow().generation;
        let weak = Rc::downgrade(&self.inner);
        with_repo(&self.inner, move |is_repo| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let (client, root) = {
                let inner = rc.borrow();
                if generation != inner.generation || !is_repo {
                    return;
                }
                (inner.client.clone(), inner.info.top_level.clone())
            };
            let weak2 = Rc::downgrade(&rc);
            client.branches(&root, move |list| {
                let Some(rc) = weak2.upgrade() else {
                    return;
                };
                let mut inner = rc.borrow_mut();
                if generation != inner.generation {
                    return;
                }
                if !list.ok {
                    inner.set_refresh_error(list.error);
                    return;
                }
                let tracked: HashSet<&str> = list
                    .branches
                    .iter()
                    .filter(|b| !b.remote && !b.upstream.is_empty())
                    .map(|b| b.upstream.as_str())
                    .collect();
                let mut current = Vec::new();
                let mut local = Vec::new();
                let mut remote = Vec::new();
                for b in &list.branches {
                    if b.current {
                        current.push(branch_row(b));
                    } else if !b.remote {
                        local.push(branch_row(b));
                    } else if !tracked.contains(b.name.as_str()) {
                        remote.push(branch_row(b));
                    }
                }
                current.extend(local);
                current.extend(remote);
                inner.branch_list = current.clone();
                inner.emit(CodeGitEvent::BranchListChanged);
                inner.bump();
                inner.emit(CodeGitEvent::BranchesReady { rows: current });
            });
        });
    }

    pub fn worktrees(&self) {
        worktrees_rc(&self.inner);
    }

    pub fn changes_since(&self, checkpoint: &str) {
        changes_since_rc(&self.inner, checkpoint.to_string());
    }

    // ---- Diff sources ----------------------------------------------------------------------------

    pub fn compare(&self, on: bool, base: &str, target: &str, merge_base: bool) {
        let should_load = {
            let mut inner = self.inner.borrow_mut();
            if on == inner.compare_on
                && base == inner.compare_base
                && target == inner.compare_target
                && merge_base == inner.compare_merge_base
            {
                return;
            }
            inner.compare_on = on;
            inner.compare_base = base.to_string();
            inner.compare_target = target.to_string();
            inner.compare_merge_base = merge_base;
            inner.comparison_base = if merge_base {
                String::new()
            } else {
                base.to_string()
            };
            inner.compare_changes.clear();
            inner.compare_loaded = false;
            inner.compare_error.clear();
            inner.compare_serial += 1;
            inner.emit(CodeGitEvent::CompareChanged);
            inner.bump();
            on && !inner.folder.is_empty()
        };
        if should_load {
            load_compare(&self.inner, None);
        }
    }

    pub fn request_diff_between(&self, path: &str, old_path: &str, base: &str, target: &str) {
        let generation = self.inner.borrow().generation;
        let path = path.to_string();
        let old_path = old_path.to_string();
        let base = base.to_string();
        let target = target.to_string();
        let weak = Rc::downgrade(&self.inner);
        with_repo(&self.inner, move |is_repo| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let (client, root) = {
                let mut inner = rc.borrow_mut();
                if generation != inner.generation {
                    return;
                }
                if !is_repo {
                    inner.emit(CodeGitEvent::DiffFailed {
                        path,
                        message: tr!("brulion::gitpanel::CodeGit", "Not a git repository"),
                    });
                    return;
                }
                (inner.client.clone(), inner.info.top_level.clone())
            };
            let request = FileTextsRequest {
                path: path.clone(),
                old_path,
                base,
                target,
            };
            let weak2 = Rc::downgrade(&rc);
            client.file_texts(&root, &request, move |t| {
                let Some(rc) = weak2.upgrade() else {
                    return;
                };
                let mut inner = rc.borrow_mut();
                if generation != inner.generation {
                    return;
                }
                if !t.ok {
                    inner.emit(CodeGitEvent::DiffFailed {
                        path,
                        message: t.error,
                    });
                } else {
                    inner.emit(CodeGitEvent::DiffReady {
                        path,
                        old_text: t.old_text,
                        new_text: t.new_text,
                        binary: t.binary,
                        too_large: t.too_large,
                    });
                }
            });
        });
    }

    pub fn commits(&self) {
        let generation = self.inner.borrow().generation;
        let weak = Rc::downgrade(&self.inner);
        with_repo(&self.inner, move |is_repo| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let (client, root) = {
                let inner = rc.borrow();
                if generation != inner.generation || !is_repo {
                    return;
                }
                (inner.client.clone(), inner.info.top_level.clone())
            };
            let weak2 = Rc::downgrade(&rc);
            client.log(&root, "", 100, move |list| {
                let Some(rc) = weak2.upgrade() else {
                    return;
                };
                let mut inner = rc.borrow_mut();
                if generation != inner.generation {
                    return;
                }
                if !list.ok {
                    inner.set_refresh_error(list.error);
                    return;
                }
                let rows: Vec<CommitRow> = list
                    .commits
                    .into_iter()
                    .map(|c| {
                        let short_oid = brulion_qt::left(&c.oid, 7).to_string();
                        let parent_oid = c.parents.into_iter().next().unwrap_or_default();
                        let when = inner.when(c.author_time);
                        CommitRow {
                            oid: c.oid,
                            short_oid,
                            subject: c.subject,
                            author: c.author_name,
                            time: c.author_time,
                            when,
                            parent_oid,
                        }
                    })
                    .collect();
                inner.commit_list = rows;
                inner.emit(CodeGitEvent::CommitListChanged);
                inner.bump();
            });
        });
    }

    // ---- Actions ---------------------------------------------------------------------------------

    pub fn commit(&self, options: CodeGitCommit) {
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "commit", move |root| {
            let (client, change_paths) = {
                let inner = rc.borrow();
                (inner.client.clone(), inner.change_paths.clone())
            };
            let request = CommitRequest {
                message: options.message.clone(),
                paths: change_paths,
                ..CommitRequest::default()
            };
            let after = AfterCommit {
                push: options.push,
                create_pr: options.create_pr,
                message: options.message,
                pr_title: options.pr_title,
                pr_body: options.pr_body,
                draft: options.draft,
                pr_base: String::new(),
            };
            let weak = Rc::downgrade(&rc);
            client.commit(&root.clone(), &request, move |committed| {
                if let Some(rc) = weak.upgrade() {
                    after_commit(&rc, root, committed, after);
                }
            });
        });
    }

    pub fn commit_files(&self, options: CodeGitCommitFiles) {
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "commit", move |root| {
            let (client, request) = {
                let inner = rc.borrow();
                let mode = inner.panel_state().commit_mode_for(&options.paths);
                if mode.is_empty() {
                    drop(inner);
                    finish_action(
                        &rc,
                        "commit",
                        false,
                        tr!("brulion::gitpanel::CodeGit", "Choose the files to commit"),
                        String::new(),
                    );
                    return;
                }
                let mut request = CommitRequest {
                    message: options.message.clone(),
                    new_branch: options.new_branch.clone(),
                    mode: mode.to_string(),
                    ..CommitRequest::default()
                };
                if mode == "all" {
                    request.paths = inner.change_paths.clone();
                } else if mode == "staged" {
                    request.paths = inner.staged_paths.clone();
                } else {
                    let chosen: HashSet<&str> = options.paths.iter().map(String::as_str).collect();
                    for row in &inner.changes {
                        if !chosen.contains(row.path.as_str()) {
                            continue;
                        }
                        request.paths.push(row.path.clone());
                        if !row.old_path.is_empty() {
                            request.paths.push(row.old_path.clone());
                        }
                        if row.status == "untracked" {
                            request.untracked.push(row.path.clone());
                        }
                    }
                    // (Rows beyond MAX_ROWS: their paths as they are.)
                    for p in &options.paths {
                        if !request.paths.contains(p) {
                            request.paths.push(p.clone());
                        }
                    }
                }
                (inner.client.clone(), request)
            };
            let after = AfterCommit {
                push: options.push,
                create_pr: options.create_pr,
                message: options.message,
                pr_title: options.pr_title,
                pr_body: options.pr_body,
                draft: options.draft,
                pr_base: options.pr_base,
            };
            let weak = Rc::downgrade(&rc);
            client.commit(&root.clone(), &request, move |committed| {
                if let Some(rc) = weak.upgrade() {
                    after_commit(&rc, root, committed, after);
                }
            });
        });
    }

    pub fn push(&self) {
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "push", move |root| {
            let client = rc.borrow().client.clone();
            let weak = Rc::downgrade(&rc);
            client.push(&root, move |o| {
                if let Some(rc) = weak.upgrade() {
                    finish_action(&rc, "push", o.ok, o.message, String::new());
                }
            });
        });
    }

    pub fn fetch(&self) {
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "fetch", move |root| {
            let client = rc.borrow().client.clone();
            let weak = Rc::downgrade(&rc);
            client.fetch(&root, move |o| {
                if let Some(rc) = weak.upgrade() {
                    finish_action(&rc, "fetch", o.ok, o.message, String::new());
                }
            });
        });
    }

    pub fn pull(&self) {
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "pull", move |root| {
            let client = rc.borrow().client.clone();
            let weak = Rc::downgrade(&rc);
            client.pull(&root, move |o| {
                if let Some(rc) = weak.upgrade() {
                    finish_action(&rc, "pull", o.ok, o.message, String::new());
                }
            });
        });
    }

    pub fn create_branch(&self, name: &str) {
        let name = name.to_string();
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "createBranch", move |root| {
            let client = rc.borrow().client.clone();
            let weak = Rc::downgrade(&rc);
            client.create_branch(&root, &name, move |o| {
                if let Some(rc) = weak.upgrade() {
                    finish_action(&rc, "createBranch", o.ok, o.message, String::new());
                }
            });
        });
    }

    pub fn checkout(&self, name: &str) {
        let name = name.to_string();
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "checkout", move |root| {
            let client = rc.borrow().client.clone();
            let weak = Rc::downgrade(&rc);
            client.checkout(&root, &name, move |o| {
                if let Some(rc) = weak.upgrade() {
                    finish_action(&rc, "checkout", o.ok, o.message, String::new());
                }
            });
        });
    }

    pub fn create_pull_request(&self, title: &str, body: &str, draft: bool) {
        self.create_pull_request_to(title, body, draft, "");
    }

    pub fn create_pull_request_to(&self, title: &str, body: &str, draft: bool, base: &str) {
        let pr = PullRequest {
            title: title.to_string(),
            body: body.to_string(),
            draft,
            base: base.to_string(),
            ..PullRequest::default()
        };
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "pullRequest", move |root| {
            let (client, skip_push) = {
                let inner = rc.borrow();
                let skip =
                    pr.title.trim().is_empty() || (!inner.upstream.is_empty() && inner.ahead == 0);
                (inner.client.clone(), skip)
            };
            if skip_push {
                open_pull_request(&rc, "pullRequest", root, pr, String::new());
                return;
            }
            // gh needs the branch on the remote: pushed first.
            let weak = Rc::downgrade(&rc);
            client.push(&root.clone(), move |pushed| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                if !pushed.ok {
                    finish_action(
                        &rc,
                        "pullRequest",
                        false,
                        tr!(
                            "brulion::gitpanel::CodeGit",
                            "The push before the pull request failed: %1",
                            pushed.message
                        ),
                        String::new(),
                    );
                    return;
                }
                open_pull_request(&rc, "pullRequest", root, pr, String::new());
            });
        });
    }

    pub fn refresh_pull_request(&self) {
        refresh_pull_request_rc(&self.inner);
    }

    pub fn checkpoint(&self) -> String {
        let id = GitClient::new_checkpoint_id();
        let id_for_task = id.clone();
        let rc = Rc::clone(&self.inner);
        enqueue(
            &self.inner,
            "checkpoint",
            Box::new(move || {
                let generation = rc.borrow().generation;
                let weak = Rc::downgrade(&rc);
                with_repo(&rc, move |is_repo| {
                    let Some(rc) = weak.upgrade() else {
                        return;
                    };
                    let (client, root) = {
                        let inner = rc.borrow();
                        if generation != inner.generation {
                            drop(inner);
                            finish_checkpoint(
                                &rc,
                                id_for_task,
                                false,
                                tr!(
                                    "brulion::gitpanel::CodeGit",
                                    "The folder changed before it ran"
                                ),
                            );
                            return;
                        }
                        if !is_repo {
                            drop(inner);
                            finish_checkpoint(
                                &rc,
                                id_for_task,
                                false,
                                tr!("brulion::gitpanel::CodeGit", "Not a git repository"),
                            );
                            return;
                        }
                        (inner.client.clone(), inner.info.top_level.clone())
                    };
                    let weak2 = Rc::downgrade(&rc);
                    client.checkpoint(&root, &id_for_task.clone(), move |o| {
                        if let Some(rc) = weak2.upgrade() {
                            finish_checkpoint(&rc, id_for_task, o.ok, o.message);
                        }
                    });
                });
            }),
            id.clone(),
        );
        id
    }

    pub fn restore(&self, checkpoint: &str) {
        let checkpoint = checkpoint.to_string();
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "restore", move |root| {
            let client = rc.borrow().client.clone();
            let weak = Rc::downgrade(&rc);
            client.restore(&root, &checkpoint, move |r| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let files = r.restored.len() + r.removed.len();
                let message = if !r.ok {
                    r.error
                } else if files == 0 {
                    tr!(
                        "brulion::gitpanel::CodeGit",
                        "Nothing to revert: the files are as they were"
                    )
                } else {
                    tr!("brulion::gitpanel::CodeGit", "Reverted %n file(s)")
                        .replace("%n", &files.to_string())
                };
                finish_action(&rc, "restore", r.ok, message, String::new());
            });
        });
    }

    pub fn drop_checkpoints(&self, ids: &[String]) {
        let ids = ids.to_vec();
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "dropCheckpoints", move |root| {
            let client = rc.borrow().client.clone();
            let weak = Rc::downgrade(&rc);
            client.drop_checkpoints(&root, &ids, move |o| {
                if let Some(rc) = weak.upgrade() {
                    finish_action(&rc, "dropCheckpoints", o.ok, o.message, String::new());
                }
            });
        });
    }

    pub fn add_worktree(&self, path: &str, branch: &str, base: &str) {
        let path = path.to_string();
        let branch = branch.to_string();
        let base = base.to_string();
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "addWorktree", move |root| {
            let client = rc.borrow().client.clone();
            let weak = Rc::downgrade(&rc);
            client.add_worktree(&root, &path, &branch, &base, move |o| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let url = if o.ok { o.value } else { String::new() };
                finish_action(&rc, "addWorktree", o.ok, o.message, url);
                worktrees_rc(&rc);
            });
        });
    }

    pub fn remove_worktree(&self, path: &str, force: bool) {
        let path = path.to_string();
        let rc = Rc::clone(&self.inner);
        run_action(&self.inner, "removeWorktree", move |root| {
            let client = rc.borrow().client.clone();
            let weak = Rc::downgrade(&rc);
            client.remove_worktree(&root, &path, force, move |o| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                finish_action(&rc, "removeWorktree", o.ok, o.message, String::new());
                worktrees_rc(&rc);
            });
        });
    }

    // ---- Files & hunks ---------------------------------------------------------------------------

    pub fn stage(&self, paths: &[String]) {
        let paths = paths.to_vec();
        simple_action(&self.inner, "stage", move |client, root, done| {
            client.stage(&root, &paths, done);
        });
    }

    pub fn unstage(&self, paths: &[String]) {
        let paths = paths.to_vec();
        simple_action(&self.inner, "unstage", move |client, root, done| {
            client.unstage(&root, &paths, done);
        });
    }

    pub fn discard(&self, path: &str, old_path: &str) {
        let path = path.to_string();
        let old_path = old_path.to_string();
        simple_action(&self.inner, "discard", move |client, root, done| {
            client.discard(&root, &path, &old_path, done);
        });
    }

    pub fn resolve(&self, path: &str, how: &str) {
        let path = path.to_string();
        let r = match how {
            "ours" => Resolution::Ours,
            "theirs" => Resolution::Theirs,
            _ => Resolution::Resolved,
        };
        simple_action(&self.inner, "resolve", move |client, root, done| {
            client.resolve(&root, &path, r, done);
        });
    }

    pub fn stage_hunk(&self, path: &str, first: i32, last: i32) {
        let path = path.to_string();
        simple_action(&self.inner, "stageHunk", move |client, root, done| {
            client.apply_hunk(&root, &path, HunkAction::Stage, first, last, done);
        });
    }

    pub fn unstage_hunk(&self, path: &str, first: i32, last: i32) {
        let path = path.to_string();
        simple_action(&self.inner, "unstageHunk", move |client, root, done| {
            client.apply_hunk(&root, &path, HunkAction::Unstage, first, last, done);
        });
    }

    pub fn discard_hunk(&self, path: &str, first: i32, last: i32) {
        let path = path.to_string();
        simple_action(&self.inner, "discardHunk", move |client, root, done| {
            client.apply_hunk(&root, &path, HunkAction::Discard, first, last, done);
        });
    }

    pub fn revert_hunk(&self, path: &str, base: &str, target: &str, first: i32, last: i32) {
        let request = RangeHunkRequest {
            path: path.to_string(),
            base: base.to_string(),
            target: target.to_string(),
            first,
            last,
        };
        simple_action(&self.inner, "revertHunk", move |client, root, done| {
            client.revert_hunk(&root, &request, done);
        });
    }

    pub fn stage_hunk_of(&self, path: &str, base: &str, target: &str, first: i32, last: i32) {
        let request = RangeHunkRequest {
            path: path.to_string(),
            base: base.to_string(),
            target: target.to_string(),
            first,
            last,
        };
        simple_action(&self.inner, "stageHunk", move |client, root, done| {
            client.stage_hunk_of(&root, &request, done);
        });
    }

    pub fn stage_lines(&self, path: &str, rows: &[DiffRow], from: i32, to: i32) {
        self.apply_rows(
            "stageLines",
            HunkAction::Stage,
            path,
            selected_ranges(rows, from, to),
        );
    }

    pub fn discard_lines(&self, path: &str, rows: &[DiffRow], from: i32, to: i32) {
        self.apply_rows(
            "discardLines",
            HunkAction::Discard,
            path,
            selected_ranges(rows, from, to),
        );
    }

    fn apply_rows(&self, name: &'static str, action: HunkAction, path: &str, ranges: LineRanges) {
        let path = path.to_string();
        simple_action(&self.inner, name, move |client, root, done| {
            client.apply_lines(&root, &path, action, ranges, done);
        });
    }

    // ---- Publishing, init, turns, operations, stashes --------------------------------------------

    pub fn init_repository(&self) {
        let folder = self.inner.borrow().folder.clone();
        let rc = Rc::clone(&self.inner);
        enqueue(
            &self.inner,
            "init",
            Box::new(move || {
                let client = rc.borrow().client.clone();
                let weak = Rc::downgrade(&rc);
                client.init_repository(&folder, move |o| {
                    let Some(rc) = weak.upgrade() else {
                        return;
                    };
                    // (The folder is a repository now: found out again.)
                    rc.borrow_mut().info_folder.clear();
                    finish_action(&rc, "init", o.ok, o.message, String::new());
                });
            }),
            String::new(),
        );
    }

    pub fn publish(&self, name: &str, is_public: bool) {
        let name = name.to_string();
        let rc = Rc::clone(&self.inner);
        simple_action(&self.inner, "publish", move |client, root, done| {
            let weak = Rc::downgrade(&rc);
            client.publish(&root, &name, is_public, move |o| {
                done(o);
                if let Some(rc) = weak.upgrade() {
                    load_repo_facts(&rc);
                }
            });
        });
    }

    pub fn revert_between(&self, base: &str, target: &str) {
        let base = base.to_string();
        let target = target.to_string();
        simple_action(&self.inner, "revertTurn", move |client, root, done| {
            client.revert_between(&root, &base, &target, done);
        });
    }

    pub fn abort_operation(&self) {
        let op = GitClient::operation_from_name(&self.inner.borrow().operation);
        simple_action(&self.inner, "abort", move |client, root, done| {
            client.abort_operation(&root, op, done);
        });
    }

    pub fn continue_operation(&self) {
        let op = GitClient::operation_from_name(&self.inner.borrow().operation);
        simple_action(&self.inner, "continue", move |client, root, done| {
            client.continue_operation(&root, op, done);
        });
    }

    pub fn skip_operation(&self) {
        let op = GitClient::operation_from_name(&self.inner.borrow().operation);
        simple_action(&self.inner, "skip", move |client, root, done| {
            client.skip_operation(&root, op, done);
        });
    }

    pub fn stashes(&self) {
        stashes_rc(&self.inner);
    }

    pub fn stash_push(&self, message: &str) {
        let message = message.to_string();
        let rc = Rc::clone(&self.inner);
        simple_action(&self.inner, "stash", move |client, root, done| {
            let weak = Rc::downgrade(&rc);
            client.stash_push(&root, &message, move |o| {
                done(o);
                if let Some(rc) = weak.upgrade() {
                    stashes_rc(&rc);
                }
            });
        });
    }

    pub fn stash_apply(&self, oid: &str) {
        let oid = oid.to_string();
        let rc = Rc::clone(&self.inner);
        simple_action(&self.inner, "stashApply", move |client, root, done| {
            let weak = Rc::downgrade(&rc);
            client.stash_apply(&root, &oid, false, move |o| {
                done(o);
                if let Some(rc) = weak.upgrade() {
                    stashes_rc(&rc);
                }
            });
        });
    }

    pub fn stash_pop(&self, oid: &str) {
        let oid = oid.to_string();
        let rc = Rc::clone(&self.inner);
        simple_action(&self.inner, "stashPop", move |client, root, done| {
            let weak = Rc::downgrade(&rc);
            client.stash_apply(&root, &oid, true, move |o| {
                done(o);
                if let Some(rc) = weak.upgrade() {
                    stashes_rc(&rc);
                }
            });
        });
    }

    pub fn stash_drop(&self, oid: &str) {
        let oid = oid.to_string();
        let rc = Rc::clone(&self.inner);
        simple_action(&self.inner, "stashDrop", move |client, root, done| {
            let weak = Rc::downgrade(&rc);
            client.stash_drop(&root, &oid, move |o| {
                done(o);
                if let Some(rc) = weak.upgrade() {
                    stashes_rc(&rc);
                }
            });
        });
    }
}

// ---- Internal async machinery (borrows never held across calls) ---------------------------------

fn with_repo(rc: &Rc<RefCell<Inner>>, done: impl FnOnce(bool) + 'static) {
    let known = {
        let inner = rc.borrow();
        inner.info_folder == inner.folder
            && inner.info.is_repo
            && path_exists(inner.client.fs(), &inner.info.git_dir)
    };
    if known {
        done(true);
        return;
    }
    let (client, generation, folder) = {
        let inner = rc.borrow();
        (inner.client.clone(), inner.generation, inner.folder.clone())
    };
    let weak = Rc::downgrade(rc);
    client.repository(&folder.clone(), move |info| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let is_repo = {
            let mut inner = rc.borrow_mut();
            if generation != inner.generation {
                drop(inner);
                done(false);
                return;
            }
            let was = inner.info.is_repo;
            let top = inner.info.top_level.clone();
            let is_repo = info.is_repo;
            let top_level = info.top_level.clone();
            let error = info.error.clone();
            inner.info = info;
            inner.info_folder = folder;
            if !is_repo {
                inner.set_not_repo(error, was);
            } else if !was || top != top_level {
                inner.emit(CodeGitEvent::StateChanged);
                inner.bump();
            }
            inner.update_watches();
            is_repo
        };
        done(is_repo);
    });
}

fn refresh_rc(rc: &Rc<RefCell<Inner>>) {
    let generation = {
        let mut inner = rc.borrow_mut();
        if inner.folder.is_empty() {
            let changed = !inner.loaded || inner.info.is_repo;
            inner.info = RepoInfo::default();
            inner.loaded = true;
            if changed {
                inner.emit(CodeGitEvent::StateChanged);
                inner.bump();
            }
            return;
        }
        if inner.refresh_running {
            inner.refresh_again = true;
            return;
        }
        inner.refresh_running = true;
        inner.emit(CodeGitEvent::RefreshingChanged);
        inner.generation
    };
    let weak = Rc::downgrade(rc);
    with_repo(rc, move |is_repo| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let (client, root) = {
            let inner = rc.borrow();
            if generation != inner.generation {
                return;
            }
            if !is_repo {
                drop(inner);
                end_refresh(&rc);
                return;
            }
            (inner.client.clone(), inner.info.top_level.clone())
        };
        let weak2 = Rc::downgrade(&rc);
        client.status(&root, move |report| {
            let Some(rc) = weak2.upgrade() else {
                return;
            };
            {
                let mut inner = rc.borrow_mut();
                if generation != inner.generation {
                    return;
                }
                if !report.ok {
                    // Gone since (the folder deleted, the repository removed): found out again next
                    // time.
                    let fs = inner.client.fs();
                    let gone = !path_exists(fs, &inner.info.git_dir)
                        || fs.stat(&inner.info.top_level) != FileStat::Folder;
                    if gone {
                        inner.info_folder.clear();
                        inner.set_not_repo(report.error, true);
                    } else {
                        inner.set_refresh_error(report.error);
                    }
                    drop(inner);
                    end_refresh(&rc);
                    return;
                }
            }
            apply_status(&rc, &report);
            let weak3 = Rc::downgrade(&rc);
            load_compare(
                &rc,
                Some(Box::new(move || {
                    let Some(rc) = weak3.upgrade() else {
                        return;
                    };
                    let (client, root, checkpoint) = {
                        let inner = rc.borrow();
                        if generation != inner.generation {
                            return;
                        }
                        if inner.turn_checkpoint.is_empty() {
                            drop(inner);
                            end_refresh(&rc);
                            return;
                        }
                        (
                            inner.client.clone(),
                            inner.info.top_level.clone(),
                            inner.turn_checkpoint.clone(),
                        )
                    };
                    let weak4 = Rc::downgrade(&rc);
                    client.changes_since(&root, &checkpoint.clone(), move |turn| {
                        let Some(rc) = weak4.upgrade() else {
                            return;
                        };
                        {
                            let mut inner = rc.borrow_mut();
                            if generation != inner.generation {
                                return;
                            }
                            inner.apply_turn(&checkpoint, &turn);
                        }
                        end_refresh(&rc);
                    });
                })),
            );
        });
    });
}

fn end_refresh(rc: &Rc<RefCell<Inner>>) {
    let again = {
        let mut inner = rc.borrow_mut();
        inner.refresh_running = false;
        inner.emit(CodeGitEvent::RefreshingChanged);
        inner.update_watches();
        std::mem::replace(&mut inner.refresh_again, false)
    };
    if again {
        refresh_rc(rc);
    }
}

fn apply_status(rc: &Rc<RefCell<Inner>>, report: &StatusReport) {
    let (need_facts, need_pr) = {
        let mut inner = rc.borrow_mut();
        let b = &report.status.branch;
        let rows = change_rows(&report.changes);
        let changed = !inner.loaded
            || !inner.info.is_repo
            || inner.branch != b.head
            || inner.upstream != b.upstream
            || inner.ahead != b.ahead
            || inner.behind != b.behind
            || inner.detached != b.detached
            || inner.has_commits == b.initial
            || inner.head_oid != b.oid
            || inner.change_count != report.changes.len()
            || inner.changes != rows;
        inner.loaded = true;
        inner.branch = b.head.clone();
        inner.upstream = b.upstream.clone();
        inner.ahead = b.ahead;
        inner.behind = b.behind;
        inner.detached = b.detached;
        inner.has_commits = !b.initial;
        inner.head_oid = b.oid.clone();
        inner.changes = rows;
        inner.change_count = report.changes.len();
        let mut paths = Vec::with_capacity(report.changes.len());
        let mut staged = Vec::new();
        let mut conflicts = Vec::new();
        for c in &report.changes {
            paths.push(c.path.clone());
            if c.staged {
                staged.push(c.path.clone());
            }
            if c.change == GitChange::Conflicted {
                conflicts.push(c.path.clone());
            }
        }
        let operation =
            GitClient::operation_name(inner.client.operation_in(&inner.info.git_dir)).to_string();
        let more = paths != inner.change_paths
            || staged != inner.staged_paths
            || conflicts != inner.conflict_paths
            || operation != inner.operation;
        inner.change_paths = paths;
        inner.staged_paths = staged;
        inner.conflict_paths = conflicts;
        inner.operation = operation;
        inner.set_refresh_error(String::new());
        if changed || more {
            inner.emit(CodeGitEvent::StateChanged);
            inner.bump();
        }
        // The default branch and the remotes once and on a switch of branch; the pull request when
        // the branch or its upstream changes (gh goes to the network: not on every refresh).
        // (The remotes live in the repository's config, origin/HEAD in a ref: their times tell.)
        let common = if inner.info.common_dir.is_empty() {
            inner.info.git_dir.clone()
        } else {
            inner.info.common_dir.clone()
        };
        let fs = inner.client.fs();
        let stamp = |name: &str| {
            fs.modified_ms(&format!("{common}/{name}"))
                .map_or_else(String::new, |ms| ms.to_string())
        };
        let branch_key = format!("{}\n{}", inner.branch, inner.upstream);
        let facts = format!(
            "{branch_key}\n{}\n{}",
            stamp("config"),
            stamp("refs/remotes/origin/HEAD")
        );
        let need_facts = !inner.facts_known || facts != inner.facts_branch;
        if need_facts {
            inner.facts_branch = facts;
            inner.facts_known = true;
        }
        let need_pr = branch_key != inner.pr_branch;
        if need_pr {
            inner.pr_branch = branch_key;
        }
        (need_facts, need_pr)
    };
    if need_facts {
        load_repo_facts(rc);
    }
    if need_pr {
        refresh_pull_request_rc(rc);
    }
}

fn load_repo_facts(rc: &Rc<RefCell<Inner>>) {
    let (client, generation, root) = {
        let inner = rc.borrow();
        (
            inner.client.clone(),
            inner.generation,
            inner.info.top_level.clone(),
        )
    };
    let weak = Rc::downgrade(rc);
    client.default_branch(&root.clone(), move |d| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let client = {
            let inner = rc.borrow();
            if generation != inner.generation {
                return;
            }
            inner.client.clone()
        };
        let weak2 = Rc::downgrade(&rc);
        client.remotes(&root, move |list| {
            let Some(rc) = weak2.upgrade() else {
                return;
            };
            let mut inner = rc.borrow_mut();
            if generation != inner.generation {
                return;
            }
            let names: Vec<String> = list.remotes.into_iter().map(|r| r.name).collect();
            if d.name == inner.default_branch
                && d.reference == inner.default_branch_ref
                && names == inner.remote_names
            {
                return;
            }
            inner.default_branch = d.name;
            inner.default_branch_ref = d.reference;
            inner.remote_names = names;
            inner.emit(CodeGitEvent::StateChanged);
            inner.bump();
        });
    });
}

fn finish_patch(rc: &Rc<RefCell<Inner>>, generation: u64, added: &str, diff: &str) {
    let mut inner = rc.borrow_mut();
    if generation != inner.generation {
        return;
    }
    let sep = if diff.is_empty() || added.is_empty() {
        ""
    } else {
        "\n"
    };
    let mut text = format!("{diff}{sep}{added}");
    if brulion_util::strings::utf16_len(&text) > MAX_PATCH_CHARS {
        text = format!("{}\n\u{2026}", brulion_qt::left(&text, MAX_PATCH_CHARS));
    }
    inner.emit(CodeGitEvent::PatchReady { text });
}

fn still_this_folder(rc: &Rc<RefCell<Inner>>) -> Rc<dyn Fn() -> bool> {
    let weak = Rc::downgrade(rc);
    let generation = rc.borrow().generation;
    Rc::new(move || {
        weak.upgrade()
            .is_some_and(|rc| rc.borrow().generation == generation)
    })
}

fn request_pull_request_question_rc(rc: &Rc<RefCell<Inner>>, base: String) {
    let generation = rc.borrow().generation;
    let weak = Rc::downgrade(rc);
    with_repo(rc, move |is_repo| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let (named, chosen, default_ref, branch, has_commits) = {
            let inner = rc.borrow();
            if generation != inner.generation {
                return;
            }
            let chosen = base.trim().to_string();
            let named = if chosen.is_empty() {
                inner.default_branch_ref.clone()
            } else {
                chosen.clone()
            };
            (
                named,
                chosen,
                inner.default_branch_ref.clone(),
                inner.branch.clone(),
                inner.has_commits,
            )
        };
        if !is_repo || branch.is_empty() || !has_commits {
            fail_pull_request_question(
                &rc,
                tr!(
                    "brulion::gitpanel::CodeGit",
                    "A pull request's text is written for a branch with commits."
                ),
            );
        } else if named.is_empty() {
            fail_pull_request_question(
                &rc,
                tr!(
                    "brulion::gitpanel::CodeGit",
                    "There is no base branch to compare with: choose one."
                ),
            );
        } else if !is_safe_revision(&named) {
            fail_pull_request_question(
                &rc,
                tr!(
                    "brulion::gitpanel::CodeGit",
                    "“%1” cannot be the name of a branch.",
                    named
                ),
            );
        } else {
            let candidates = base_candidates(&named, !chosen.is_empty(), &default_ref);
            resolve_pull_request_base(&rc, named, candidates);
        }
    });
}

fn resolve_pull_request_base(rc: &Rc<RefCell<Inner>>, named: String, candidates: Vec<String>) {
    let (client, root) = {
        let inner = rc.borrow();
        (inner.client.clone(), inner.info.top_level.clone())
    };
    let checks: VecDeque<Vec<String>> = candidates
        .iter()
        .map(|c| {
            vec![
                "rev-parse".to_string(),
                "--verify".to_string(),
                "--quiet".to_string(),
                format!("{c}^{{commit}}"),
            ]
        })
        .collect();
    let weak = Rc::downgrade(rc);
    run_each(SeqRun {
        client,
        root,
        commands: checks,
        options: read_options(),
        wanted: still_this_folder(rc),
        results: Vec::new(),
        done: Box::new(move |found| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            if let Some(at) = found.iter().position(RunResult::ok) {
                read_pull_request_range(&rc, candidates[at].clone());
            } else {
                fail_pull_request_question(
                    &rc,
                    tr!(
                        "brulion::gitpanel::CodeGit",
                        "“%1” is no branch to compare with.",
                        named
                    ),
                );
            }
        }),
    });
}

fn read_pull_request_range(rc: &Rc<RefCell<Inner>>, ref_name: String) {
    let (client, root) = {
        let inner = rc.borrow();
        (inner.client.clone(), inner.info.top_level.clone())
    };
    let diff = ["diff", "--no-color", "--no-ext-diff", "--no-textconv"];
    let mut stat_cmd: Vec<String> = diff.iter().map(|s| (*s).to_string()).collect();
    stat_cmd.extend([
        "--stat".to_string(),
        format!("{ref_name}...HEAD"),
        "--".to_string(),
    ]);
    let mut patch_cmd: Vec<String> = diff.iter().map(|s| (*s).to_string()).collect();
    patch_cmd.extend([
        "-U2".to_string(),
        format!("{ref_name}...HEAD"),
        "--".to_string(),
    ]);
    let reads = VecDeque::from([
        vec![
            "log".to_string(),
            "--no-color".to_string(),
            "-n".to_string(),
            "200".to_string(),
            "--format=%h %s%n%w(0,4,4)%b".to_string(),
            format!("{ref_name}..HEAD"),
            "--".to_string(),
        ],
        stat_cmd,
        patch_cmd,
    ]);
    let weak = Rc::downgrade(rc);
    run_each(SeqRun {
        client,
        root,
        commands: reads,
        options: read_options(),
        wanted: still_this_folder(rc),
        results: Vec::new(),
        done: Box::new(move |r| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let commits = output_of(&r[0]).trim().to_string();
            if !r[0].ok() {
                fail_pull_request_question(&rc, r[0].message());
            } else if commits.is_empty() {
                fail_pull_request_question(
                    &rc,
                    tr!(
                        "brulion::gitpanel::CodeGit",
                        "The branch has no commits that %1 does not have.",
                        ref_name
                    ),
                );
            } else {
                let q = {
                    let inner = rc.borrow();
                    let template =
                        pull_request_template_in_fs(inner.client.fs(), &inner.info.top_level);
                    question_of(pull_request(&BranchRange {
                        base: ref_name,
                        head: inner.branch.clone(),
                        commits,
                        stat: output_of(&r[1]),
                        patch: output_of(&r[2]),
                        pull_request_template: template,
                        conversation: inner.conversation.clone(),
                    }))
                };
                answer_pull_request_question(&rc, q.system, q.prompt, String::new());
            }
        }),
    });
}

fn fail_pull_request_question(rc: &Rc<RefCell<Inner>>, why: String) {
    answer_pull_request_question(rc, String::new(), String::new(), why);
}

fn answer_pull_request_question(
    rc: &Rc<RefCell<Inner>>,
    system: String,
    prompt: String,
    error: String,
) {
    let open_without_ai = {
        let mut inner = rc.borrow_mut();
        inner.pr_question_error = error.clone();
        if inner.pr_to_write.is_none() {
            inner.emit(CodeGitEvent::PullRequestQuestionReady {
                system,
                prompt,
                error,
            });
            return;
        }
        // (No question to ask — no base, nothing of its own —: opened as without the AI.)
        if prompt.is_empty() {
            true
        } else {
            inner.emit(CodeGitEvent::StartPrWaitTimer(MAX_PULL_REQUEST_WAIT_MS));
            inner.emit(CodeGitEvent::PullRequestToWrite { system, prompt });
            false
        }
    };
    if open_without_ai {
        open_written_pull_request(rc, String::new(), String::new());
    }
}

fn open_written_pull_request(rc: &Rc<RefCell<Inner>>, title: String, body: String) {
    let waiting = {
        let mut inner = rc.borrow_mut();
        inner.emit(CodeGitEvent::StopPrWaitTimer);
        inner.pr_to_write.take()
    };
    let Some(mut waiting) = waiting else {
        return;
    };
    let trimmed = title.trim();
    if !trimmed.is_empty() {
        waiting.pr.title = trimmed.to_string();
        waiting.pr.body = body;
    }
    open_pull_request(
        rc,
        "commit",
        waiting.root,
        waiting.pr,
        tr!(
            "brulion::gitpanel::CodeGit",
            "Committed and pushed, but no pull request: %1"
        ),
    );
}

fn worktrees_rc(rc: &Rc<RefCell<Inner>>) {
    let generation = rc.borrow().generation;
    let weak = Rc::downgrade(rc);
    with_repo(rc, move |is_repo| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let (client, root) = {
            let inner = rc.borrow();
            if generation != inner.generation || !is_repo {
                return;
            }
            (inner.client.clone(), inner.info.top_level.clone())
        };
        let weak2 = Rc::downgrade(&rc);
        client.worktrees(&root, move |list| {
            let Some(rc) = weak2.upgrade() else {
                return;
            };
            let mut inner = rc.borrow_mut();
            if generation != inner.generation {
                return;
            }
            if !list.ok {
                inner.set_refresh_error(list.error);
                return;
            }
            let fs = inner.client.fs();
            let here = fs.canonical_path(&inner.info.top_level);
            let rows: Vec<WorktreeRow> = list
                .worktrees
                .into_iter()
                .map(|w| {
                    let current = w.path == inner.info.top_level
                        || (!here.is_empty() && fs.canonical_path(&w.path) == here);
                    WorktreeRow {
                        path: w.path,
                        branch: w.branch,
                        head: w.head,
                        bare: w.bare,
                        detached: w.detached,
                        locked: w.locked,
                        prunable: w.prunable,
                        current,
                    }
                })
                .collect();
            inner.worktree_list = rows.clone();
            inner.emit(CodeGitEvent::WorktreeListChanged);
            inner.bump();
            inner.emit(CodeGitEvent::WorktreesReady { rows });
        });
    });
}

fn changes_since_rc(rc: &Rc<RefCell<Inner>>, checkpoint: String) {
    let generation = rc.borrow().generation;
    let weak = Rc::downgrade(rc);
    with_repo(rc, move |is_repo| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let (client, root) = {
            let mut inner = rc.borrow_mut();
            if generation != inner.generation {
                return;
            }
            if !is_repo {
                let none = ChangesReport {
                    error: tr!("brulion::gitpanel::CodeGit", "Not a git repository"),
                    ..ChangesReport::default()
                };
                let rows = inner.apply_turn(&checkpoint, &none);
                inner.emit(CodeGitEvent::ChangesSinceReady { checkpoint, rows });
                return;
            }
            (inner.client.clone(), inner.info.top_level.clone())
        };
        // (The answer to this request alone: a refresh updates the turn's rows without one.)
        let weak2 = Rc::downgrade(&rc);
        client.changes_since(&root, &checkpoint.clone(), move |report| {
            let Some(rc) = weak2.upgrade() else {
                return;
            };
            let mut inner = rc.borrow_mut();
            if generation == inner.generation {
                let rows = inner.apply_turn(&checkpoint, &report);
                inner.emit(CodeGitEvent::ChangesSinceReady { checkpoint, rows });
            }
        });
    });
}

fn apply_compare(
    rc: &Rc<RefCell<Inner>>,
    generation: u64,
    serial: u64,
    base: String,
    report: ChangesReport,
    then: Option<Box<dyn FnOnce()>>,
) {
    {
        let mut inner = rc.borrow_mut();
        if generation != inner.generation {
            return;
        }
        if serial == inner.compare_serial {
            let rows = if report.ok {
                change_rows(&report.changes)
            } else {
                Vec::new()
            };
            let error = if report.ok { String::new() } else { report.error };
            if !inner.compare_loaded
                || rows != inner.compare_changes
                || error != inner.compare_error
                || base != inner.comparison_base
            {
                inner.compare_changes = rows;
                inner.compare_error = error;
                inner.comparison_base = base;
                inner.compare_loaded = true;
                inner.emit(CodeGitEvent::CompareChanged);
                inner.bump();
            }
        }
    }
    if let Some(then) = then {
        then();
    }
}

fn load_compare(rc: &Rc<RefCell<Inner>>, then: Option<Box<dyn FnOnce()>>) {
    let (on, generation, serial) = {
        let inner = rc.borrow();
        (inner.compare_on, inner.generation, inner.compare_serial)
    };
    if !on {
        if let Some(then) = then {
            then();
        }
        return;
    }
    let weak = Rc::downgrade(rc);
    with_repo(rc, move |is_repo| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let (client, root, base, target, merge_base) = {
            let inner = rc.borrow();
            if generation != inner.generation {
                return;
            }
            if !is_repo {
                drop(inner);
                apply_compare(
                    &rc,
                    generation,
                    serial,
                    String::new(),
                    ChangesReport {
                        error: tr!("brulion::gitpanel::CodeGit", "Not a git repository"),
                        ..ChangesReport::default()
                    },
                    then,
                );
                return;
            }
            (
                inner.client.clone(),
                inner.info.top_level.clone(),
                inner.compare_base.clone(),
                inner.compare_target.clone(),
                inner.compare_merge_base,
            )
        };
        if !merge_base {
            let weak2 = Rc::downgrade(&rc);
            client.changes_between(&root, &base.clone(), &target, move |r| {
                if let Some(rc) = weak2.upgrade() {
                    apply_compare(&rc, generation, serial, base, r, then);
                }
            });
            return;
        }
        let weak2 = Rc::downgrade(&rc);
        client.merge_base(&root.clone(), &base, "HEAD", move |m| {
            let Some(rc) = weak2.upgrade() else {
                return;
            };
            if !m.ok {
                apply_compare(
                    &rc,
                    generation,
                    serial,
                    String::new(),
                    ChangesReport {
                        error: m.message,
                        ..ChangesReport::default()
                    },
                    then,
                );
                return;
            }
            let resolved_base = m.value;
            let client = rc.borrow().client.clone();
            let weak3 = Rc::downgrade(&rc);
            client.changes_between(&root, &resolved_base.clone(), &target, move |r| {
                if let Some(rc) = weak3.upgrade() {
                    apply_compare(&rc, generation, serial, resolved_base, r, then);
                }
            });
        });
    });
}

fn enqueue(
    rc: &Rc<RefCell<Inner>>,
    action: &str,
    run: Box<dyn FnOnce()>,
    checkpoint_id: String,
) {
    let start = {
        let mut inner = rc.borrow_mut();
        inner.queue.push_back(Task {
            action: action.to_string(),
            run,
            checkpoint_id,
        });
        inner.emit(CodeGitEvent::BusyChanged);
        !inner.task_running
    };
    if start {
        start_next(rc);
    }
}

fn start_next(rc: &Rc<RefCell<Inner>>) {
    let task = {
        let mut inner = rc.borrow_mut();
        if inner.task_running {
            return;
        }
        let Some(task) = inner.queue.pop_front() else {
            return;
        };
        inner.task_running = true;
        inner.current_action = task.action;
        inner.emit(CodeGitEvent::BusyChanged);
        task.run
    };
    task();
}

fn task_done(rc: &Rc<RefCell<Inner>>) {
    {
        let mut inner = rc.borrow_mut();
        inner.task_running = false;
        inner.current_action.clear();
        inner.emit(CodeGitEvent::BusyChanged);
    }
    start_next(rc);
}

fn finish_action(
    rc: &Rc<RefCell<Inner>>,
    action: &str,
    ok: bool,
    message: String,
    url: String,
) {
    {
        let mut inner = rc.borrow_mut();
        inner.set_action_error(if ok { String::new() } else { message.clone() });
        inner.emit(CodeGitEvent::ActionFinished {
            action: action.to_string(),
            ok,
            message,
            url,
        });
    }
    task_done(rc);
    refresh_rc(rc);
}

fn finish_checkpoint(rc: &Rc<RefCell<Inner>>, id: String, ok: bool, message: String) {
    {
        let mut inner = rc.borrow_mut();
        inner.set_action_error(if ok { String::new() } else { message.clone() });
        inner.emit(CodeGitEvent::CheckpointMade {
            id,
            ok,
            message: message.clone(),
        });
        if !ok {
            inner.emit(CodeGitEvent::ActionFinished {
                action: "checkpoint".to_string(),
                ok: false,
                message,
                url: String::new(),
            });
        }
    }
    task_done(rc);
}

fn run_action(
    rc: &Rc<RefCell<Inner>>,
    action: &'static str,
    body: impl FnOnce(String) + 'static,
) {
    let rc_for_task = Rc::clone(rc);
    enqueue(
        rc,
        action,
        Box::new(move || {
            let generation = rc_for_task.borrow().generation;
            let weak = Rc::downgrade(&rc_for_task);
            with_repo(&rc_for_task, move |is_repo| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let (same_gen, root) = {
                    let inner = rc.borrow();
                    (
                        generation == inner.generation,
                        inner.info.top_level.clone(),
                    )
                };
                if !same_gen {
                    finish_action(
                        &rc,
                        action,
                        false,
                        tr!(
                            "brulion::gitpanel::CodeGit",
                            "The folder changed before it ran"
                        ),
                        String::new(),
                    );
                } else if !is_repo {
                    finish_action(
                        &rc,
                        action,
                        false,
                        tr!("brulion::gitpanel::CodeGit", "Not a git repository"),
                        String::new(),
                    );
                } else {
                    body(root);
                }
            });
        }),
        String::new(),
    );
}

fn simple_action(
    rc: &Rc<RefCell<Inner>>,
    action: &'static str,
    body: impl FnOnce(GitClient, String, Box<dyn FnOnce(Outcome)>) + 'static,
) {
    let rc_for_body = Rc::clone(rc);
    run_action(rc, action, move |root| {
        let client = rc_for_body.borrow().client.clone();
        let weak = Rc::downgrade(&rc_for_body);
        body(
            client,
            root,
            Box::new(move |o| {
                if let Some(rc) = weak.upgrade() {
                    finish_action(&rc, action, o.ok, o.message, o.url);
                }
            }),
        );
    });
}

fn after_commit(
    rc: &Rc<RefCell<Inner>>,
    root: String,
    committed: Outcome,
    after: AfterCommit,
) {
    if !committed.ok || (!after.push && !after.create_pr) {
        finish_action(rc, "commit", committed.ok, committed.message, String::new());
        return;
    }
    let client = rc.borrow().client.clone();
    let weak = Rc::downgrade(rc);
    client.push(&root.clone(), move |pushed| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        if !pushed.ok {
            finish_action(
                &rc,
                "commit",
                false,
                tr!(
                    "brulion::gitpanel::CodeGit",
                    "Committed, but the push failed: %1",
                    pushed.message
                ),
                String::new(),
            );
            return;
        }
        if !after.create_pr {
            finish_action(
                &rc,
                "commit",
                true,
                tr!("brulion::gitpanel::CodeGit", "Committed and pushed"),
                String::new(),
            );
            refresh_pull_request_rc(&rc);
            return;
        }
        let title = if after.pr_title.trim().is_empty() {
            subject_of(&after.message)
        } else {
            after.pr_title.trim().to_string()
        };
        let pr = PullRequest {
            title,
            body: after.pr_body.clone(),
            draft: after.draft,
            base: after.pr_base.clone(),
            ..PullRequest::default()
        };
        // (No description given and the AI writes them: its text first — T3 Code's.)
        let ask_ai = {
            let mut inner = rc.borrow_mut();
            if inner.writes_pull_requests && after.pr_body.trim().is_empty() {
                inner.pr_to_write = Some(WaitingPullRequest {
                    root: root.clone(),
                    pr: pr.clone(),
                });
                true
            } else {
                false
            }
        };
        if ask_ai {
            request_pull_request_question_rc(&rc, after.pr_base);
            return;
        }
        open_pull_request(
            &rc,
            "commit",
            root,
            pr,
            tr!(
                "brulion::gitpanel::CodeGit",
                "Committed and pushed, but no pull request: %1"
            ),
        );
    });
}

fn open_pull_request(
    rc: &Rc<RefCell<Inner>>,
    action: &'static str,
    root: String,
    request: PullRequest,
    failure_prefix: String,
) {
    // The branch name of HEAD now (a commit on a new branch switched to it).
    let (client, branch) = {
        let inner = rc.borrow();
        (inner.client.clone(), inner.branch.clone())
    };
    let weak = Rc::downgrade(rc);
    let sym_args: Vec<String> = ["symbolic-ref", "-q", "--short", "HEAD"]
        .into_iter()
        .map(str::to_string)
        .collect();
    client.git(&root.clone(), &sym_args, &ro(), move |h| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let head = if h.ok() {
            brulion_qt::from_utf8(&h.out).trim().to_string()
        } else {
            branch
        };
        let client = rc.borrow().client.clone();
        let weak2 = Rc::downgrade(&rc);
        client.pull_request_target(&root.clone(), &head.clone(), move |fork| {
            let Some(rc) = weak2.upgrade() else {
                return;
            };
            let mut pr = request;
            pr.head = if fork.head.is_empty() {
                head
            } else {
                fork.head
            };
            pr.repo = fork.repo;
            let client = rc.borrow().client.clone();
            let weak3 = Rc::downgrade(&rc);
            client.create_pull_request(&root, &pr, move |opened| {
                let Some(rc) = weak3.upgrade() else {
                    return;
                };
                let message = if opened.ok || failure_prefix.is_empty() {
                    opened.message
                } else {
                    brulion_tr::arg(&failure_prefix, &[&opened.message])
                };
                finish_action(&rc, action, opened.ok, message, opened.url);
                refresh_pull_request_rc(&rc);
            });
        });
    });
}

fn set_pull_request(rc: &Rc<RefCell<Inner>>, pr: PullRequestState) {
    let mut inner = rc.borrow_mut();
    if pr == inner.pull_request {
        return;
    }
    inner.pull_request = pr;
    inner.emit(CodeGitEvent::PullRequestChanged);
    inner.bump();
}

fn refresh_pull_request_rc(rc: &Rc<RefCell<Inner>>) {
    let (serial, generation, client, root, branch, can_ask) = {
        let mut inner = rc.borrow_mut();
        inner.pr_serial += 1;
        let can_ask = !inner.client.gh_program().is_empty()
            && inner.info.is_repo
            && !inner.branch.is_empty()
            && !inner.detached;
        (
            inner.pr_serial,
            inner.generation,
            inner.client.clone(),
            inner.info.top_level.clone(),
            inner.branch.clone(),
            can_ask,
        )
    };
    if !can_ask {
        set_pull_request(rc, PullRequestState::default());
        return;
    }
    let weak = Rc::downgrade(rc);
    client.pull_request_target(&root.clone(), &branch, move |fork| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let client = {
            let inner = rc.borrow();
            if generation != inner.generation || serial != inner.pr_serial {
                return;
            }
            inner.client.clone()
        };
        let weak2 = Rc::downgrade(&rc);
        client.pull_request_for(&root, &fork.head, &fork.repo, move |s| {
            let Some(rc) = weak2.upgrade() else {
                return;
            };
            {
                let inner = rc.borrow();
                if generation != inner.generation || serial != inner.pr_serial {
                    return;
                }
            }
            if !s.ok {
                // (gh failed — offline, signed out: what was known stays)
                return;
            }
            if !s.found {
                set_pull_request(&rc, PullRequestState::default());
                return;
            }
            set_pull_request(
                &rc,
                PullRequestState {
                    number: s.pr.number,
                    url: s.pr.url,
                    state: s.pr.state,
                    title: s.pr.title,
                    base_ref_name: s.pr.base_ref_name,
                },
            );
        });
    });
}

fn stashes_rc(rc: &Rc<RefCell<Inner>>) {
    let generation = rc.borrow().generation;
    let weak = Rc::downgrade(rc);
    with_repo(rc, move |is_repo| {
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let (client, root) = {
            let inner = rc.borrow();
            if generation != inner.generation || !is_repo {
                return;
            }
            (inner.client.clone(), inner.info.top_level.clone())
        };
        let weak2 = Rc::downgrade(&rc);
        client.stashes(&root, move |list| {
            let Some(rc) = weak2.upgrade() else {
                return;
            };
            let mut inner = rc.borrow_mut();
            if generation != inner.generation {
                return;
            }
            if !list.ok {
                inner.set_refresh_error(list.error);
                return;
            }
            let rows: Vec<StashRow> = list
                .stashes
                .into_iter()
                .map(|st| {
                    let when = inner.when(st.time);
                    StashRow {
                        index: st.index,
                        oid: st.oid,
                        message: st.message,
                        branch: st.branch,
                        time: st.time,
                        when,
                    }
                })
                .collect();
            if rows == inner.stash_list {
                return;
            }
            inner.stash_list = rows;
            inner.emit(CodeGitEvent::StashListChanged);
            inner.bump();
        });
    });
}
