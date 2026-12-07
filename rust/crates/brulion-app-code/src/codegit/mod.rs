//! The changes panel's controller and rules — the port of `CodeGit`
//! (`src/app/gitpanel/codegit.{h,cpp}`, docs/CODE-GIT.md "The panel"): both the pure rules
//! (rows of `changes` / `turnChanges` and `branchList`, turns of a thread's checkpoints,
//! [`branch_name_for`], [`when_text`], [`PanelState`]'s `primary_action`, `unavailable_reason`,
//! `commit_mode_for`) and the full asynchronous state machine ([`CodeGit`]: coalesced refreshes,
//! FIFO action queue, diff / patch / AI pull-request questions, comparisons, branches, worktrees,
//! checkpoints, files/hunks/lines, merges/rebases, stashes, watcher/timer events).

mod controller;

pub use controller::{
    AiQuestion, CodeGit, CodeGitCommit, CodeGitCommitFiles, CodeGitEvent, CommitRow, DEBOUNCE_MS,
    MAX_PATCH_CHARS, MAX_PULL_REQUEST_WAIT_MS, StashRow, WorktreeRow,
};

use brulion_gitcli::{
    Branch, Change as GitChange, EntryKind, NumstatEntry, StatusEntry, change_letter, change_name,
    change_of, is_valid_branch_name, is_valid_checkpoint_id, subject_of,
};
use brulion_tr::tr;
use brulion_util::unicode::{is_letter_or_number, to_lower};
use std::collections::HashMap;

use crate::diffrows::Change as ChangeRow;

/// The rows of `changes` at most.
pub const MAX_ROWS: usize = 2000;

/// One changed file, as the changes panel lists it (`gitcli::FileChange`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    /// A rename or copy: where it came from.
    pub old_path: String,
    pub change: GitChange,
    /// Something of it is staged (the index differs from HEAD).
    pub staged: bool,
    /// The work tree differs from the index (always for untracked files).
    pub unstaged: bool,
    /// Lines added / deleted against HEAD (or the checkpoint); -1 unknown.
    pub additions: i32,
    pub deletions: i32,
    pub binary: bool,
    /// Octal mode before / after (0 unknown or none).
    pub old_mode: u32,
    pub new_mode: u32,
}

/// The change one `git status` entry says.
pub fn file_change_of(e: &StatusEntry) -> FileChange {
    let untracked = e.kind == EntryKind::Untracked;
    FileChange {
        path: e.path.clone(),
        old_path: e.old_path.clone(),
        change: change_of(e),
        staged: !untracked && e.staged != '.',
        unstaged: untracked || e.unstaged != '.',
        additions: -1,
        deletions: -1,
        binary: false,
        old_mode: e.head_mode,
        new_mode: if untracked { 0 } else { e.worktree_mode },
    }
}

/// The lines added and deleted of `numstat` put on the changes (a rename found by its old path
/// too).
pub fn apply_numstat(changes: &mut [FileChange], numstat: &[NumstatEntry]) {
    let by_path: HashMap<&str, &NumstatEntry> =
        numstat.iter().map(|n| (n.path.as_str(), n)).collect();
    for c in changes {
        let mut n = by_path.get(c.path.as_str()).copied();
        if n.is_none() && c.change == GitChange::Renamed {
            n = by_path.get(c.old_path.as_str()).copied();
        }
        let Some(n) = n else {
            continue;
        };
        c.binary = n.binary;
        c.additions = if n.binary { -1 } else { n.additions as i32 };
        c.deletions = if n.binary { -1 } else { n.deletions as i32 };
    }
}

/// One row of `changes` / `turnChanges` (the keys the panel's delegates require).
pub fn change_row(c: &FileChange) -> ChangeRow {
    // (An untracked folder — a repository inside — comes as "dir/".)
    let bare = c.path.trim_end_matches('/');
    let slash = bare.rfind('/');
    ChangeRow {
        path: c.path.clone(),
        old_path: c.old_path.clone(),
        status: change_name(c.change).to_string(),
        letter: change_letter(c.change).to_string(),
        staged: c.staged,
        unstaged: c.unstaged,
        additions: c.additions,
        deletions: c.deletions,
        binary: c.binary,
        name: slash.map_or(bare, |i| &bare[i + 1..]).to_string(),
        dir: slash.map_or("", |i| &bare[..i]).to_string(),
    }
}

/// The rows of the changes, at most [`MAX_ROWS`].
pub fn change_rows(changes: &[FileChange]) -> Vec<ChangeRow> {
    changes.iter().take(MAX_ROWS).map(change_row).collect()
}

/// The row of `rows` (changes, compare changes) for `path`.
pub fn row_of<'a>(rows: &'a [ChangeRow], path: &str) -> Option<&'a ChangeRow> {
    rows.iter().find(|r| r.path == path)
}

/// One row of `branchList`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchRow {
    pub name: String,
    pub remote: bool,
    pub current: bool,
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    /// The upstream is gone.
    pub gone: bool,
    pub worktree_path: String,
}

pub fn branch_row(b: &Branch) -> BranchRow {
    BranchRow {
        name: b.name.clone(),
        remote: b.remote,
        current: b.current,
        upstream: b.upstream.clone(),
        ahead: b.ahead,
        behind: b.behind,
        gone: b.upstream_gone,
        worktree_path: b.worktree_path.clone(),
    }
}

/// "just now", "5 minutes ago" … for a time in seconds since 1970 ("" for none); older than
/// thirty days: `date_text(time)` (the locale's short date, the host's).
pub fn when_text(now: i64, time: i64, date_text: &dyn Fn(i64) -> String) -> String {
    let ago = now - time;
    if time <= 0 {
        return String::new();
    }
    let counted = |text: String, n: i64| text.replace("%n", &n.to_string());
    if ago < 60 {
        return tr!("brulion::gitpanel::CodeGit", "just now");
    }
    if ago < 3600 {
        return counted(
            tr!("brulion::gitpanel::CodeGit", "%n minute(s) ago"),
            ago / 60,
        );
    }
    if ago < 86400 {
        return counted(
            tr!("brulion::gitpanel::CodeGit", "%n hour(s) ago"),
            ago / 3600,
        );
    }
    if ago < 30 * 86400 {
        return counted(
            tr!("brulion::gitpanel::CodeGit", "%n day(s) ago"),
            ago / 86400,
        );
    }
    date_text(time)
}

/// A branch name made of a commit message's first line ("fix-the-sync-conflict"; "" none): the
/// subject's words, lower case, joined with '-'; letters of any language kept.
pub fn branch_name_for(message: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    let mut length = 0usize;
    for c in to_lower(&subject_of(message)).chars() {
        if is_letter_or_number(c) {
            if dash && !out.is_empty() {
                out.push('-');
                length += 1;
            }
            out.push(c);
            length += c.len_utf16();
            dash = false;
        } else {
            dash = true;
        }
        if length >= 48 {
            break;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if is_valid_branch_name(&out) {
        out
    } else {
        String::new()
    }
}

/// One checkpoint of a thread (`WorkspaceChats.checkpoints()`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checkpoint {
    pub id: String,
    /// The number of the message the turn answers (0: none).
    pub message: i32,
    /// Where the turn ended (a checkpoint id; "" not known).
    pub end: String,
    pub at: String,
}

/// One turn of a thread, for the turn picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnRow {
    pub index: usize,
    pub id: String,
    pub number: i32,
    /// "Turn 3".
    pub label: String,
    pub at: String,
    pub latest: bool,
    /// The turn's checkpoint's ref.
    pub base: String,
    /// The next one's ("" for the latest: the work tree), so a comparison of the two shows what
    /// that turn alone changed.
    pub target: String,
}

/// `refs/brulion/checkpoints/<id>`.
pub fn checkpoint_ref(id: &str) -> String {
    format!("refs/brulion/checkpoints/{id}")
}

/// The turns of a thread's checkpoints (oldest first), the newest first.
pub fn turn_rows(checkpoints: &[Checkpoint]) -> Vec<TurnRow> {
    let mut out = Vec::new();
    for (i, c) in checkpoints.iter().enumerate().rev() {
        if !is_valid_checkpoint_id(&c.id) {
            continue;
        }
        let number = if c.message > 0 {
            c.message
        } else {
            i as i32 + 1
        };
        // (Where it ended, else the next turn's start, else — the latest — the working tree.)
        let next = if is_valid_checkpoint_id(&c.end) {
            c.end.clone()
        } else if i + 1 < checkpoints.len() {
            checkpoints[i + 1].id.clone()
        } else {
            String::new()
        };
        out.push(TurnRow {
            index: i,
            id: c.id.clone(),
            number,
            label: tr!("brulion::gitpanel::CodeGit", "Turn %1", number),
            at: c.at.clone(),
            latest: i + 1 == checkpoints.len(),
            base: checkpoint_ref(&c.id),
            target: if next.is_empty() {
                String::new()
            } else {
                checkpoint_ref(&next)
            },
        });
    }
    out
}

/// A pull request of the branch (`pullRequest`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PullRequestState {
    pub number: i32,
    pub url: String,
    /// "open" | "draft" | "merged" | "closed"; "" none or unknown.
    pub state: String,
    pub title: String,
    pub base_ref_name: String,
}

/// What the panel knows of its repository, as far as its rules read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelState {
    /// The first refresh of this folder is done.
    pub loaded: bool,
    /// A folder is set.
    pub has_folder: bool,
    /// The folder is a folder that exists.
    pub folder_is_dir: bool,
    pub is_repo: bool,
    pub git_available: bool,
    pub gh_available: bool,
    /// An action runs or waits.
    pub busy: bool,
    /// "merge" | "rebase" | "cherryPick" | "revert" | "apply" | "".
    pub operation: String,
    pub change_count: usize,
    pub change_paths: Vec<String>,
    pub staged_paths: Vec<String>,
    pub has_commits: bool,
    pub detached: bool,
    pub has_remote: bool,
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    pub branch: String,
    pub default_branch: String,
    pub pull_request: PullRequestState,
}

impl PanelState {
    /// The branch checked out is the default branch.
    pub fn on_default_branch(&self) -> bool {
        !self.branch.is_empty() && self.branch == self.default_branch
    }

    /// The main action now (T3 Code's quick action): "commit" (changes), "push" (ahead, or not
    /// pushed), "pull" (behind), "createPr" (pushed, no pull request, not the default branch),
    /// "openPr" (it has one), "publish" (no remote), "init" (no repository); "" nothing to do.
    pub fn primary_action(&self) -> &'static str {
        if !self.loaded || !self.has_folder {
            return "";
        }
        if !self.is_repo {
            return if self.git_available && self.folder_is_dir {
                "init"
            } else {
                ""
            };
        }
        if !self.operation.is_empty() {
            return "";
        }
        if self.change_count > 0 {
            return "commit";
        }
        if !self.has_commits || self.detached {
            return "";
        }
        if !self.has_remote {
            return if self.gh_available { "publish" } else { "" };
        }
        if self.upstream.is_empty() {
            return "push";
        }
        if self.behind > 0 {
            return "pull";
        }
        if self.ahead > 0 {
            return "push";
        }
        let state = self.pull_request.state.as_str();
        if !self.pull_request.state.is_empty() && (state == "open" || state == "draft") {
            return "openPr";
        }
        if self.gh_available && !self.on_default_branch() {
            return "createPr";
        }
        ""
    }

    /// How `commitFiles` commits these paths: "all" | "staged" | "paths" ("" none chosen).
    pub fn commit_mode_for(&self, paths: &[String]) -> &'static str {
        if paths.is_empty() {
            return "";
        }
        let same = |a: &[String], b: &[String]| {
            a.iter().all(|p| b.contains(p)) && b.iter().all(|p| a.contains(p))
        };
        // (A merge is committed whole: git refuses a partial commit then.)
        if same(paths, &self.change_paths) || self.operation == "merge" {
            return "all";
        }
        if !self.staged_paths.is_empty() && same(paths, &self.staged_paths) {
            return "staged";
        }
        "paths"
    }

    /// Why `action` cannot run now ("" it can): "commit", "push", "pull", "fetch", "createPr",
    /// "publish", "init", "stash" — for a disabled entry's tooltip.
    pub fn unavailable_reason(&self, action: &str) -> String {
        let counted = |text: String, n: u32| text.replace("%n", &n.to_string());
        if self.busy {
            return tr!(
                "brulion::gitpanel::CodeGit",
                "Wait for the action that runs"
            );
        }
        if action == "init" {
            return if self.is_repo {
                tr!(
                    "brulion::gitpanel::CodeGit",
                    "This is a git repository already"
                )
            } else if !self.git_available {
                tr!("brulion::gitpanel::CodeGit", "git is not installed")
            } else {
                String::new()
            };
        }
        if !self.is_repo {
            return tr!("brulion::gitpanel::CodeGit", "Not a git repository");
        }
        match action {
            "commit" => {
                if self.change_count == 0 {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "There are no changes to commit"
                    );
                }
                if matches!(self.operation.as_str(), "rebase" | "cherryPick" | "revert") {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "Finish or abort what is in progress first"
                    );
                }
                String::new()
            }
            "stash" => {
                if self.change_count == 0 {
                    tr!(
                        "brulion::gitpanel::CodeGit",
                        "There are no changes to stash"
                    )
                } else {
                    String::new()
                }
            }
            "push" => {
                if self.detached {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "HEAD is detached: switch to a branch to push it"
                    );
                }
                if !self.has_commits {
                    return tr!("brulion::gitpanel::CodeGit", "Nothing is committed yet");
                }
                if !self.has_remote {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "The repository has no remote: publish it first"
                    );
                }
                if !self.upstream.is_empty() && self.behind > 0 {
                    return counted(
                        tr!(
                            "brulion::gitpanel::CodeGit",
                            "The remote has %n new commit(s): pull first"
                        ),
                        self.behind,
                    );
                }
                if !self.upstream.is_empty() && self.ahead == 0 {
                    return tr!("brulion::gitpanel::CodeGit", "Everything is pushed");
                }
                String::new()
            }
            "pull" => {
                if self.upstream.is_empty() {
                    tr!(
                        "brulion::gitpanel::CodeGit",
                        "The branch has no upstream to pull from"
                    )
                } else {
                    String::new()
                }
            }
            "fetch" => {
                if self.upstream.is_empty() {
                    tr!(
                        "brulion::gitpanel::CodeGit",
                        "The branch has no upstream to fetch from"
                    )
                } else {
                    String::new()
                }
            }
            "createPr" => {
                if !self.gh_available {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "Install the GitHub CLI (gh) to create pull requests"
                    );
                }
                if self.detached {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "HEAD is detached: switch to a branch first"
                    );
                }
                if !self.has_commits {
                    return tr!("brulion::gitpanel::CodeGit", "Nothing is committed yet");
                }
                if !self.has_remote {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "The repository has no remote: publish it first"
                    );
                }
                if self.on_default_branch() {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "This is the default branch: make a branch for the pull request"
                    );
                }
                let state = self.pull_request.state.as_str();
                if state == "open" || state == "draft" {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "The branch has a pull request: #%1",
                        self.pull_request.number
                    );
                }
                String::new()
            }
            "publish" => {
                if !self.gh_available {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "Install the GitHub CLI (gh) to publish repositories"
                    );
                }
                if self.has_remote {
                    return tr!(
                        "brulion::gitpanel::CodeGit",
                        "The repository has a remote already"
                    );
                }
                if !self.has_commits {
                    return tr!("brulion::gitpanel::CodeGit", "Commit something first");
                }
                String::new()
            }
            _ => String::new(),
        }
    }
}
