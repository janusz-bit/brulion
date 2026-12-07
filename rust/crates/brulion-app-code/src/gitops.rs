//! Merges, rebases, cherry-picks, reverts and `git am` in progress, stashes, cloning and listing
//! GitHub repositories (`src/core/gitcli/client_operations.cpp` and `clone.cpp`'s `Client`
//! methods, docs/CODE-GIT.md "The client"), over [`GitClient`].

use brulion_codefiles::FileStat;
use brulion_gitcli::{
    CloneProgress, HostedRepository, Stash, is_authentication_failure, is_safe_revision,
    parse_clone_progress, parse_repository_list, parse_stashes, repository_list_fields,
    stash_format,
};
use brulion_tr::tr;
use std::sync::Arc;

use crate::gitclient::{GitClient, Outcome, args, failed, in_tree, ro, stat_of, succeeded};
use crate::host::CodeFs;
use crate::runtime::{GitOptions, RunResult};

/// A merge, rebase, cherry-pick, revert or `git am` that stopped (on a conflict, an edit …).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Operation {
    #[default]
    None,
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Apply,
}

/// The repository's stashes ([`GitClient::stashes`]), the newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StashList {
    pub ok: bool,
    pub error: String,
    pub stashes: Vec<Stash>,
}

/// The signed-in user's GitHub repositories ([`GitClient::repository_list`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostedRepositoryList {
    pub ok: bool,
    pub error: String,
    pub repositories: Vec<HostedRepository>,
}

/// The command of an operation ("merge", "rebase", "cherry-pick", "revert", "am").
fn command_of(operation: Operation) -> &'static str {
    match operation {
        Operation::Merge => "merge",
        Operation::Rebase => "rebase",
        Operation::CherryPick => "cherry-pick",
        Operation::Revert => "revert",
        Operation::Apply => "am",
        Operation::None => "",
    }
}

/// The newest index of the stash whose commit is `oid` (`None` if missing).
fn stash_index_of(stashes: &[Stash], oid: &str) -> Option<u32> {
    stashes.iter().find(|s| s.oid == oid).map(|s| s.index)
}

/// The rightmost `n` UTF-16 code units of `s` (matching `QString::right(n)` without splitting a
/// UTF-8 character).
fn right_utf16(s: &str, n: usize) -> &str {
    let mut units = 0usize;
    let mut start = s.len();
    for (idx, c) in s.char_indices().rev() {
        let len = c.len_utf16();
        if units + len > n {
            break;
        }
        units += len;
        start = idx;
    }
    &s[start..]
}

impl GitClient {
    /// What is in progress in a work tree whose git folder is `git_dir` (`RepoInfo::git_dir`):
    /// files git keeps meanwhile (`MERGE_HEAD`, `rebase-merge/`, `rebase-apply/`,
    /// `CHERRY_PICK_HEAD`, `REVERT_HEAD`).
    pub fn operation_in(&self, git_dir: &str) -> Operation {
        Self::operation_in_fs(self.fs().as_ref(), git_dir)
    }

    /// Same as [`GitClient::operation_in`], using an explicit [`CodeFs`].
    pub fn operation_in_fs(fs: &dyn CodeFs, git_dir: &str) -> Operation {
        if git_dir.is_empty() {
            return Operation::None;
        }
        let has = |name: &str| fs.stat(&in_tree(git_dir, name)) != FileStat::Missing;
        if has("rebase-merge") {
            return Operation::Rebase;
        }
        if has("rebase-apply") {
            return if has("rebase-apply/applying") {
                Operation::Apply
            } else {
                Operation::Rebase
            };
        }
        if has("MERGE_HEAD") {
            return Operation::Merge;
        }
        if has("CHERRY_PICK_HEAD") {
            return Operation::CherryPick;
        }
        if has("REVERT_HEAD") {
            return Operation::Revert;
        }
        Operation::None
    }

    /// `"merge"` | `"rebase"` | `"cherryPick"` | `"revert"` | `"apply"` | `""`.
    pub fn operation_name(operation: Operation) -> &'static str {
        match operation {
            Operation::Merge => "merge",
            Operation::Rebase => "rebase",
            Operation::CherryPick => "cherryPick",
            Operation::Revert => "revert",
            Operation::Apply => "apply",
            Operation::None => "",
        }
    }

    pub fn operation_from_name(name: &str) -> Operation {
        match name {
            "merge" => Operation::Merge,
            "rebase" => Operation::Rebase,
            "cherryPick" => Operation::CherryPick,
            "revert" => Operation::Revert,
            "apply" => Operation::Apply,
            _ => Operation::None,
        }
    }

    /// `git merge --abort`, `git rebase --abort` …
    pub fn abort_operation(
        &self,
        folder: &str,
        operation: Operation,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        let command = command_of(operation);
        if command.is_empty() {
            self.later(move || done(failed(tr!("GitMessages", "Nothing is in progress"))));
            return;
        }
        self.git(
            folder,
            &args([command, "--abort"]),
            &GitOptions::default(),
            move |r| {
                done(if r.ok() {
                    succeeded(tr!(
                        "GitMessages",
                        "Aborted: the files are as they were before"
                    ))
                } else {
                    failed(r.message())
                });
            },
        );
    }

    /// A merge committed with its `MERGE_MSG` (`git commit --no-edit`); a rebase, cherry-pick,
    /// revert or am continued (`--continue`) — never in an editor (`GIT_EDITOR=true`).
    pub fn continue_operation(
        &self,
        folder: &str,
        operation: Operation,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        let command = command_of(operation);
        if command.is_empty() {
            self.later(move || done(failed(tr!("GitMessages", "Nothing is in progress"))));
            return;
        }
        // Never an editor: the messages git prepared are taken as they are.
        let c = GitOptions {
            env: vec![
                ("GIT_EDITOR".to_string(), "true".to_string()),
                ("GIT_SEQUENCE_EDITOR".to_string(), "true".to_string()),
            ],
            timeout_ms: self.commit_timeout_ms(),
            ..GitOptions::default()
        };
        let cmd = if operation == Operation::Merge {
            args(["commit", "--no-edit"])
        } else {
            args([command, "--continue"])
        };
        self.git(folder, &cmd, &c, move |r| {
            if r.ok() {
                done(succeeded(if operation == Operation::Merge {
                    tr!("GitMessages", "Merge committed")
                } else {
                    tr!("GitMessages", "Continued")
                }));
                return;
            }
            let all = format!("{}\n{}", brulion_qt::from_utf8(&r.out), r.err);
            if r.failure.is_empty()
                && (brulion_qt::contains_ignoring_case(&all, "unmerged")
                    || all.contains("conflict"))
            {
                done(failed(tr!(
                    "GitMessages",
                    "Resolve every conflicted file first: %1",
                    r.message()
                )));
            } else {
                done(failed(r.message()));
            }
        });
    }

    /// The commit that stopped a rebase, cherry-pick, revert or am left out (`--skip`), the
    /// operation going on with the next one — never in an editor. A merge has nothing to skip.
    pub fn skip_operation(
        &self,
        folder: &str,
        operation: Operation,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        let command = command_of(operation);
        if command.is_empty() || operation == Operation::Merge {
            let why = if command.is_empty() {
                tr!("GitMessages", "Nothing is in progress")
            } else {
                tr!(
                    "GitMessages",
                    "A merge has no commit to skip: abort it instead"
                )
            };
            self.later(move || done(failed(why)));
            return;
        }
        let c = GitOptions {
            env: vec![
                ("GIT_EDITOR".to_string(), "true".to_string()),
                ("GIT_SEQUENCE_EDITOR".to_string(), "true".to_string()),
            ],
            timeout_ms: self.commit_timeout_ms(),
            ..GitOptions::default()
        };
        self.git(folder, &args([command, "--skip"]), &c, move |r| {
            done(if r.ok() {
                succeeded(tr!(
                    "GitMessages",
                    "Skipped: the operation goes on without that commit"
                ))
            } else {
                failed(r.message())
            });
        });
    }

    /// The repository's stashes (shared by its worktrees), the newest first.
    pub fn stashes(&self, folder: &str, done: impl FnOnce(StashList) + 'static) {
        let a = vec![
            "stash".to_string(),
            "list".to_string(),
            format!("--format={}", stash_format()),
        ];
        self.git(folder, &a, &ro(), move |r| {
            let mut list = StashList {
                ok: r.ok(),
                ..StashList::default()
            };
            if r.ok() {
                list.stashes = parse_stashes(&r.out);
            } else {
                list.error = r.message();
            }
            done(list);
        });
    }

    /// `git stash push --include-untracked [--message <message>]`.
    pub fn stash_push(&self, folder: &str, message: &str, done: impl FnOnce(Outcome) + 'static) {
        let mut a = args(["stash", "push", "--include-untracked"]);
        let m = brulion_qt::simplified(message);
        if !m.is_empty() {
            a.push("--message".to_string());
            a.push(m);
        }
        self.git(folder, &a, &GitOptions::default(), move |r| {
            if r.ok() && brulion_qt::from_utf8(&r.out).contains("No local changes to save") {
                done(failed(tr!("GitMessages", "No changes to stash")));
                return;
            }
            done(if r.ok() {
                succeeded(tr!("GitMessages", "Stashed the changes"))
            } else {
                failed(r.message())
            });
        });
    }

    /// `git stash apply <oid>`, then — with `drop` (Pop) — the stash dropped when it applied
    /// cleanly.
    pub fn stash_apply(
        &self,
        folder: &str,
        oid: &str,
        drop: bool,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        if !is_safe_revision(oid) {
            self.later(move || done(failed(tr!("GitMessages", "Not a stash"))));
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let oid = oid.to_string();
        self.git(
            &folder.clone(),
            &["stash".to_string(), "apply".to_string(), oid.clone()],
            &GitOptions::default(),
            move |r| {
                if !r.ok() {
                    let all = format!("{}\n{}", brulion_qt::from_utf8(&r.out), r.err);
                    done(failed(
                        if r.failure.is_empty() && all.contains("CONFLICT") {
                            tr!(
                                "GitMessages",
                                "The stash met conflicts: it is kept, resolve the files"
                            )
                        } else {
                            r.message()
                        },
                    ));
                    return;
                }
                if !drop {
                    done(succeeded(tr!("GitMessages", "Applied the stash")));
                    return;
                }
                client.stash_drop(&folder, &oid, move |d| {
                    done(if d.ok {
                        succeeded(tr!("GitMessages", "Applied and dropped the stash"))
                    } else {
                        failed(tr!(
                            "GitMessages",
                            "Applied the stash, but it was not dropped: %1",
                            d.message
                        ))
                    });
                });
            },
        );
    }

    /// The stash whose commit is `oid` dropped (its index found again first: another one may
    /// have been pushed since the list was read).
    pub fn stash_drop(&self, folder: &str, oid: &str, done: impl FnOnce(Outcome) + 'static) {
        let client = self.clone();
        let folder = folder.to_string();
        let oid = oid.to_string();
        self.stashes(&folder.clone(), move |list| {
            if !list.ok {
                done(failed(list.error));
                return;
            }
            let Some(index) = stash_index_of(&list.stashes, &oid) else {
                done(failed(tr!("GitMessages", "The stash is gone")));
                return;
            };
            let a = vec![
                "stash".to_string(),
                "drop".to_string(),
                format!("stash@{{{index}}}"),
            ];
            client.git(&folder, &a, &GitOptions::default(), move |r| {
                done(if r.ok() {
                    succeeded(tr!("GitMessages", "Dropped the stash"))
                } else {
                    failed(r.message())
                });
            });
        });
    }

    // ---- Cloning (clone.cpp) -------------------------------------------------------------------

    /// `git clone --progress -- <url> <destination>` (its parent folder made first; `destination`
    /// must be missing or an empty folder): `progress` from git's stderr, then `done`
    /// (`Outcome::value` the destination). `tag` names the run for [`GitClient::stop`] ("" none).
    /// A clone that failed or was stopped leaves no folder it made behind.
    pub fn clone_repository(
        &self,
        url: &str,
        destination: &str,
        tag: &str,
        mut progress: Option<Box<dyn FnMut(CloneProgress)>>,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        let trimmed_url = url.trim().to_string();
        if trimmed_url.is_empty() || trimmed_url.starts_with('-') || destination.trim().is_empty() {
            self.later(move || done(failed(tr!("GitMessages", "Nothing to clone"))));
            return;
        }
        let dest = brulion_qt::clean_path(destination);
        let fs = Arc::clone(self.fs());
        let is_link = fs.is_symlink(&dest);
        let st = stat_of(&fs, &dest);
        let existed = is_link || st != FileStat::Missing;
        if existed && (is_link || st != FileStat::Folder || !fs.list_dir(&dest).is_empty()) {
            let shown = dest.clone();
            self.later(move || {
                done(failed(tr!(
                    "GitMessages",
                    "“%1” is there already and is not an empty folder.",
                    shown
                )))
            });
            return;
        }
        let parent = match dest.rfind('/') {
            Some(0) => "/".to_string(),
            Some(i) => dest[..i].to_string(),
            None => ".".to_string(),
        };
        if !fs.create_dir_all(&parent) {
            self.later(move || {
                done(failed(tr!(
                    "GitMessages",
                    "The folder “%1” could not be made.",
                    parent
                )))
            });
            return;
        }
        let mut opts = GitOptions {
            timeout_ms: self.clone_timeout_ms(),
            tag: tag.to_string(),
            ..GitOptions::default()
        };
        // ssh asks nothing on the terminal Brulion may have been started from (a host key, a key's
        // passphrase): only through an askpass program — the user's, else none, and it fails at
        // once instead of waiting for an answer nobody sees.
        if std::env::var_os("SSH_ASKPASS_REQUIRE").is_none_or(|v| v.is_empty()) {
            opts.env
                .push(("SSH_ASKPASS_REQUIRE".to_string(), "force".to_string()));
        }
        let a = vec![
            "clone".to_string(),
            "--progress".to_string(),
            "--".to_string(),
            trimmed_url,
            dest.clone(),
        ];
        self.git(&parent, &a, &opts, move |r| {
            if let Some(ref mut cb) = progress
                && !r.err.is_empty()
            {
                cb(parse_clone_progress(&r.err));
            }
            if r.ok() {
                done(Outcome {
                    ok: true,
                    message: tr!("GitMessages", "Cloned into %1", dest),
                    url: String::new(),
                    value: dest,
                });
                return;
            }
            // (git takes away a folder it made when it fails, not when it is killed.)
            if !existed {
                let _ = fs.remove_dir_all(&dest);
            } else if stat_of(&fs, &dest) == FileStat::Folder {
                for entry in fs.list_dir(&dest) {
                    let child = in_tree(&dest, &entry.name);
                    if entry.is_dir && !entry.is_symlink {
                        let _ = fs.remove_dir_all(&child);
                    } else {
                        let _ = fs.remove_file(&child);
                    }
                }
            }
            let text = r.err.replace('\r', "\n");
            let shown = RunResult {
                err: text.clone(),
                ..r
            };
            let full_msg = shown.message();
            let mut message = right_utf16(&full_msg, 1000).to_string();
            // git's "fatal:" line alone hides why ssh or https gave up ("Permission denied
            // (publickey)." comes before it): that line goes first, so the user — and the second
            // try over the other protocol (`is_authentication_failure`) — see it.
            if !is_authentication_failure(&message) {
                for line in text.split('\n').filter(|l| !l.is_empty()) {
                    if is_authentication_failure(line) {
                        message = format!("{}\n{message}", brulion_qt::left(line.trim(), 300));
                        break;
                    }
                }
            }
            done(Outcome {
                ok: false,
                message,
                url: String::new(),
                value: dest,
            });
        });
    }

    /// `gh repo list --limit <limit> --json <repository_list_fields()>`: the signed-in user's
    /// repositories, the most recently pushed first.
    pub fn repository_list(&self, limit: i32, done: impl FnOnce(HostedRepositoryList) + 'static) {
        let home = self.fs().home_dir();
        let a = vec![
            "repo".to_string(),
            "list".to_string(),
            "--limit".to_string(),
            limit.clamp(1, 1000).to_string(),
            "--json".to_string(),
            repository_list_fields().to_string(),
        ];
        self.gh(&home, &a, &ro(), move |r| {
            if !r.ok() {
                done(HostedRepositoryList {
                    ok: false,
                    error: r.message(),
                    repositories: Vec::new(),
                });
                return;
            }
            done(HostedRepositoryList {
                ok: true,
                error: String::new(),
                repositories: parse_repository_list(&r.out),
            });
        });
    }
}
