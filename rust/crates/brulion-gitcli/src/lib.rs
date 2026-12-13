//! git and the GitHub CLI for the "Code" mode (docs/CODE-GIT.md) — the port of the pure half of
//! the C++ core module `gitcli` (`src/core/gitcli/gitcli.h`): the parsers of git's
//! machine-readable output, unit-tested without git —
//!
//! * [`parse_status`] — `git status --porcelain=v2 --branch -z`: the branch (name, upstream,
//!   ahead / behind, detached, no commit yet) and the entries (ordinary, renamed, copied,
//!   unmerged, untracked, ignored), staged (X) and unstaged (Y) state apart;
//! * [`parse_numstat`], [`parse_diff`] — `git diff --numstat -z` / `--raw -z` (diff-tree too);
//! * [`parse_worktrees`] — `git worktree list --porcelain [-z]`;
//! * [`parse_branches`] — `git branch --format=<branch_format()>`, and [`picker_branches`];
//! * [`parse_pull_request_url`] — the URL `gh pr create` prints (also in its "already exists"
//!   error);
//! * [`parse_log`], [`parse_stashes`], [`parse_remotes`], [`parse_remote_url`], [`fork_target`],
//!   [`parse_pull_request_view`] — history, stashes, remotes, the fork a pull request comes
//!   from, gh's JSON;
//! * [`parse_patch`], [`hunks_touching`], [`patch_of`], [`lines_only`],
//!   [`has_conflict_markers`] — one file's unified diff, the hunks that change some lines, a
//!   patch of some of them, git's conflict markers;
//! * [`parse_clone_source`], [`clone_url_for_protocol`], [`without_url_credentials`],
//!   [`parse_clone_progress`], [`is_authentication_failure`], [`parse_repository_list`] — what the
//!   user typed to clone ("owner/name", an address, a web page), ssh ↔ https, `git clone
//!   --progress`'s stages, `gh repo list`'s JSON;
//!
//! and the small rules the client and the app share ([`is_valid_branch_name`],
//! [`is_valid_checkpoint_id`], [`is_safe_relative_path`], [`is_safe_revision`],
//! [`is_valid_repository_name`], [`looks_binary`], [`subject_of`]). Malformed input never panics
//! a parser: a record that does not read is skipped, a truncated one at the end dropped. Paths
//! are git's bytes read as UTF-8 (with -z git never quotes them: spaces, newlines and any letters
//! come through as they are).
//!
//! The C++ `Client` (git and gh run through `QProcess`, checkpoints) is not ported yet.
//!
//! # Where it matches Qt on purpose
//!
//! The differential test `tests/qt_oracle.rs` gives 5049 inputs (the C++ tests' and mutations of
//! them, garbage included) to every parser here and to the C++ module: the answers are the same.
//!
//! * Bytes become text as `QString::fromUtf8()` makes it: invalid sequences as U+FFFD, a
//!   leading byte order mark dropped.
//! * Numbers are read as `QByteArrayView::toInt()`/`toLongLong()`/`toUInt(8)` read them: ASCII
//!   white space around, an optional sign, the range of the type (`+3` and ` 3 ` are 3).
//! * Lengths (the 250 of a branch name or revision, the 200 of a checkpoint id, the 100 of a
//!   repository name, the 255 of a folder name) and cuts (`left(80)`, `left(300)`) count UTF-16
//!   code units, as `QString` does.
//! * The patterns were PCRE2's without Unicode properties: `\s` is ASCII white space; case-
//!   insensitive comparisons and patterns fold case as Qt does (simple case folding: `httpſ://`
//!   starts with `https://`).
//! * `QUrl::fromPercentEncoding()` decodes `%` and any two characters (a character that is no
//!   hex digit counts as -1); `QUrl::toPercentEncoding(…, "-._~")` writes upper-case escapes.
//! * `QJsonDocument` is read by `brulion-qtjson`; `QJsonValue::toInt()` takes an integral number
//!   in range only.
//!
//! These Qt behaviours are the shared crates' (`brulion-qt`: `fromUtf8`, the number readers,
//! case-insensitive comparisons, percent-encoding, `QDir::cleanPath`, `parseIp4`; `brulion-util`:
//! `toLower`, UTF-16 lengths): this crate keeps no copy of its own.
//!
//! # Differences
//!
//! * Messages for the user (a clone source's `error`) are the C++'s English source text; the
//!   app's translator gives them in Polish and German, so the bridge passes them through `tr()`.
//! * Local clone sources follow `QDir` and `QUrl::toLocalFile()` on Linux and Android: an
//!   absolute path starts with '/' or ':' (a Qt resource; a Windows drive letter is no absolute
//!   path here). A file: URL's host is read as QUrl reads a name or an IPv4 address; an IPv6 or
//!   IPvFuture host in brackets is kept as written and a name beyond ASCII only lower-cased,
//!   where QUrl would normalise the address and run IDNA (no such host is in the differential
//!   corpus).
//! * A hunk header's numbers near `i32::MAX` wrap as the C++ `int`s do in practice (overflow is
//!   undefined behaviour there), never panic.

#![forbid(unsafe_code)]

mod clone;
mod history;
mod parse;
mod patch;

pub use clone::{
    clone_stage_name, clone_url_for_protocol, is_authentication_failure, parse_clone_progress,
    parse_clone_source, parse_repository_list, repository_list_fields, without_url_credentials,
};
pub use history::{
    fork_target, is_valid_repository_name, log_format, parse_log, parse_pull_request_view,
    parse_remote_url, parse_remotes, parse_stashes, stash_format,
};
pub use parse::{
    branch_format, change_letter, change_name, change_of, change_of_raw_status,
    is_safe_relative_path, is_safe_revision, is_valid_branch_name, is_valid_checkpoint_id,
    looks_binary, parse_branches, parse_diff, parse_numstat, parse_pull_request_url, parse_status,
    parse_worktrees, picker_branches, subject_of,
};
pub use patch::{
    has_conflict_markers, hunks_touching, lines_only, parse_patch, parse_patch_preview, patch_of,
};

// ---- git status --------------------------------------------------------------------------------

/// What kind of entry of `git status --porcelain=v2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EntryKind {
    /// "1": changed in the index or the work tree.
    #[default]
    Ordinary,
    /// "2" with R: `old_path` → `path`.
    Renamed,
    /// "2" with C: a copy of `old_path`.
    Copied,
    /// "u": a conflict of a merge, rebase, cherry-pick …
    Unmerged,
    /// "?".
    Untracked,
    /// "!" (only with --ignored).
    Ignored,
}

/// One entry of `git status --porcelain=v2`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusEntry {
    pub kind: EntryKind,
    /// X: the index against HEAD — '.' unchanged, 'M' modified, 'T' type changed, 'A' added,
    /// 'D' deleted, 'R' renamed, 'C' copied, 'U' unmerged. '?' / '!' for untracked / ignored.
    pub staged: char,
    /// Y: the work tree against the index, the same letters.
    pub unstaged: char,
    pub path: String,
    /// Renamed / Copied: the path it came from.
    pub old_path: String,
    /// Renamed / Copied: git's similarity, 0–100.
    pub score: u32,
    /// A submodule ("S…" instead of "N...").
    pub submodule: bool,
    /// The octal file modes in HEAD, the index and the work tree (0: none; of an unmerged entry:
    /// stage 1 for HEAD, stage 2 for the index).
    pub head_mode: u32,
    pub index_mode: u32,
    pub worktree_mode: u32,
}

impl Default for StatusEntry {
    fn default() -> Self {
        Self {
            kind: EntryKind::Ordinary,
            staged: '.',
            unstaged: '.',
            path: String::new(),
            old_path: String::new(),
            score: 0,
            submodule: false,
            head_mode: 0,
            index_mode: 0,
            worktree_mode: 0,
        }
    }
}

/// The `# branch.*` headers.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BranchStatus {
    /// HEAD's commit; "" before the first commit (`initial`).
    pub oid: String,
    /// The branch checked out; "" when `detached` (or unknown).
    pub head: String,
    pub detached: bool,
    /// No commit yet (`# branch.oid (initial)`): a new repository, an orphan branch.
    pub initial: bool,
    /// The upstream ("origin/main"); "" none.
    pub upstream: String,
    /// Commits ahead of / behind the upstream (`# branch.ab`; 0 without one).
    pub ahead: u32,
    pub behind: u32,
    /// `# branch.ab` came: the upstream exists. An upstream named without it is gone (deleted on
    /// the remote and pruned).
    pub ahead_behind_known: bool,
}

impl BranchStatus {
    pub fn upstream_gone(&self) -> bool {
        !self.upstream.is_empty() && !self.ahead_behind_known
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Status {
    pub branch: BranchStatus,
    pub entries: Vec<StatusEntry>,
    /// `# stash <n>` (with --show-stash), else 0.
    pub stash_count: u32,
    /// Records that did not read (garbage, a truncated record): skipped.
    pub skipped: usize,
}

/// What the UI says of a change, one word for every entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
    Ignored,
}

// ---- git diff --numstat / --raw ----------------------------------------------------------------

/// One file of `git diff --numstat -z`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct NumstatEntry {
    pub path: String,
    /// A rename or copy (with -M / -C): the path it came from.
    pub old_path: String,
    pub additions: u32,
    pub deletions: u32,
    /// "-\t-": git counts no lines of a binary file.
    pub binary: bool,
}

/// One file of `git diff --raw -z` / `git diff-tree -r -z`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawEntry {
    pub old_mode: u32,
    pub new_mode: u32,
    pub old_oid: String,
    pub new_oid: String,
    /// A C D M R T U X.
    pub status: char,
    /// R / C: the similarity, 0–100.
    pub score: u32,
    pub path: String,
    /// R / C: where it came from.
    pub old_path: String,
}

impl Default for RawEntry {
    fn default() -> Self {
        Self {
            old_mode: 0,
            new_mode: 0,
            old_oid: String::new(),
            new_oid: String::new(),
            status: 'M',
            score: 0,
            path: String::new(),
            old_path: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DiffRecords {
    pub raw: Vec<RawEntry>,
    pub numstat: Vec<NumstatEntry>,
}

/// The octal mode of a submodule's entry (a "gitlink").
pub const GITLINK_MODE: u32 = 0o160000;
pub const SYMLINK_MODE: u32 = 0o120000;

// ---- git worktree list -------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Worktree {
    pub path: String,
    /// Its HEAD commit ("" for a bare repository).
    pub head: String,
    /// The branch checked out, short ("main"); "" when detached or bare.
    pub branch: String,
    pub bare: bool,
    pub detached: bool,
    pub locked: bool,
    pub lock_reason: String,
    pub prunable: bool,
    pub prunable_reason: String,
}

// ---- git branch --------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Branch {
    /// "main", or a remote-tracking branch as "origin/main".
    pub name: String,
    /// "refs/heads/main" / "refs/remotes/origin/main".
    pub ref_name: String,
    pub oid: String,
    /// Its upstream ("origin/main"); "" none.
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    pub upstream_gone: bool,
    /// The branch checked out in this worktree.
    pub current: bool,
    pub remote: bool,
    /// The worktree that has it checked out ("" none).
    pub worktree_path: String,
}

/// A branch as a picker offers it (a new worktree's base, a branch to switch to).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PickedBranch {
    pub branch: Branch,
    /// The repository's default branch.
    pub is_default: bool,
}

// ---- git log / stash ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Commit {
    pub oid: String,
    /// Its parents' ids (none: a root commit; two or more: a merge).
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    /// When it was written (the author's time), seconds since 1970.
    pub author_time: i64,
    /// The message's first line.
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Stash {
    /// n of stash@{n} (0 the newest) — when it was listed: another stash pushed meanwhile moves
    /// it.
    pub index: u32,
    /// The stash's commit (what apply takes; drop finds its index again by it).
    pub oid: String,
    /// When it was made, seconds since 1970.
    pub time: i64,
    /// Its message ("On main: before the turn", "WIP on main: 1a2b3c4 subject").
    pub message: String,
    /// The branch it was made on ("" when the message does not say).
    pub branch: String,
}

// ---- Remotes -----------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Remote {
    pub name: String,
    pub fetch_url: String,
    pub push_url: String,
}

/// A repository on a host, read from a remote's URL.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RepoSlug {
    pub host: String,
    pub owner: String,
    pub name: String,
}

impl RepoSlug {
    pub fn is_valid(&self) -> bool {
        !self.host.is_empty() && !self.owner.is_empty() && !self.name.is_empty()
    }

    /// "owner/name".
    pub fn path(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// Where `gh pr create` opens a pull request from a fork: `repo` the repository to open it in
/// ("owner/name", `--repo`) and `head` the branch as "owner:branch" (`--head`); both "" when the
/// branch is pushed to the repository gh targets anyway.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ForkTarget {
    pub repo: String,
    pub head: String,
}

// ---- gh ----------------------------------------------------------------------------------------

/// A pull request as `gh pr view --json number,url,state,isDraft,title,baseRefName` gives it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PullRequestInfo {
    pub number: i32,
    pub url: String,
    /// "open" | "draft" | "merged" | "closed" (a draft is open).
    pub state: String,
    pub title: String,
    pub base_ref_name: String,
}

impl PullRequestInfo {
    pub fn is_valid(&self) -> bool {
        self.number > 0 && !self.url.is_empty()
    }
}

// ---- Cloning -----------------------------------------------------------------------------------

/// What the user typed to clone a repository, read ([`parse_clone_source`]).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CloneSource {
    /// What `git clone` is given ("" when the text names nothing to clone: `error` says why).
    pub url: String,
    /// The repository's host ("github.com"; "" for one on this computer) and its path there
    /// ("owner/name"; GitLab's subgroups "group/sub/name").
    pub host: String,
    pub path: String,
    /// The folder a clone gets by default: the repository's name, safe as a folder name.
    pub name: String,
    /// "owner/name" was typed: the address was made up (https on github.com), so a clone that
    /// cannot sign in tries ssh.
    pub shorthand: bool,
    /// A repository on this computer (an absolute path or a file: URL).
    pub local: bool,
    /// Why `url` is empty ("" when it is not, or nothing was typed).
    pub error: String,
}

impl CloneSource {
    pub fn is_valid(&self) -> bool {
        !self.url.is_empty()
    }

    /// For the user: "owner/name" on github.com, "host/path" elsewhere, the folder of a local
    /// one.
    pub fn display_name(&self) -> String {
        if self.local {
            self.url.clone()
        } else if self.host == "github.com" {
            self.path.clone()
        } else {
            format!("{}/{}", self.host, self.path)
        }
    }
}

/// What `git clone --progress` is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CloneStage {
    /// Nothing said yet.
    #[default]
    Connecting,
    /// The remote enumerates, counts and compresses its objects.
    Counting,
    /// "Receiving objects".
    Receiving,
    /// "Resolving deltas".
    Resolving,
    /// "Updating files": the work tree is written.
    Checkout,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CloneProgress {
    pub stage: CloneStage,
    /// 0–100, `None` not said.
    pub percent: Option<u32>,
    /// What git adds after the counts: "12.40 MiB | 3.10 MiB/s" ("" none).
    pub detail: String,
}

/// A repository as `gh repo list --json <repository_list_fields()>` gives it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HostedRepository {
    pub name_with_owner: String,
    pub description: String,
    pub url: String,
    pub ssh_url: String,
    pub is_private: bool,
    pub is_fork: bool,
    pub is_archived: bool,
    /// ISO 8601 ("2026-11-26T12:00:00Z"; "" not said).
    pub updated_at: String,
}

// ---- Patches -----------------------------------------------------------------------------------

/// One hunk of a unified diff.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Hunk {
    pub old_start: i32,
    pub old_lines: i32,
    pub new_start: i32,
    pub new_lines: i32,
    /// What follows the second "@@" (a function's name; empty none), as git wrote it.
    pub section: Vec<u8>,
    /// Its lines as written: ' ' / '-' / '+' and the text, or "\ No newline at end of file" —
    /// without the '\n' (a '\r' of a CRLF file stays: it is the line's).
    pub lines: Vec<Vec<u8>>,
    /// The lines it changes, counted on each side (first, last; 0, 0 when none there): a
    /// deletion is at the old side's lines it deletes and at the new side's line it comes before
    /// (and the other way round), so a range of either side's lines finds the hunks that change
    /// them.
    pub old_first: i32,
    pub old_last: i32,
    pub new_first: i32,
    pub new_last: i32,
}

/// One file's unified diff (`git diff -- <path>`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FilePatch {
    /// The lines before the first hunk (diff --git, index, ---, +++ …), each ending with '\n'.
    pub header: Vec<u8>,
    pub hunks: Vec<Hunk>,
    /// "Binary files … differ" / a GIT binary patch: no hunks to take.
    pub binary: bool,
}
