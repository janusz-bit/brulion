//! A notebook kept in a folder of a GitHub repository's branch: the newest version pulled into
//! the vault, the notebook's changes committed, or proposed as a pull request (`reposync.h`,
//! `reposync.cpp`; commits and proposals are in [`crate::reposync_commit`]).
//!
//! Pulls, commits and proposes the notebook's changes. One operation at a time (another one asked
//! meanwhile fails at once with Validation "busy"); every callback runs from the event loop.
//!
//! The bookkeeping (device-local, the vault's `LocalStore` under "github/"): the link it belongs
//! to, the commit last pulled or committed with its root tree and the folder's tree, the Git blob
//! id of every notebook file at that commit (the merge base: a file whose content hashes to it is
//! unchanged here), the files kept elsewhere (Git LFS), the names spelled otherwise in the
//! repository (decomposed Unicode) and the proposal.
//!
//! Pull: the branch's head (If-None-Match: an unmoved branch costs nothing), the folder's tree
//! (its id from the parent folder's listing; an unchanged folder is not listed again), then per
//! file — new or changed there and unchanged here: downloaded (verified against its blob id);
//! removed there and unchanged here: to the trash (empty folders left behind removed) — unless
//! its content arrived under one new name there, then renamed here too (`Vault::rename`); changed
//! on both sides: text merged three-way against the version both had (`merge3`, the config key by
//! key, drawings element by element, the personal dictionary as a set of words — sorted, one a
//! line, never a conflict), else this device's version kept and GitHub's saved beside
//! it as "Name.conflict-GitHub-<stamp>.ext" — once; removed here and changed there: restored;
//! changed here and removed there: kept. Files without a token come from
//! raw.githubusercontent.com, with one through the API. A pull with failures does not count as
//! complete (the next one compares everything again).
//!
//! Commit: a pull first, then the selected changes (all by default; conflict copies never) as one
//! commit on the branch's head — text inline in the new tree, other files as uploaded blobs, the
//! executable bit and the repository's spelling of names kept — and the branch moved to it only
//! as a fast-forward (it moved meanwhile: pulled and committed again, once). An empty repository
//! gets its first file through the contents API.
//!
//! Propose: a pull first, then the changes as a commit on a new branch "brulion/<stamp>" — in the
//! repository when the token may push there, else in the user's fork (made when missing, waited
//! for) — and a pull request to the notebook's branch. While it is open, proposing again updates
//! it: one more commit on its branch holding every file it changes at this device's version (a
//! merge commit when the notebook's branch moved meanwhile), never a second pull request.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::{Rc, Weak};

use brulion_qtjson::{Object, Value, parse};
use brulion_qurl::Url;
use brulion_sync::merge::merge_word_set3;
use brulion_sync::{
    Callback, Post, SyncTime, Task, conflict_copy_path, decode_sync_text, is_sync_text_path,
    is_syncable_path, merge_json3, merge3, parse_brulion_conflict,
};
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::{nfc, to_lower};
pub use brulion_vault::config::is_notebook_data_file;
use brulion_vault::config::{VAULT_CONFIG_PATH, VAULT_DICTIONARY_PATH};
use brulion_vault::fs::Kind;
use brulion_vault::localstore::LocalStore;
use brulion_vault::types::{ChangeSource, FileStat, VaultChange, VaultPath};
use brulion_vault::util::{ContentRead, decode_utf8, read_content};
use brulion_vault::{Vault, WriteOutcome};

use crate::client::{
    BranchHead, ErrorCode, FileCommit, GitHubError, NewTreeEntry, PullRequest, RepoHost, RepoId,
    Repository, TreeEntry, detail, no_url, object_of,
};
use crate::gitobjects::{
    EXECUTABLE_MODE, FILE_MODE, SUBMODULE_MODE, SYMLINK_MODE, blob_sha, is_lfs_pointer, is_sha,
};

/// The device name in conflict copies of GitHub's versions.
pub const CONFLICT_DEVICE: &str = "GitHub";
/// Larger files are left out (GitHub refuses files over 100 MB).
pub const DEFAULT_MAX_FILE_SIZE: i64 = 50 * 1024 * 1024;
/// Text up to this size travels inline in a new tree; larger files and binary ones as blobs.
pub const INLINE_TEXT_LIMIT: i64 = 1024 * 1024;

pub(crate) const LINK_KEY: &str = "github/link";
pub(crate) const STATE_KEY: &str = "github/state";
pub(crate) const FILES_KEY: &str = "github/files";
const EXECUTABLE_KEY: &str = "github/executable";
const NAMES_KEY: &str = "github/names";
const LFS_KEY: &str = "github/lfs";
pub(crate) const PROPOSAL_KEY: &str = "github/proposal";
pub(crate) const REPOSITORY_KEY: &str = "github/repository";

/// What a notebook is linked to: a branch of a repository and the folder of it that is the
/// notebook ("" = the whole repository).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepoLink {
    pub repo: RepoId,
    pub branch: String,
    pub folder: String,
}

impl RepoLink {
    pub fn is_valid(&self) -> bool {
        self.repo.is_valid() && !self.branch.is_empty()
    }

    /// The repository path of a notebook path.
    pub fn repo_path(&self, path: &str) -> String {
        if self.folder.is_empty() {
            path.to_owned()
        } else {
            format!("{}/{path}", self.folder)
        }
    }

    pub fn to_json(&self) -> Value {
        object_of(vec![
            ("owner", self.repo.owner.as_str().into()),
            ("name", self.repo.name.as_str().into()),
            ("branch", self.branch.as_str().into()),
            ("folder", self.folder.as_str().into()),
        ])
    }

    pub fn from_json(json: &Value) -> RepoLink {
        RepoLink {
            repo: RepoId::new(
                json.get("owner").to_qstring(),
                json.get("name").to_qstring(),
            ),
            branch: json.get("branch").to_qstring(),
            folder: json.get("folder").to_qstring(),
        }
    }
}

/// The files of a repository folder that belong to the notebook: what the vault tracks and syncs
/// ([`is_syncable_path`]: no .git, .github, .obsidian, .trash, temp files), without hidden files
/// and folders (".gitignore", ".editorconfig": the repository's, not notes) — except the
/// notebook's own files of its settings folder ([`is_notebook_data_file`]: ".brulion/config.json",
/// ".brulion/dictionary.txt" and the comments, ".brulion/comments/<name>.md") — and without names
/// holding a backslash (a separator in the vault: such a name stands for another file there).
pub fn is_notebook_path(path: &str) -> bool {
    if is_notebook_data_file(path) {
        return true;
    }
    // The vault takes a backslash for a separator (paths::normalize): "a\..\.x" would write ".x".
    if path.is_empty() || path.contains('\\') || !is_syncable_path(path) {
        return false;
    }
    !path
        .split('/')
        .any(|segment| segment.is_empty() || segment.starts_with('.'))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

/// A notebook file that differs from the version last pulled or committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalChange {
    pub path: VaultPath,
    pub kind: ChangeKind,
    /// The open proposal holds this very version.
    pub proposed: bool,
}

/// "added" | "modified" | "deleted".
pub fn change_kind_name(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "added",
        ChangeKind::Modified => "modified",
        ChangeKind::Deleted => "deleted",
    }
}

/// The notebook's pull request (the last one it proposed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub number: i32,
    pub url: Url,
    pub title: String,
    /// "open" | "closed" | "merged".
    pub state: String,
    /// The repository holding its branch: the user's fork, or the repository itself.
    pub head: RepoId,
    pub branch: String,
    /// The branch's last commit Brulion made.
    pub commit: String,
    /// The commit of the notebook's branch that commit was made on.
    pub base: String,
    /// The notebook files it changes, with their versions there ("" = removed).
    pub files: BTreeMap<VaultPath, String>,
}

impl Default for Proposal {
    fn default() -> Self {
        Proposal {
            number: 0,
            url: no_url(),
            title: String::new(),
            state: String::new(),
            head: RepoId::default(),
            branch: String::new(),
            commit: String::new(),
            base: String::new(),
            files: BTreeMap::new(),
        }
    }
}

impl Proposal {
    pub fn is_open(&self) -> bool {
        self.number > 0 && self.state == "open"
    }

    pub fn to_json(&self) -> Value {
        let mut files = Object::new();
        for (path, version) in &self.files {
            files.insert(path.as_str(), version.as_str());
        }
        object_of(vec![
            ("number", self.number.into()),
            ("url", self.url.to_display_string().into()),
            ("title", self.title.as_str().into()),
            ("state", self.state.as_str().into()),
            ("headOwner", self.head.owner.as_str().into()),
            ("headName", self.head.name.as_str().into()),
            ("branch", self.branch.as_str().into()),
            ("commit", self.commit.as_str().into()),
            ("base", self.base.as_str().into()),
            ("files", Value::Object(files)),
        ])
    }

    pub fn from_json(json: &Value) -> Option<Proposal> {
        let number = json.get("number").to_int();
        if number <= 0 {
            return None;
        }
        let mut proposal = Proposal {
            number,
            url: Url::new(&json.get("url").to_qstring()),
            title: json.get("title").to_qstring(),
            state: json.get("state").to_qstring(),
            head: RepoId::new(
                json.get("headOwner").to_qstring(),
                json.get("headName").to_qstring(),
            ),
            branch: json.get("branch").to_qstring(),
            commit: json.get("commit").to_qstring(),
            base: json.get("base").to_qstring(),
            files: BTreeMap::new(),
        };
        if let Some(files) = json.get("files").as_object() {
            for (path, version) in files.iter() {
                proposal
                    .files
                    .insert(path.as_str().to_owned(), version.to_qstring());
            }
        }
        Some(proposal)
    }
}

/// A file a pull or a commit left out or could not handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileProblem {
    pub path: VaultPath,
    /// Left out: "too-large", "lfs" (Git LFS keeps its content), "symlink", "submodule",
    /// "case-clash" (another file of the folder has its name in another letter case), "name" (two
    /// names that are one in Unicode's composed form). Failed: "download-failed", "integrity",
    /// "read-failed", "write-failed", "changed-meanwhile", "conflict-copy-failed".
    pub code: String,
    /// Technical (English).
    pub message: String,
}

fn problem(path: &str, code: &str, message: impl Into<String>) -> FileProblem {
    FileProblem {
        path: path.to_owned(),
        code: code.to_owned(),
        message: message.into(),
    }
}

/// What one pull did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PullReport {
    /// The branch's newest commit ("" for an empty repository).
    pub commit: String,
    /// The branch has not moved since the last complete pull.
    pub up_to_date: bool,
    /// The branch has no such folder (yet): a commit creates it.
    pub folder_missing: bool,
    /// No commit at all yet.
    pub empty_repository: bool,
    /// New or changed on GitHub, written here.
    pub downloaded: i32,
    /// Removed on GitHub, moved to the trash here.
    pub deleted_local: i32,
    /// Renamed or moved on GitHub (unchanged), renamed here too.
    pub renamed: i32,
    /// Changed on both sides, merged.
    pub merged: i32,
    /// Removed on GitHub but changed here: kept (a commit adds it again).
    pub kept: i32,
    /// Changed on both sides and not merged: this device's version kept.
    pub conflicts: Vec<VaultPath>,
    /// GitHub's versions of those, saved beside them.
    pub conflict_copies: Vec<VaultPath>,
    /// Left out on purpose.
    pub skipped: Vec<FileProblem>,
    /// Failed; tried again by the next pull.
    pub errors: Vec<FileProblem>,
    /// Every notebook path the pull wrote or removed.
    pub written: Vec<VaultPath>,
    /// The pull stopped on this.
    pub error: GitHubError,
    /// Why nothing was tried: "busy" (another operation runs), "not-linked" (no repository, or the
    /// vault or store is gone), "vault-unavailable" (the notebook's folder is missing or on
    /// another storage), "remote-empty" (every file pulled before is gone from the branch's
    /// folder — a deleted branch or folder: nothing is removed here); "" when nothing was
    /// refused.
    pub refused: String,
    /// The proposal's state, when the pull asked for it.
    pub proposal: Option<Proposal>,
    pub duration_ms: i64,
}

impl PullReport {
    pub fn failed(&self) -> bool {
        self.error.is_error() || !self.refused.is_empty()
    }
}

/// What one commit or proposal did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommitReport {
    /// The pull that came first.
    pub pull: PullReport,
    /// The new commit ("" when none was made).
    pub commit: String,
    /// The files it added, changed or removed.
    pub committed: Vec<VaultPath>,
    pub nothing_to_commit: bool,
    /// Why nothing was tried: "conflicts" (conflicts selected: merge them first —
    /// `conflicts_pending`), "pull-incomplete" (the pull before could not bring every file up to
    /// date), "local-empty" (every file pulled before is gone here: the storage?), "no-token",
    /// "read-only" (the token may not push to the repository: propose instead), "unsupported"
    /// (a host that writes no trees makes no proposals), "proposal-moved" (the proposal's branch
    /// changed on GitHub), the pull's refusals; "" when nothing was refused.
    pub refused: String,
    pub conflicts_pending: Vec<VaultPath>,
    /// `propose`: the pull request.
    pub proposal: Option<Proposal>,
    /// `propose` made the user's fork.
    pub forked: bool,
    pub error: GitHubError,
}

impl CommitReport {
    pub fn failed(&self) -> bool {
        self.error.is_error() || !self.refused.is_empty() || self.pull.failed()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    None,
    Pull,
    Commit,
    Propose,
    Refresh,
}

/// What the bookkeeping holds under "github/" (the module comment).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct State {
    /// The link the bookkeeping belongs to.
    pub link: RepoLink,
    /// The commit last pulled or made ("" none).
    pub commit: String,
    /// Its root tree.
    pub tree: String,
    /// The notebook folder's tree in it ("" unknown or missing).
    pub folder_tree: String,
    /// Of the branch's answer, for If-None-Match.
    pub etag: String,
    /// The last pull handled every file (commit and etag can be trusted).
    pub complete: bool,
    pub folder_missing: bool,
    pub empty_repository: bool,
    /// ms since epoch.
    pub pulled_at: i64,
    /// Notebook path → blob id at `commit` (the merge base).
    pub files: HashMap<VaultPath, String>,
    /// Mode 100755.
    pub executable: HashSet<VaultPath>,
    /// Notebook path → the repository's spelling, when it differs.
    pub names: HashMap<VaultPath, String>,
    /// Git LFS pointers left out: path → blob id.
    pub lfs: HashMap<VaultPath, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JobKind {
    Download,
    Merge,
    Delete,
    /// A file GitHub removed whose unchanged content it added under another name — moved here too
    /// (`Vault::rename`: its history, favourite and folds follow), nothing downloaded.
    Rename,
}

/// One file of a pull to bring up to date.
#[derive(Debug, Clone)]
pub(crate) struct Job {
    pub kind: JobKind,
    pub path: VaultPath,
    /// Blob id on GitHub ("" Delete).
    pub remote: String,
    /// Blob id both had ("" none).
    pub base: String,
    /// Blob id here when planned ("" missing).
    pub local: String,
    /// Rename: the old name.
    pub from: VaultPath,
}

/// An entry waiting for its blob.
#[derive(Debug, Clone)]
pub(crate) struct Blob {
    /// Index in `entries`.
    pub entry: usize,
    pub bytes: Vec<u8>,
    /// Git's id of `bytes`.
    pub sha: String,
}

type PullDone = Box<dyn FnOnce(&PullReport)>;
type CommitDone = Box<dyn FnOnce(&CommitReport)>;

/// One running operation. Kept alive by the callbacks waiting for GitHub.
pub(crate) struct Run {
    /// The RepoSync running it: a callback that outlived it ends at [`alive`] without touching it.
    pub owner: Weak<Core>,
    pub operation: Operation,
    pub generation: i32,
    /// The monotonic clock at the start.
    pub started: i64,
    pub pull_done: Option<PullDone>,
    pub commit_done: Option<CommitDone>,
    pub pull: PullReport,
    pub commit: CommitReport,
    /// The bookkeeping being brought up to date.
    pub state: State,
    /// As the operation found it.
    pub before: State,
    /// The branch's head (empty: unchanged or no commit).
    pub head: BranchHead,

    // ---- pull -----------------------------------------------------------------------------
    /// The folder's tree ("" missing).
    pub folder_sha: String,
    /// GitHub's notebook files → blob id.
    pub remote: HashMap<VaultPath, String>,
    pub remote_names: HashMap<VaultPath, String>,
    pub remote_executable: HashSet<VaultPath>,
    /// This device's notebook files → blob id.
    pub local: HashMap<VaultPath, String>,
    /// Files here that could not be read or are too large.
    pub unknown: HashSet<VaultPath>,
    pub jobs: Vec<Job>,
    pub next_job: usize,
    pub active_jobs: i32,
    pub done_jobs: i32,
    /// Folders of files the pull removed.
    pub emptied_folders: HashSet<String>,

    // ---- commit and propose ---------------------------------------------------------------
    pub message: String,
    pub title: String,
    pub body: String,
    /// Selected (none: every change).
    pub paths: Vec<String>,
    /// The changed files to commit or propose.
    pub targets: Vec<VaultPath>,
    /// The repository's (an empty repository's first commit).
    pub default_branch: String,
    /// An empty repository's first file, committed on its own.
    pub first_committed: Vec<VaultPath>,
    /// A new proposal's branch.
    pub branch_name: String,
    /// Commits tried again after the branch moved.
    pub attempts: i32,
    /// Where blobs, trees and commits are made.
    pub target: RepoId,
    pub entries: Vec<NewTreeEntry>,
    pub blobs: Vec<Blob>,
    /// The blob each entry's file came from (repository path → sha; "" new).
    pub bases: HashMap<String, String>,
    pub next_blob: usize,
    pub active_blobs: i32,
    /// Committed: path → blob id ("" removed).
    pub new_shas: HashMap<VaultPath, String>,
    /// The open proposal being updated.
    pub proposal: Option<Proposal>,
}

pub(crate) type RunRc = Rc<RefCell<Run>>;

#[derive(Debug, Clone, Default)]
struct CachedSha {
    size: i64,
    mtime: i64,
    fine_mtime: Option<i64>,
    sha: String,
}

enum DiskCheck {
    /// No entry exists on disk at `path`.
    Missing,
    /// A regular reachable file within `max_file_size`.
    File(Vec<u8>),
    /// A directory exists at `path` (not a file).
    Dir,
    /// Unreadable, symlink, behind an unfollowed link, special file, or larger than
    /// `max_file_size`.
    Unreadable(String),
}

/// The host's clocks and event loop for a [`RepoSync`].
pub struct RepoSyncEnv {
    /// Runs a task from the event loop, never inside the call.
    pub post: Post,
    /// Runs a task from the event loop after the given milliseconds.
    pub post_after: Rc<dyn Fn(u32, Task)>,
    /// The local wall clock and ms since the epoch: conflict copy names, proposal branches,
    /// times.
    pub clock: Rc<dyn Fn() -> SyncTime>,
    /// A clock that never goes back, ms (durations).
    pub monotonic: Rc<dyn Fn() -> i64>,
}

impl std::fmt::Debug for RepoSyncEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RepoSyncEnv").finish_non_exhaustive()
    }
}

/// What gets the phase of a running operation, and how far it is.
pub type ProgressFn = Box<dyn Fn(&str, i32, i32)>;
type ProgressListener = Rc<dyn Fn(&str, i32, i32)>;

/// The state of a [`RepoSync`], shared with the callbacks of its operations.
pub(crate) struct Core {
    vault: Weak<RefCell<Vault>>,
    client: Weak<dyn RepoHost>,
    store: Weak<RefCell<LocalStore>>,
    post: Post,
    pub(crate) post_after: Rc<dyn Fn(u32, Task)>,
    clock: RefCell<Rc<dyn Fn() -> SyncTime>>,
    pub(crate) monotonic: Rc<dyn Fn() -> i64>,
    pub(crate) link: RefCell<RepoLink>,
    pub(crate) max_file_size: Cell<i64>,
    pub(crate) concurrency: Cell<i32>,
    pub(crate) fork_wait_ms: Cell<i32>,
    pub(crate) fork_attempts: Cell<i32>,
    pub(crate) operation: Cell<Operation>,
    pub(crate) generation: Cell<i32>,
    pub(crate) run: RefCell<Option<RunRc>>,
    shas: RefCell<HashMap<VaultPath, CachedSha>>,
    progress: RefCell<Vec<ProgressListener>>,
    state_changed: RefCell<Vec<Rc<dyn Fn()>>>,
}

/// The run is still the current operation of a RepoSync that has all it needs. A callback that
/// outlived its RepoSync must not touch it: it gets `None`.
pub(crate) fn alive(run: &RunRc) -> Option<Rc<Core>> {
    let (core, generation) = {
        let r = run.borrow();
        (r.owner.upgrade()?, r.generation)
    };
    let ok = core.generation.get() == generation
        && core.run.borrow().is_some()
        && core.vault().is_some()
        && core.client().is_some()
        && core.store().is_some();
    ok.then_some(core)
}

fn busy_error() -> GitHubError {
    GitHubError::make(
        ErrorCode::Validation,
        "Another GitHub operation is running",
        0,
    )
}

fn map_json(map: &HashMap<VaultPath, String>) -> Value {
    let mut out = Object::new();
    for (path, value) in map {
        out.insert(path.as_str(), value.as_str());
    }
    Value::Object(out)
}

fn map_from_json(value: &Value) -> HashMap<VaultPath, String> {
    let mut out = HashMap::new();
    if let Some(object) = value.as_object() {
        for (key, v) in object.iter() {
            if v.is_string() {
                out.insert(key.as_str().to_owned(), v.to_qstring());
            }
        }
    }
    out
}

fn sorted_paths(a: &HashMap<VaultPath, String>, b: &HashMap<VaultPath, String>) -> Vec<String> {
    let mut all: HashSet<&String> = a.keys().collect();
    all.extend(b.keys());
    let mut sorted: Vec<String> = all.into_iter().cloned().collect();
    sorted.sort_by(|x, y| utf16_cmp(x, y));
    sorted
}

/// A drawing changed on both sides is merged element by element, never line by line (as
/// Nextcloud's sync does).
fn is_drawing_text(path: &str, text: &str) -> bool {
    let head = detail::cut(text, brulion_drawing::excalidraw::HEAD_BYTES);
    brulion_drawing::drawingfile::looks_like_drawing_file(path, head.as_bytes())
}

fn is_json_object(text: &str) -> bool {
    parse(text.as_bytes()).is_ok_and(|doc| doc.is_object())
}

/// The three versions merged — the config key by key, drawings element by element, other text
/// line by line —; `None` when they cannot be merged without the user. (The dictionary never
/// comes here: [`merge_dictionary`].)
fn merge_texts(path: &str, base: &str, local: &str, remote: &str, now_ms: i64) -> Option<String> {
    if path == VAULT_CONFIG_PATH {
        let lines = merge3(base, local, remote);
        if lines.clean && is_json_object(&lines.text) {
            return Some(lines.text);
        }
        return merge_json3(base, local, remote);
    }
    // A canvas: node by node, never line by line (as Nextcloud's sync).
    if brulion_canvas::canvas::is_canvas_path(path) {
        if remote == base {
            return Some(local.to_owned());
        }
        if local == base {
            return Some(remote.to_owned());
        }
        return brulion_canvas::merge::merge_canvas_files(base, local, remote);
    }
    if is_drawing_text(path, local) || is_drawing_text(path, remote) {
        if remote == base {
            return Some(local.to_owned());
        }
        if local == base {
            return Some(remote.to_owned());
        }
        let merged = brulion_drawing::merge::merge_drawing_files(
            base.as_bytes(),
            local.as_bytes(),
            remote.as_bytes(),
            now_ms,
        )?;
        return decode_sync_text(&merged);
    }
    let result = merge3(base, local, remote);
    result.clean.then_some(result.text)
}

/// The personal dictionary changed on both sides: a set of words, merged as one against the
/// version both had — a word either side added is in, a word either side removed is out —, the
/// union when there is none (`base`: `None`). Sorted, one word a line; never a conflict, whatever
/// the bytes (read as the vault reads them: what is no UTF-8 becomes U+FFFD inside its word).
fn merge_dictionary(base: Option<&[u8]>, local: &str, remote: &[u8]) -> String {
    let base = base.map(decode_utf8).unwrap_or_default();
    merge_word_set3(&base, local, &decode_utf8(remote))
}

fn civil(t: brulion_qt::IsoDateTime) -> jiff::civil::DateTime {
    jiff::civil::DateTime::new(
        t.year as i16,
        t.month as i8,
        t.day as i8,
        t.hour as i8,
        t.minute as i8,
        t.second as i8,
        i32::from(t.msec) * 1_000_000,
    )
    .unwrap_or_default()
}

/// `QDateTime::toString("yyyyMMdd-HHmmss")`.
pub(crate) fn stamp_of(t: &SyncTime) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        t.local.year, t.local.month, t.local.day, t.local.hour, t.local.minute, t.local.second
    )
}

impl Core {
    pub(crate) fn vault(&self) -> Option<Rc<RefCell<Vault>>> {
        self.vault.upgrade()
    }

    pub(crate) fn client(&self) -> Option<Rc<dyn RepoHost>> {
        self.client.upgrade()
    }

    pub(crate) fn store(&self) -> Option<Rc<RefCell<LocalStore>>> {
        self.store.upgrade()
    }

    pub(crate) fn link(&self) -> RepoLink {
        self.link.borrow().clone()
    }

    pub(crate) fn now(&self) -> SyncTime {
        let clock = self.clock.borrow().clone();
        clock()
    }

    pub(crate) fn emit_progress(&self, phase: &str, done: i32, total: i32) {
        let listeners: Vec<ProgressListener> = self.progress.borrow().clone();
        for listener in listeners {
            listener(phase, done, total);
        }
    }

    pub(crate) fn emit_state_changed(&self) {
        let listeners: Vec<Rc<dyn Fn()>> = self.state_changed.borrow().clone();
        for listener in listeners {
            listener();
        }
    }

    /// Runs `task` from the event loop.
    pub(crate) fn post_task(&self, task: Task) {
        let post = self.post.clone();
        post(task);
    }

    // ---- Bookkeeping ------------------------------------------------------------------------

    pub(crate) fn load_state(&self) -> State {
        let mut state = State::default();
        let Some(store) = self.store() else {
            return state;
        };
        let store = store.borrow();
        state.link = RepoLink::from_json(&store.get(LINK_KEY));
        let meta = store.get(STATE_KEY);
        state.commit = meta.get("commit").to_qstring();
        state.tree = meta.get("tree").to_qstring();
        state.folder_tree = meta.get("folderTree").to_qstring();
        state.etag = meta.get("etag").to_qstring();
        state.complete = meta.get("complete").to_bool();
        state.folder_missing = meta.get("folderMissing").to_bool();
        state.empty_repository = meta.get("emptyRepository").to_bool();
        state.pulled_at = meta.get("pulledAt").to_integer();
        state.files = map_from_json(&store.get(FILES_KEY));
        for path in store.get(EXECUTABLE_KEY).items() {
            state.executable.insert(path.to_qstring());
        }
        state.names = map_from_json(&store.get(NAMES_KEY));
        state.lfs = map_from_json(&store.get(LFS_KEY));
        state
    }

    pub(crate) fn save_state(&self, state: &State) {
        let Some(store) = self.store() else {
            return;
        };
        {
            let mut store = store.borrow_mut();
            store.set(
                STATE_KEY,
                object_of(vec![
                    ("commit", state.commit.as_str().into()),
                    ("tree", state.tree.as_str().into()),
                    ("folderTree", state.folder_tree.as_str().into()),
                    ("etag", state.etag.as_str().into()),
                    ("complete", state.complete.into()),
                    ("folderMissing", state.folder_missing.into()),
                    ("emptyRepository", state.empty_repository.into()),
                    ("pulledAt", state.pulled_at.into()),
                ]),
            );
            store.set(FILES_KEY, map_json(&state.files));
            let mut executable: Vec<&String> = state.executable.iter().collect();
            executable.sort_by(|a, b| utf16_cmp(a, b));
            // Undefined removes the key.
            store.set(
                EXECUTABLE_KEY,
                if executable.is_empty() {
                    Value::Undefined
                } else {
                    Value::Array(executable.iter().map(|p| Value::from(p.as_str())).collect())
                },
            );
            store.set(
                NAMES_KEY,
                if state.names.is_empty() {
                    Value::Undefined
                } else {
                    map_json(&state.names)
                },
            );
            store.set(
                LFS_KEY,
                if state.lfs.is_empty() {
                    Value::Undefined
                } else {
                    map_json(&state.lfs)
                },
            );
        }
        self.emit_state_changed();
    }

    pub(crate) fn reset_state(&self) {
        let Some(store) = self.store() else {
            return;
        };
        {
            let mut store = store.borrow_mut();
            store.remove_prefix("github/");
            let link = self.link();
            if link.is_valid() {
                store.set(LINK_KEY, link.to_json());
            }
        }
        self.emit_state_changed();
    }

    pub(crate) fn head_commit(&self) -> String {
        self.store().map_or_else(String::new, |s| {
            s.borrow().get(STATE_KEY).get("commit").to_qstring()
        })
    }

    pub(crate) fn proposal(&self) -> Option<Proposal> {
        let store = self.store()?;
        let json = store.borrow().get(PROPOSAL_KEY);
        Proposal::from_json(&json)
    }

    pub(crate) fn repository(&self) -> Option<Repository> {
        let store = self.store()?;
        let json = store.borrow().get(REPOSITORY_KEY);
        if json.as_object().is_none_or(|o| o.is_empty()) {
            return None;
        }
        Some(Repository {
            id: self.link().repo,
            default_branch: json.get("defaultBranch").to_qstring(),
            is_private: json.get("private").to_bool(),
            is_fork: json.get("fork").to_bool(),
            archived: json.get("archived").to_bool(),
            empty: false,
            permissions_known: json.get("permissionsKnown").to_bool(),
            can_push: json.get("canPush").to_bool(),
            html_url: Url::new(&json.get("url").to_qstring()),
        })
    }

    // ---- Local files ------------------------------------------------------------------------

    /// Reads fresh metadata and (when a regular file within `max_file_size`) bytes directly from
    /// the underlying filesystem, bypassing the vault's cached file tree and `shas` cache.
    fn fresh_disk_check(&self, path: &str) -> DiskCheck {
        let Some(vault) = self.vault() else {
            return DiskCheck::Unreadable("Vault is gone".to_owned());
        };
        let (fs, abs, reaches) = {
            let v = vault.borrow();
            (v.fs(), v.absolute_path(path), v.reaches(path))
        };
        if !reaches {
            return DiskCheck::Unreadable("links are not followed".to_owned());
        }
        let max = self.max_file_size.get();
        if max < 0 {
            return DiskCheck::Unreadable("file is too large".to_owned());
        }
        match fs.metadata(&abs) {
            None => DiskCheck::Missing,
            Some(meta) if meta.is_symlink => {
                DiskCheck::Unreadable("links are not followed".to_owned())
            }
            Some(meta) if !meta.exists() => DiskCheck::Missing,
            Some(meta) if meta.is_dir() => DiskCheck::Dir,
            Some(meta) if !meta.is_file() => DiskCheck::Unreadable("not a regular file".to_owned()),
            Some(meta) => {
                if meta.target.as_ref().is_some_and(|t| t.size > max) {
                    return DiskCheck::Unreadable(format!("it is larger than {max} bytes"));
                }
                match read_content(fs.as_ref(), &abs, max as u64) {
                    ContentRead::Ok(bytes) => DiskCheck::File(bytes),
                    ContentRead::Link => {
                        DiskCheck::Unreadable("links to files are not followed".to_owned())
                    }
                    ContentRead::TooBig => {
                        DiskCheck::Unreadable(format!("it is larger than {max} bytes"))
                    }
                    ContentRead::Failed(error) => {
                        if fs.metadata(&abs).is_none() {
                            DiskCheck::Missing
                        } else {
                            DiskCheck::Unreadable(error)
                        }
                    }
                }
            }
        }
    }

    /// The blob id of a notebook file here, checked against fresh on-disk metadata: `Some("")`
    /// for a missing one, `None` when it cannot be read, is a folder/link/unfollowed path, or is
    /// too large.
    pub(crate) fn local_sha(&self, path: &str) -> Option<String> {
        let vault = self.vault()?;
        let (fs, abs, reaches) = {
            let v = vault.borrow();
            (v.fs(), v.absolute_path(path), v.reaches(path))
        };
        if !reaches {
            self.shas.borrow_mut().remove(path);
            return None;
        }
        let max = self.max_file_size.get();
        if max < 0 {
            self.shas.borrow_mut().remove(path);
            return None;
        }
        let Some(meta) = fs.metadata(&abs) else {
            self.shas.borrow_mut().remove(path);
            return Some(String::new()); // missing
        };
        if meta.is_symlink {
            self.shas.borrow_mut().remove(path);
            return None;
        }
        if !meta.exists() {
            self.shas.borrow_mut().remove(path);
            return Some(String::new());
        }
        let Some(target) = meta.target.filter(|t| t.kind == Kind::File) else {
            self.shas.borrow_mut().remove(path);
            return None;
        };
        if target.size > max {
            self.shas.borrow_mut().remove(path);
            return None;
        }
        if target.fine_mtime.is_some()
            && let Some(cached) = self.shas.borrow().get(path)
            && cached.size == target.size
            && cached.mtime == target.mtime_ms
            && cached.fine_mtime == target.fine_mtime
        {
            return Some(cached.sha.clone());
        }
        let bytes = match read_content(fs.as_ref(), &abs, max as u64) {
            ContentRead::Ok(bytes) => bytes,
            ContentRead::Failed(_) if fs.metadata(&abs).is_none() => {
                self.shas.borrow_mut().remove(path);
                return Some(String::new());
            }
            _ => {
                self.shas.borrow_mut().remove(path);
                return None;
            }
        };
        let sha = blob_sha(&bytes);
        self.shas.borrow_mut().insert(
            path.to_owned(),
            CachedSha {
                size: target.size,
                mtime: target.mtime_ms,
                fine_mtime: target.fine_mtime,
                sha: sha.clone(),
            },
        );
        Some(sha)
    }

    /// Every file the vault lists, the notebook's own files of its settings folder, which it
    /// does not list ([`is_notebook_data_file`]: [`Vault::notebook_data_files`]), and the
    /// conflict copies of the notebook's settings ([`Vault::settings_conflict_files`]: found
    /// here so that one is never made twice and a commit waits for them, never committed —
    /// [`is_notebook_path`] leaves them out).
    pub(crate) fn notebook_files(&self) -> Vec<FileStat> {
        let Some(vault) = self.vault() else {
            return Vec::new();
        };
        let mut vault = vault.borrow_mut();
        let mut files: Vec<FileStat> = vault.files();
        files.extend(vault.notebook_data_files());
        files.extend(vault.settings_conflict_files());
        files
    }

    /// The notebook files here and their blob ids; `unknown` gets those that cannot be read or
    /// are too large (never taken for removed).
    pub(crate) fn local_shas(
        &self,
        mut unknown: Option<&mut HashSet<VaultPath>>,
    ) -> HashMap<VaultPath, String> {
        let mut out = HashMap::new();
        for file in self.notebook_files() {
            if file.is_dir || !is_notebook_path(&file.path) {
                continue;
            }
            match self.local_sha(&file.path) {
                Some(sha) if !sha.is_empty() => {
                    out.insert(file.path, sha);
                }
                _ => {
                    if let Some(unknown) = unknown.as_deref_mut() {
                        unknown.insert(file.path); // unreadable or too large: never taken for removed
                    }
                }
            }
        }
        out
    }

    pub(crate) fn on_vault_changed(&self, changes: &[VaultChange]) {
        let mut shas = self.shas.borrow_mut();
        for change in changes {
            shas.remove(&change.path);
            if !change.old_path.is_empty() {
                shas.remove(&change.old_path);
            }
        }
    }

    /// An own write or removal: the cached id of `path` is stale.
    pub(crate) fn forget_sha(&self, path: &str) {
        self.shas.borrow_mut().remove(path);
    }

    pub(crate) fn local_changes(&self) -> Vec<LocalChange> {
        let mut out = Vec::new();
        let (Some(vault), Some(_)) = (self.vault(), self.store()) else {
            return out;
        };
        let state = self.load_state();
        let local = self.local_shas(None);
        let open = self.proposal();
        // The files the open proposal changes, with their versions there ("" = removed).
        let proposed: BTreeMap<VaultPath, String> = match open {
            Some(p) if p.is_open() => p.files,
            _ => BTreeMap::new(),
        };
        for path in sorted_paths(&state.files, &local) {
            let base = state.files.get(&path).cloned().unwrap_or_default();
            match local.get(&path) {
                None => {
                    // Gone here — unless it could not be read (then it is not known to be gone).
                    if base.is_empty() || vault.borrow_mut().exists(&path) {
                        continue;
                    }
                    let flag = proposed.get(&path).is_some_and(|v| v.is_empty());
                    out.push(LocalChange {
                        path,
                        kind: ChangeKind::Deleted,
                        proposed: flag,
                    });
                }
                Some(here) => {
                    if *here == base {
                        continue;
                    }
                    if base.is_empty() && paths::is_conflict_copy(&path) {
                        continue; // a conflict copy stays on this device
                    }
                    let flag = proposed.get(&path).cloned().unwrap_or_default() == *here;
                    out.push(LocalChange {
                        path,
                        kind: if base.is_empty() {
                            ChangeKind::Added
                        } else {
                            ChangeKind::Modified
                        },
                        proposed: flag,
                    });
                }
            }
        }
        out
    }

    // ---- Operations -------------------------------------------------------------------------

    pub(crate) fn busy(&self) -> bool {
        self.operation.get() != Operation::None
    }

    /// `operation` started: its run, now the current one — or none while another operation runs.
    pub(crate) fn begin_run(self: &Rc<Self>, operation: Operation) -> Option<RunRc> {
        if self.busy() {
            return None;
        }
        self.operation.set(operation);
        self.generation.set(self.generation.get() + 1);
        let monotonic = self.monotonic.clone();
        let run = Rc::new(RefCell::new(Run {
            owner: Rc::downgrade(self),
            operation,
            generation: self.generation.get(),
            started: monotonic(),
            pull_done: None,
            commit_done: None,
            pull: PullReport::default(),
            commit: CommitReport::default(),
            state: State::default(),
            before: State::default(),
            head: BranchHead::default(),
            folder_sha: String::new(),
            remote: HashMap::new(),
            remote_names: HashMap::new(),
            remote_executable: HashSet::new(),
            local: HashMap::new(),
            unknown: HashSet::new(),
            jobs: Vec::new(),
            next_job: 0,
            active_jobs: 0,
            done_jobs: 0,
            emptied_folders: HashSet::new(),
            message: String::new(),
            title: String::new(),
            body: String::new(),
            paths: Vec::new(),
            targets: Vec::new(),
            default_branch: String::new(),
            first_committed: Vec::new(),
            branch_name: String::new(),
            attempts: 0,
            target: RepoId::default(),
            entries: Vec::new(),
            blobs: Vec::new(),
            bases: HashMap::new(),
            next_blob: 0,
            active_blobs: 0,
            new_shas: HashMap::new(),
            proposal: None,
        }));
        *self.run.borrow_mut() = Some(run.clone());
        Some(run)
    }

    pub(crate) fn finish_operation(&self) {
        self.operation.set(Operation::None);
        *self.run.borrow_mut() = None;
    }

    pub(crate) fn pull(self: &Rc<Self>, done: Callback<PullReport>) {
        let Some(run) = self.begin_run(Operation::Pull) else {
            let report = PullReport {
                refused: "busy".to_owned(),
                error: busy_error(),
                ..PullReport::default()
            };
            self.post_task(Box::new(move || done(report)));
            return;
        };
        run.borrow_mut().pull_done = Some(Box::new(move |report| done(report.clone())));
        let weak = Rc::downgrade(self);
        self.post_task(Box::new(move || {
            if let Some(core) = weak.upgrade()
                && run.borrow().generation == core.generation.get()
            {
                start_pull(&core, &run);
            }
        }));
    }
}

/// The file is gone from `run.pull`'s point of view: `report.error` stays.
fn set_pull_error(run: &RunRc, error: GitHubError) {
    run.borrow_mut().pull.error = error;
}

pub(crate) fn start_pull(core: &Rc<Core>, run: &RunRc) {
    {
        let mut r = run.borrow_mut();
        r.pull = PullReport::default();
        r.remote.clear();
        r.remote_names.clear();
        r.remote_executable.clear();
        r.local.clear();
        r.unknown.clear();
        r.jobs.clear();
        r.next_job = 0;
        r.active_jobs = 0;
        r.done_jobs = 0;
        r.emptied_folders.clear();
        r.head = BranchHead::default();
        r.folder_sha.clear();
    }
    let vault = core.vault();
    let linked = vault.is_some()
        && core.client().is_some()
        && core.store().is_some()
        && core.link.borrow().is_valid();
    if !linked {
        run.borrow_mut().pull.refused = "not-linked".to_owned();
        end_pull(core, run);
        return;
    }
    if !vault.is_some_and(|v| v.borrow().is_storage_available()) {
        run.borrow_mut().pull.refused = "vault-unavailable".to_owned();
        end_pull(core, run);
        return;
    }
    {
        let state = core.load_state();
        let mut r = run.borrow_mut();
        r.before = state.clone();
        r.state = state;
    }
    core.emit_progress("branch", 0, 0);
    pull_branch(core, run);
}

fn empty_repository(core: &Rc<Core>, run: &RunRc) {
    {
        let mut r = run.borrow_mut();
        r.pull.empty_repository = true;
        r.pull.folder_missing = true;
    }
    plan_pull(core, run, Vec::new());
}

fn pull_branch(core: &Rc<Core>, run: &RunRc) {
    let Some(client) = core.client() else {
        return;
    };
    let link = core.link();
    let etag = {
        let r = run.borrow();
        if r.state.complete && !r.state.commit.is_empty() {
            r.state.etag.clone()
        } else {
            String::new()
        }
    };
    let run = run.clone();
    client.branch(
        &link.repo,
        &link.branch,
        &etag,
        Box::new(move |error, head, not_modified| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.code == ErrorCode::EmptyRepository {
                empty_repository(&core, &run);
                return;
            }
            if error.code == ErrorCode::NotFound {
                // No such branch — or no commit at all yet (an empty repository has no branch).
                let Some(client) = core.client() else {
                    return;
                };
                let link = core.link();
                client.branch_names(
                    &link.repo,
                    "",
                    Box::new(move |list_error, names| {
                        let Some(core) = alive(&run) else {
                            return;
                        };
                        if !list_error.is_error() && names.is_empty() {
                            empty_repository(&core, &run);
                            return;
                        }
                        set_pull_error(&run, error);
                        end_pull(&core, &run);
                    }),
                );
                return;
            }
            if error.is_error() {
                set_pull_error(&run, error);
                end_pull(&core, &run);
                return;
            }
            let unchanged = {
                let r = run.borrow();
                not_modified
                    || (r.state.complete
                        && head.commit == r.state.commit
                        && !r.state.commit.is_empty())
            };
            if unchanged {
                {
                    let mut r = run.borrow_mut();
                    r.pull.up_to_date = true;
                    r.pull.commit = r.state.commit.clone();
                    if !not_modified && !head.etag.is_empty() {
                        r.state.etag = head.etag.clone();
                    }
                    r.head = BranchHead::default();
                }
                end_pull(&core, &run);
                return;
            }
            let tree = head.tree.clone();
            {
                let mut r = run.borrow_mut();
                r.pull.commit = head.commit.clone();
                r.head = head;
            }
            core.emit_progress("tree", 0, 0);
            if core.link.borrow().folder.is_empty() {
                pull_tree(&core, &run, &tree);
            } else {
                pull_folder(&core, &run);
            }
        }),
    );
}

fn pull_folder(core: &Rc<Core>, run: &RunRc) {
    // The folder's tree: its entry in the listing of the folder holding it.
    let Some(client) = core.client() else {
        return;
    };
    let link = core.link();
    let name = paths::basename(&link.folder).to_owned();
    let commit = run.borrow().head.commit.clone();
    let run = run.clone();
    client.folder(
        &link.repo,
        paths::dirname(&link.folder),
        &commit,
        Box::new(move |error, entries| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.is_error() && error.code != ErrorCode::NotFound {
                set_pull_error(&run, error);
                end_pull(&core, &run);
                return;
            }
            let folder = entries
                .iter()
                .find(|entry| entry.path == name && entry.entry_type == "tree");
            match folder {
                Some(folder) if !folder.sha.is_empty() => {
                    pull_tree(&core, &run, &folder.sha);
                }
                _ => {
                    // NotFound: no entries
                    run.borrow_mut().pull.folder_missing = true;
                    plan_pull(&core, &run, Vec::new());
                }
            }
        }),
    );
}

fn pull_tree(core: &Rc<Core>, run: &RunRc, folder_sha: &str) {
    let shortcut = {
        let mut r = run.borrow_mut();
        r.folder_sha = folder_sha.to_owned();
        let state = &r.state;
        if state.complete && !state.folder_tree.is_empty() && folder_sha == state.folder_tree {
            // The folder is as it was at the last complete pull: its files are the bookkeeping's.
            let mut entries = Vec::new();
            let mut add = |path: &String, sha: &String, mode: &str| {
                entries.push(TreeEntry {
                    path: state
                        .names
                        .get(path)
                        .cloned()
                        .unwrap_or_else(|| path.clone()),
                    mode: mode.to_owned(),
                    entry_type: "blob".to_owned(),
                    sha: sha.clone(),
                    size: -1,
                });
            };
            let mut files: Vec<(&String, &String)> = state.files.iter().collect();
            files.sort_by(|a, b| utf16_cmp(a.0, b.0));
            for (path, sha) in files {
                add(
                    path,
                    sha,
                    if state.executable.contains(path) {
                        EXECUTABLE_MODE
                    } else {
                        FILE_MODE
                    },
                );
            }
            let mut lfs: Vec<(&String, &String)> = state.lfs.iter().collect();
            lfs.sort_by(|a, b| utf16_cmp(a.0, b.0));
            for (path, sha) in lfs {
                add(path, sha, FILE_MODE);
            }
            Some(entries)
        } else {
            None
        }
    };
    if let Some(entries) = shortcut {
        plan_pull(core, run, entries);
        return;
    }
    let Some(client) = core.client() else {
        return;
    };
    let repo = core.link().repo;
    let run = run.clone();
    client.tree(
        &repo,
        folder_sha,
        true,
        Box::new(move |error, tree| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.is_error() {
                set_pull_error(&run, error);
                end_pull(&core, &run);
                return;
            }
            if tree.truncated {
                set_pull_error(
                    &run,
                    GitHubError::make(
                        ErrorCode::TooLarge,
                        "The folder has more files than GitHub lists at once",
                        0,
                    ),
                );
                end_pull(&core, &run);
                return;
            }
            plan_pull(&core, &run, tree.entries);
        }),
    );
}

fn plan_pull(core: &Rc<Core>, run: &RunRc, entries: Vec<TreeEntry>) {
    let max = core.max_file_size.get();
    {
        let mut guard = run.borrow_mut();
        let r = &mut *guard;
        let mut lower_case: HashMap<String, VaultPath> = HashMap::new();
        let mut lfs: HashMap<VaultPath, String> = HashMap::new();
        for entry in &entries {
            if entry.entry_type == "tree" {
                continue;
            }
            let path: VaultPath = nfc(&entry.path).into_owned();
            if !is_notebook_path(&path) {
                continue; // the repository's own (hidden files, .github, …): never touched
            }
            if entry.entry_type == "commit" || entry.mode == SUBMODULE_MODE {
                r.pull.skipped.push(problem(
                    &path,
                    "submodule",
                    "A submodule (another repository)",
                ));
                continue;
            }
            if entry.mode == SYMLINK_MODE {
                r.pull
                    .skipped
                    .push(problem(&path, "symlink", "A symbolic link"));
                continue;
            }
            if entry.size > max {
                r.pull
                    .skipped
                    .push(problem(&path, "too-large", format!("{} bytes", entry.size)));
                continue;
            }
            if r.remote.contains_key(&path) {
                r.pull.skipped.push(problem(
                    &path,
                    "name",
                    "Two names that are one in composed Unicode",
                ));
                continue;
            }
            let lower = to_lower(&path);
            if let Some(other) = lower_case.get(&lower) {
                r.pull
                    .skipped
                    .push(problem(&path, "case-clash", format!("Also named {other}")));
                continue;
            }
            lower_case.insert(lower, path.clone());
            if r.state.lfs.get(&path).is_some_and(|sha| *sha == entry.sha) {
                lfs.insert(path.clone(), entry.sha.clone());
                r.pull
                    .skipped
                    .push(problem(&path, "lfs", "Kept in Git LFS"));
                continue;
            }
            r.remote.insert(path.clone(), entry.sha.clone());
            if path != entry.path {
                r.remote_names.insert(path.clone(), entry.path.clone());
            }
            if entry.mode == EXECUTABLE_MODE {
                r.remote_executable.insert(path);
            }
        }
        r.state.lfs = lfs;

        if r.remote.is_empty() && r.state.lfs.is_empty() && !r.state.files.is_empty() {
            // Every file pulled before is gone from GitHub (a deleted branch, a moved folder):
            // nothing is removed here — the user decides (link the notebook again, or commit to
            // fill it).
            r.pull.refused = "remote-empty".to_owned();
            drop(guard);
            end_pull(core, run);
            return;
        }
    }
    let mut unknown = HashSet::new();
    let mut local = core.local_shas(Some(&mut unknown));
    {
        let mut guard = run.borrow_mut();
        let r = &mut *guard;
        // Remote files not yet listed by the vault cache might have appeared on disk without a
        // watcher event (e.g. during an earlier pull that reported changed-meanwhile).
        for path in sorted_paths(&r.remote, &HashMap::new()) {
            if local.contains_key(&path) || unknown.contains(&path) {
                continue;
            }
            match core.local_sha(&path) {
                Some(sha) if !sha.is_empty() => {
                    local.insert(path, sha);
                }
                Some(_) => {}
                None => {
                    unknown.insert(path);
                }
            }
        }
        r.local = local;
        r.unknown = unknown;
        for path in sorted_paths(&r.remote, &r.state.files) {
            if r.unknown.contains(&path) {
                continue; // cannot be read here: left as it is
            }
            let remote = r.remote.get(&path).cloned().unwrap_or_default();
            let base = r.state.files.get(&path).cloned().unwrap_or_default();
            let local = r.local.get(&path).cloned().unwrap_or_default();
            let job = |kind| Job {
                kind,
                path: path.clone(),
                remote: remote.clone(),
                base: base.clone(),
                local: local.clone(),
                from: String::new(),
            };
            if remote == local {
                if remote.is_empty() {
                    r.state.files.remove(&path);
                } else {
                    r.state.files.insert(path.clone(), remote.clone());
                }
                continue;
            }
            if remote.is_empty() {
                if base.is_empty() {
                    continue; // only here: a change to commit
                }
                if local == base {
                    r.jobs.push(Job {
                        remote: String::new(),
                        ..job(JobKind::Delete)
                    });
                    continue;
                }
                // Changed here, removed on GitHub: kept (a commit adds it again).
                r.state.files.remove(&path);
                r.pull.kept += 1;
                continue;
            }
            if local == base {
                r.jobs.push(job(JobKind::Download));
                continue;
            }
            if remote == base {
                continue; // changed or removed here only
            }
            if local.is_empty() {
                r.jobs.push(job(JobKind::Download)); // removed here, changed there
                continue;
            }
            r.jobs.push(job(JobKind::Merge));
        }
        // Renames on GitHub: a file removed there (unchanged here) whose content arrives under a
        // new name that is free here is moved, one to one by its blob id (several files with that
        // content: left as they are — downloaded and removed).
        let mut removed_by_sha: HashMap<String, Vec<usize>> = HashMap::new();
        let mut added_by_sha: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, job) in r.jobs.iter().enumerate() {
            if job.kind == JobKind::Delete {
                removed_by_sha.entry(job.base.clone()).or_default().push(i);
            } else if job.kind == JobKind::Download && job.base.is_empty() && job.local.is_empty() {
                added_by_sha.entry(job.remote.clone()).or_default().push(i);
            }
        }
        let mut dropped: Vec<usize> = Vec::new();
        for (sha, added) in &added_by_sha {
            let removed = removed_by_sha.get(sha).cloned().unwrap_or_default();
            if added.len() != 1 || removed.len() != 1 {
                continue;
            }
            let gone = r.jobs[removed[0]].clone();
            let new = &mut r.jobs[added[0]];
            new.kind = JobKind::Rename;
            new.from = gone.path;
            new.local = gone.local;
            dropped.push(removed[0]);
        }
        dropped.sort_unstable_by(|a, b| b.cmp(a));
        for i in dropped {
            r.jobs.remove(i);
        }
        // The names and executable bits of the files as GitHub has them now.
        r.state.names = r.remote_names.clone();
        r.state.executable = r.remote_executable.clone();
    }
    run_jobs(core, run);
}

fn run_jobs(core: &Rc<Core>, run: &RunRc) {
    let total = run.borrow().jobs.len() as i32;
    {
        let r = run.borrow();
        if r.next_job >= r.jobs.len() && r.active_jobs == 0 {
            drop(r);
            end_pull(core, run);
            return;
        }
    }
    loop {
        let (index, done_jobs) = {
            let mut r = run.borrow_mut();
            if r.active_jobs >= core.concurrency.get() || r.next_job >= r.jobs.len() {
                break;
            }
            let index = r.next_job;
            r.next_job += 1;
            r.active_jobs += 1;
            (index, r.done_jobs)
        };
        core.emit_progress("download", done_jobs, total);
        run_job(core, run, index);
    }
}

fn job_finished(core: &Rc<Core>, run: &RunRc) {
    {
        let mut r = run.borrow_mut();
        r.active_jobs -= 1;
        r.done_jobs += 1;
    }
    run_jobs(core, run);
}

/// `done` of a download that must be blob `sha`.
fn verified(sha: &str, done: crate::client::Done<Vec<u8>>) -> crate::client::Done<Vec<u8>> {
    let sha = sha.to_owned();
    Box::new(move |error, bytes| {
        if !error.is_error() && blob_sha(&bytes) != sha {
            done(
                GitHubError::make(
                    ErrorCode::Integrity,
                    &format!("The downloaded bytes are not blob {sha}"),
                    0,
                ),
                Vec::new(),
            );
            return;
        }
        done(error, bytes);
    })
}

fn fetch_content(
    core: &Rc<Core>,
    run: &RunRc,
    path: &str,
    sha: &str,
    commit: &str,
    done: crate::client::Done<Vec<u8>>,
) {
    let Some(client) = core.client() else {
        return;
    };
    let repo = core.link().repo;
    if client.has_token() || commit.is_empty() {
        client.blob(&repo, sha, verified(sha, done));
        return;
    }
    // Without a token the API allows 60 requests an hour: files of a public repository come from
    // raw.githubusercontent.com, by the commit (a branch name is cached there for minutes). A file
    // that is not that blob there (a merge base kept from an older commit) comes through the API.
    let repo_path = {
        let r = run.borrow();
        let name = r
            .state
            .names
            .get(path)
            .or_else(|| r.remote_names.get(path))
            .map_or(path, String::as_str);
        core.link.borrow().repo_path(name)
    };
    let (run, sha) = (run.clone(), sha.to_owned());
    client.raw_file(
        &repo.clone(),
        commit,
        &repo_path,
        Box::new(move |error, bytes| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.is_fatal() && error.code != ErrorCode::RateLimited {
                done(error, bytes);
                return;
            }
            if !error.is_error() && blob_sha(&bytes) == sha {
                done(GitHubError::default(), bytes); // verified: hashed once
                return;
            }
            if let Some(client) = core.client() {
                client.blob(&core.link().repo, &sha, verified(&sha, done));
            }
        }),
    );
}

fn run_job(core: &Rc<Core>, run: &RunRc, index: usize) {
    let job = run.borrow().jobs[index].clone();
    if job.kind == JobKind::Rename || job.kind == JobKind::Delete {
        let Some(vault) = core.vault() else {
            return;
        };
        if job.kind == JobKind::Rename {
            // The old file still the version GitHub moved, the new name still free here?
            let unchanged = matches!(
                core.fresh_disk_check(&job.from),
                DiskCheck::File(bytes) if blob_sha(&bytes) == job.local
            );
            let free = matches!(core.fresh_disk_check(&job.path), DiskCheck::Missing);
            let moved = unchanged
                && free
                && vault
                    .borrow_mut()
                    .rename(&job.from, &job.path, ChangeSource::Sync);
            let mut r = run.borrow_mut();
            if moved {
                core.forget_sha(&job.from);
                core.forget_sha(&job.path);
                r.state.files.remove(&job.from);
                r.state.files.insert(job.path.clone(), job.remote.clone());
                r.pull.renamed += 1;
                r.pull.written.push(job.from.clone());
                r.pull.written.push(job.path.clone());
                r.emptied_folders
                    .insert(paths::dirname(&job.from).to_owned());
            } else {
                core.forget_sha(&job.from);
                core.forget_sha(&job.path);
                // Changed or taken meanwhile: compared again by the next pull (nothing lost).
                r.pull.errors.push(problem(
                    &job.path,
                    "changed-meanwhile",
                    format!("Not moved from {}", job.from),
                ));
            }
        } else {
            // Still the version GitHub removed? (Edited a moment ago: kept, a commit adds it
            // again.)
            let unchanged = matches!(
                core.fresh_disk_check(&job.path),
                DiskCheck::File(bytes) if blob_sha(&bytes) == job.local
            );
            if !unchanged {
                core.forget_sha(&job.path);
                let mut r = run.borrow_mut();
                r.state.files.remove(&job.path);
                r.pull.kept += 1;
            } else if vault.borrow_mut().remove(&job.path, ChangeSource::Sync) {
                core.forget_sha(&job.path);
                let mut r = run.borrow_mut();
                r.state.files.remove(&job.path);
                r.pull.deleted_local += 1;
                r.pull.written.push(job.path.clone());
                r.emptied_folders
                    .insert(paths::dirname(&job.path).to_owned());
            } else {
                let message = vault.borrow().error_string().to_owned();
                run.borrow_mut()
                    .pull
                    .errors
                    .push(problem(&job.path, "write-failed", message));
            }
        }
        let run = run.clone();
        core.post_task(Box::new(move || {
            if let Some(core) = alive(&run) {
                job_finished(&core, &run);
            }
        }));
        return;
    }
    let head_commit = run.borrow().head.commit.clone();
    let run2 = run.clone();
    fetch_content(
        core,
        run,
        &job.path,
        &job.remote,
        &head_commit,
        Box::new(move |error, remote| {
            let Some(core) = alive(&run2) else {
                return;
            };
            let fetched = run2.borrow().jobs[index].clone();
            if error.is_error() {
                {
                    let mut r = run2.borrow_mut();
                    if error.is_fatal() {
                        if !r.pull.error.is_error() {
                            r.pull.error = error;
                        }
                        r.next_job = r.jobs.len(); // no more downloads
                    } else {
                        let code = if error.code == ErrorCode::Integrity {
                            "integrity"
                        } else {
                            "download-failed"
                        };
                        r.pull.errors.push(FileProblem {
                            path: fetched.path.clone(),
                            code: code.to_owned(),
                            message: error.message.clone(),
                        });
                    }
                }
                job_finished(&core, &run2);
                return;
            }
            if is_lfs_pointer(&remote) {
                {
                    let mut r = run2.borrow_mut();
                    r.state
                        .lfs
                        .insert(fetched.path.clone(), fetched.remote.clone());
                    r.state.files.remove(&fetched.path);
                    r.pull
                        .skipped
                        .push(problem(&fetched.path, "lfs", "Kept in Git LFS"));
                }
                job_finished(&core, &run2);
                return;
            }
            if fetched.kind == JobKind::Download || fetched.base.is_empty() {
                apply_download(&core, &run2, &fetched, &remote, None);
                job_finished(&core, &run2);
                return;
            }
            // Changed on both sides: the version both had, then the merge.
            let before_commit = run2.borrow().before.commit.clone();
            let run3 = run2.clone();
            fetch_content(
                &core,
                &run2,
                &fetched.path,
                &fetched.base,
                &before_commit,
                Box::new(move |base_error, base| {
                    let Some(core) = alive(&run3) else {
                        return;
                    };
                    if base_error.is_fatal() {
                        {
                            let mut r = run3.borrow_mut();
                            if !r.pull.error.is_error() {
                                r.pull.error = base_error;
                            }
                            r.next_job = r.jobs.len();
                        }
                    } else {
                        // No base to be had (removed meanwhile): both versions kept.
                        let job = run3.borrow().jobs[index].clone();
                        let base = (!base_error.is_error()).then_some(base);
                        apply_download(&core, &run3, &job, &remote, base.as_deref());
                    }
                    job_finished(&core, &run3);
                }),
            );
        }),
    );
}

fn apply_download(core: &Rc<Core>, run: &RunRc, job: &Job, remote: &[u8], base: Option<&[u8]>) {
    let Some(vault) = core.vault() else {
        return;
    };
    let error_string = || vault.borrow().error_string().to_owned();
    let add_error = |code: &str, message: String| {
        run.borrow_mut()
            .pull
            .errors
            .push(problem(&job.path, code, message));
    };
    // The file must still be what the plan saw: an edit made meanwhile is merged next time.
    let (local_bytes, current) = match core.fresh_disk_check(&job.path) {
        DiskCheck::Missing => (None, String::new()),
        DiskCheck::File(bytes) => {
            let sha = blob_sha(&bytes);
            (Some(bytes), sha)
        }
        DiskCheck::Dir => {
            core.forget_sha(&job.path);
            add_error(
                "changed-meanwhile",
                "A folder appeared here while it was downloaded".to_owned(),
            );
            return;
        }
        DiskCheck::Unreadable(reason) => {
            core.forget_sha(&job.path);
            add_error("read-failed", reason);
            return;
        }
    };
    if current == job.remote {
        core.forget_sha(&job.path);
        run.borrow_mut()
            .state
            .files
            .insert(job.path.clone(), job.remote.clone());
        return;
    }
    if current != job.local {
        core.forget_sha(&job.path);
        add_error(
            "changed-meanwhile",
            "Changed here while it was downloaded".to_owned(),
        );
        return;
    }
    let overwrite = job.kind == JobKind::Download || job.local.is_empty();
    if overwrite {
        let outcome = vault.borrow_mut().write_binary_if_unchanged(
            &job.path,
            remote,
            local_bytes.as_deref(),
            ChangeSource::Sync,
        );
        core.forget_sha(&job.path);
        if outcome == WriteOutcome::Changed {
            add_error(
                "changed-meanwhile",
                "Changed here while it was downloaded".to_owned(),
            );
            return;
        }
        if outcome == WriteOutcome::Failed {
            add_error("write-failed", error_string());
            return;
        }
        let mut r = run.borrow_mut();
        r.state.files.insert(job.path.clone(), job.remote.clone());
        r.pull.downloaded += 1;
        r.pull.written.push(job.path.clone());
        return;
    }
    // Changed on both sides.
    let Some(local_bytes) = local_bytes else {
        core.forget_sha(&job.path);
        add_error(
            "changed-meanwhile",
            "Removed here while it was downloaded".to_owned(),
        );
        return;
    };
    // The merged text with this device's text it was made from; `None`: not merged.
    let merged: Option<(String, String)> = if job.path == VAULT_DICTIONARY_PATH {
        // (Also without a version both had, and whatever the bytes: a copy beside it would be
        // nobody's dictionary.)
        let local_text = decode_utf8(&local_bytes);
        Some((merge_dictionary(base, &local_text, remote), local_text))
    } else if let Some(base) = base.filter(|_| is_sync_text_path(&job.path)) {
        let texts = (
            decode_sync_text(base),
            decode_sync_text(&local_bytes),
            decode_sync_text(remote),
        );
        match texts {
            (Some(base_text), Some(local_text), Some(remote_text)) => merge_texts(
                &job.path,
                &base_text,
                &local_text,
                &remote_text,
                core.now().ms,
            )
            .map(|merged| (merged, local_text)),
            _ => None,
        }
    } else {
        None
    };
    if let Some((merged, local_text)) = merged {
        let outcome = if merged == local_text {
            WriteOutcome::Written
        } else {
            vault.borrow_mut().replace_text_if_unchanged(
                &job.path,
                &merged,
                &local_text,
                ChangeSource::Sync,
            )
        };
        core.forget_sha(&job.path);
        if outcome == WriteOutcome::Changed {
            add_error(
                "changed-meanwhile",
                "Changed here while it was merged".to_owned(),
            );
            return;
        }
        if outcome == WriteOutcome::Failed {
            add_error("write-failed", error_string());
            return;
        }
        let mut r = run.borrow_mut();
        r.state.files.insert(job.path.clone(), job.remote.clone());
        r.pull.merged += 1;
        r.pull.written.push(job.path.clone());
        return;
    }
    // Not merged: this device's version stays, GitHub's is saved beside it (once).
    if !has_conflict_copy(core, &job.path, remote) {
        let target = conflict_copy_path(&job.path, CONFLICT_DEVICE, civil(core.now().local));
        let copy = vault
            .borrow_mut()
            .create_binary(&target, remote, ChangeSource::Sync);
        if copy.is_empty() {
            add_error("conflict-copy-failed", error_string());
            return;
        }
        run.borrow_mut().pull.conflict_copies.push(copy);
    }
    let mut r = run.borrow_mut();
    r.state.files.insert(job.path.clone(), job.remote.clone());
    r.pull.conflicts.push(job.path.clone());
}

/// GitHub's `content` of `path` is saved beside it already.
fn has_conflict_copy(core: &Rc<Core>, path: &str, content: &[u8]) -> bool {
    let mut sha: Option<String> = None; // hashed for the first copy of the same size only
    for file in core.notebook_files() {
        if file.is_dir || file.size != content.len() as i64 {
            continue;
        }
        let Some(parsed) = parse_brulion_conflict(&file.path) else {
            continue;
        };
        if parsed.original != path {
            continue;
        }
        let wanted = sha.get_or_insert_with(|| blob_sha(content)).clone();
        if core.local_sha(&file.path).is_some_and(|s| s == wanted) {
            return true;
        }
    }
    false
}

fn prune_empty_folders(core: &Rc<Core>, folders: &HashSet<String>) {
    // Git keeps no empty folders: the ones whose last file GitHub removed go too — only when
    // nothing at all is left in them on disk.
    let Some(vault) = core.vault() else {
        return;
    };
    let mut candidates: HashSet<String> = HashSet::new();
    for folder in folders {
        let mut folder = folder.clone();
        while !folder.is_empty() {
            candidates.insert(folder.clone());
            folder = paths::dirname(&folder).to_owned();
        }
    }
    let mut sorted: Vec<String> = candidates.into_iter().collect();
    sorted.sort_by(|a, b| {
        let depth = |s: &str| s.matches('/').count();
        depth(b).cmp(&depth(a)).then_with(|| utf16_cmp(a, b))
    });
    for folder in sorted {
        let stat = vault.borrow_mut().stat(&folder);
        if !stat.is_some_and(|s| s.is_dir) {
            continue;
        }
        let (fs, absolute) = {
            let v = vault.borrow();
            (v.fs(), v.absolute_path(&folder))
        };
        if !fs.read_dir(&absolute).is_ok_and(|names| names.is_empty()) {
            continue;
        }
        vault
            .borrow_mut()
            .remove_permanently(&folder, ChangeSource::Sync);
    }
}

pub(crate) fn end_pull(core: &Rc<Core>, run: &RunRc) {
    let refused_empty = run.borrow().pull.refused.is_empty();
    if refused_empty && core.store().is_some() && core.vault().is_some() {
        let (state, emptied) = {
            let mut guard = run.borrow_mut();
            let r = &mut *guard;
            let moved = !r.head.commit.is_empty();
            if moved || r.pull.empty_repository {
                r.state.commit = r.head.commit.clone();
                r.state.tree = r.head.tree.clone();
                r.state.etag = r.head.etag.clone();
                r.state.folder_tree = r.folder_sha.clone();
                r.state.folder_missing = r.pull.folder_missing;
                r.state.empty_repository = r.pull.empty_repository;
                // A pull that stopped halfway or failed for some files records the files it did,
                // but the next one compares everything again (no If-None-Match, the folder listed
                // again).
                r.state.complete = !r.pull.error.is_error() && r.pull.errors.is_empty();
                if !r.state.complete {
                    r.state.etag.clear();
                    r.state.folder_tree.clear();
                }
            }
            if !r.pull.error.is_error() {
                r.state.pulled_at = core.now().ms;
            }
            (r.state.clone(), r.emptied_folders.clone())
        };
        core.save_state(&state);
        prune_empty_folders(core, &emptied);
    }
    {
        let monotonic = core.monotonic.clone();
        let mut r = run.borrow_mut();
        r.pull.duration_ms = monotonic() - r.started;
    }
    // An open proposal's state changes when the branch moves (merged) — or on GitHub alone
    // (closed).
    let open = core.proposal();
    let (operation, failed, up_to_date) = {
        let r = run.borrow();
        (r.operation, r.pull.failed(), r.pull.up_to_date)
    };
    if operation == Operation::Pull
        && !failed
        && !up_to_date
        && let (Some(open), Some(client)) = (open.filter(Proposal::is_open), core.client())
    {
        let run = run.clone();
        let repo = core.link().repo;
        client.pull_request(
            &repo,
            open.number,
            Box::new(move |error, pr| {
                let Some(core) = alive(&run) else {
                    return;
                };
                if !error.is_error() {
                    let updated = update_proposal(&core, &open, &pr);
                    run.borrow_mut().pull.proposal = Some(updated);
                }
                report_pull(&core, &run);
            }),
        );
        return;
    }
    if operation == Operation::Pull {
        report_pull(core, run);
        return;
    }
    crate::reposync_commit::after_pull_for_commit(core, run);
}

/// `current` with the state and title of its pull request; stored when they changed.
pub(crate) fn update_proposal(core: &Rc<Core>, current: &Proposal, pr: &PullRequest) -> Proposal {
    let mut updated = current.clone();
    updated.state = if pr.merged {
        "merged".to_owned()
    } else {
        pr.state.clone()
    };
    updated.title = if pr.title.is_empty() {
        current.title.clone()
    } else {
        pr.title.clone()
    };
    if updated != *current {
        if let Some(store) = core.store() {
            store.borrow_mut().set(PROPOSAL_KEY, updated.to_json());
        }
        core.emit_state_changed();
    }
    updated
}

fn report_pull(core: &Rc<Core>, run: &RunRc) {
    core.finish_operation();
    core.emit_progress("done", 0, 0);
    let (done, report) = {
        let mut r = run.borrow_mut();
        (r.pull_done.take(), r.pull.clone())
    };
    if let Some(done) = done {
        done(&report);
    }
}

/// The public face of the module: pulls, commits and proposes the notebook's changes.
pub struct RepoSync {
    pub(crate) core: Rc<Core>,
}

impl std::fmt::Debug for RepoSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RepoSync")
            .field("operation", &self.core.operation.get())
            .finish_non_exhaustive()
    }
}

impl RepoSync {
    /// None of the arguments is owned (a dependency gone during an operation ends it silently).
    pub fn new(
        vault: &Rc<RefCell<Vault>>,
        client: &Rc<dyn RepoHost>,
        store: &Rc<RefCell<LocalStore>>,
        env: RepoSyncEnv,
    ) -> Self {
        RepoSync {
            core: Rc::new(Core {
                vault: Rc::downgrade(vault),
                client: Rc::downgrade(client),
                store: Rc::downgrade(store),
                post: env.post,
                post_after: env.post_after,
                clock: RefCell::new(env.clock),
                monotonic: env.monotonic,
                link: RefCell::new(RepoLink::default()),
                max_file_size: Cell::new(DEFAULT_MAX_FILE_SIZE),
                concurrency: Cell::new(4),
                fork_wait_ms: Cell::new(2000),
                fork_attempts: Cell::new(30),
                operation: Cell::new(Operation::None),
                generation: Cell::new(0),
                run: RefCell::new(None),
                shas: RefCell::new(HashMap::new()),
                progress: RefCell::new(Vec::new()),
                state_changed: RefCell::new(Vec::new()),
            }),
        }
    }

    /// The link. Another one than the bookkeeping's forgets it: the next pull is a first one
    /// (nothing is removed here; files that differ keep this device's version and get a copy).
    pub fn set_link(&self, link: &RepoLink) {
        *self.core.link.borrow_mut() = link.clone();
        let Some(store) = self.core.store() else {
            return;
        };
        if !link.is_valid() {
            return;
        }
        let stored = RepoLink::from_json(&store.borrow().get(LINK_KEY));
        if stored == *link {
            return;
        }
        // Another repository, branch or folder: the bookkeeping of the old one means nothing
        // there.
        self.core.reset_state();
        store.borrow_mut().set(LINK_KEY, link.to_json());
    }

    pub fn link(&self) -> RepoLink {
        self.core.link()
    }

    /// The clock of conflict copy names, proposal branches and times.
    pub fn set_clock(&self, clock: Rc<dyn Fn() -> SyncTime>) {
        *self.core.clock.borrow_mut() = clock;
    }

    pub fn now(&self) -> SyncTime {
        self.core.now()
    }

    pub fn set_max_file_size(&self, bytes: i64) {
        self.core.max_file_size.set(bytes);
    }

    /// Downloads and uploads in flight (default 4).
    pub fn set_concurrency(&self, count: i32) {
        self.core.concurrency.set(count.max(1));
    }

    /// Wait between checks of a fork that is not ready yet (default 2000 ms; tests) and how many.
    pub fn set_fork_wait(&self, ms: i32, attempts: i32) {
        self.core.fork_wait_ms.set(ms.max(0));
        self.core.fork_attempts.set(attempts.max(1));
    }

    pub fn running(&self) -> Operation {
        self.core.operation.get()
    }

    pub fn busy(&self) -> bool {
        self.core.busy()
    }

    /// "branch", "tree", "download" (done / total files), "upload", "commit", "fork",
    /// "proposal", "done".
    pub fn on_progress(&self, listener: ProgressFn) {
        self.core.progress.borrow_mut().push(Rc::from(listener));
    }

    /// The bookkeeping changed (head, files, proposal, repository).
    pub fn on_state_changed(&self, listener: Box<dyn Fn()>) {
        self.core
            .state_changed
            .borrow_mut()
            .push(Rc::from(listener));
    }

    /// The vault's changes, as `Vault::changed` reports them: the cached ids of those files go.
    pub fn on_vault_changed(&self, changes: &[VaultChange]) {
        self.core.on_vault_changed(changes);
    }

    pub fn pull(&self, done: Callback<PullReport>) {
        self.core.pull(done);
    }

    /// Commit `paths` (empty: every change) with `message` to the linked branch.
    pub fn commit(&self, message: &str, paths: &[String], done: Callback<CommitReport>) {
        crate::reposync_commit::commit(&self.core, message, paths, done);
    }

    /// Propose `paths` (empty: every change) as a pull request titled `title` (`body`: its text).
    pub fn propose(&self, title: &str, body: &str, paths: &[String], done: Callback<CommitReport>) {
        crate::reposync_commit::propose(&self.core, title, body, paths, done);
    }

    /// Ask GitHub for the proposal's state (open, merged, closed).
    pub fn refresh_proposal(&self, done: Box<dyn FnOnce(GitHubError, Option<Proposal>)>) {
        let core = &self.core;
        let current = core.proposal();
        let was_busy = core.busy();
        let client = core.client();
        let (Some(current), Some(client), false) = (current.clone(), client, was_busy) else {
            core.post_task(Box::new(move || {
                done(
                    if was_busy {
                        busy_error()
                    } else {
                        GitHubError::default()
                    },
                    current,
                );
            }));
            return;
        };
        let Some(run) = core.begin_run(Operation::Refresh) else {
            return;
        };
        let repo = core.link().repo;
        client.pull_request(
            &repo,
            current.number,
            Box::new(move |error, pr| {
                let Some(core) = alive(&run) else {
                    return;
                };
                let updated = if error.is_error() {
                    current
                } else {
                    update_proposal(&core, &current, &pr)
                };
                core.finish_operation();
                done(error, Some(updated));
            }),
        );
    }

    /// Stop the running operation: what is written stays, its callback reports Cancelled.
    pub fn cancel(&self) {
        if let Some(client) = self.core.client()
            && self.core.busy()
        {
            client.cancel();
        }
    }

    /// A note's versions in the repository: the commits of the linked branch that changed it
    /// (`RepoHost::commits`, newest first, `limit` at most). Not an operation: runs beside one.
    pub fn history(&self, path: &str, limit: i32, done: crate::client::Done<Vec<FileCommit>>) {
        let link = self.core.link();
        let Some(client) = self.core.client().filter(|_| link.is_valid()) else {
            done(
                GitHubError::make(ErrorCode::NotFound, "No repository is linked", 0),
                Vec::new(),
            );
            return;
        };
        client.commits(&link.repo, &link.branch, &link.repo_path(path), limit, done);
    }

    /// The note's bytes at `commit` (its folder listed at that commit, then its blob — as the
    /// tree names it); NotFound when the commit has no such file.
    pub fn version_at(&self, path: &str, commit: &str, done: crate::client::Done<Vec<u8>>) {
        let link = self.core.link();
        let Some(client) = self
            .core
            .client()
            .filter(|_| link.is_valid() && is_sha(commit))
        else {
            done(
                GitHubError::make(ErrorCode::Validation, "Not a commit of the repository", 0),
                Vec::new(),
            );
            return;
        };
        let in_repo = link.repo_path(path);
        let folder = paths::dirname(&in_repo).to_owned();
        let name = paths::basename(&in_repo).to_owned();
        let weak = Rc::downgrade(&client);
        let repo = link.repo.clone();
        client.folder(
            &repo.clone(),
            &folder,
            commit,
            Box::new(move |error, entries| {
                let Some(client) = weak.upgrade() else {
                    done(error, Vec::new());
                    return;
                };
                if error.is_error() {
                    done(error, Vec::new());
                    return;
                }
                match entries
                    .iter()
                    .find(|e| e.path == name)
                    .filter(|e| e.entry_type == "blob")
                {
                    Some(entry) => client.blob(&repo, &entry.sha, done),
                    None => done(
                        GitHubError::make(ErrorCode::NotFound, "Not in that version", 404),
                        Vec::new(),
                    ),
                }
            }),
        );
    }

    /// The notebook files that differ from the version last pulled or committed, sorted by path
    /// (files hashed only when their size or time changed); conflict copies made here are left
    /// out.
    pub fn local_changes(&self) -> Vec<LocalChange> {
        self.core.local_changes()
    }

    /// A commit was pulled or made at least once.
    pub fn has_pulled(&self) -> bool {
        !self.core.head_commit().is_empty()
    }

    pub fn head_commit(&self) -> String {
        self.core.head_commit()
    }

    /// When the last pull ended, ms since epoch (0: never).
    pub fn last_pull_ms(&self) -> i64 {
        self.core.store().map_or(0, |s| {
            s.borrow().get(STATE_KEY).get("pulledAt").to_integer()
        })
    }

    /// The proposal (also a closed or merged one, until forgotten or replaced).
    pub fn proposal(&self) -> Option<Proposal> {
        self.core.proposal()
    }

    /// Forget the proposal (the next proposal starts a new pull request).
    pub fn forget_proposal(&self) {
        let Some(store) = self.core.store() else {
            return;
        };
        let removed = store.borrow_mut().remove(PROPOSAL_KEY);
        if removed {
            self.core.emit_state_changed();
        }
    }

    /// The repository as last asked for (permissions: may the token push?).
    pub fn repository(&self) -> Option<Repository> {
        self.core.repository()
    }

    /// Forget all bookkeeping.
    pub fn reset_state(&self) {
        self.core.reset_state();
    }

    /// The store keys.
    pub fn link_key() -> &'static str {
        LINK_KEY
    }

    pub fn state_key() -> &'static str {
        STATE_KEY
    }

    pub fn files_key() -> &'static str {
        FILES_KEY
    }

    pub fn proposal_key() -> &'static str {
        PROPOSAL_KEY
    }

    pub fn repository_key() -> &'static str {
        REPOSITORY_KEY
    }
}
