//! A file's changes staged, unstaged or thrown away, a conflict settled, single hunks and lines
//! through `git apply`, conflict markers found, a file's texts in a revision and in the work tree,
//! and the commit of chosen files — `src/core/gitcli/client_files.cpp` and `fileTexts` of
//! `client.cpp` (docs/CODE-GIT.md "The client"), over [`GitClient`].
//!
//! # Differences from the C++
//!
//! * A commit of chosen files (`mode` "paths", `git commit --only`) gives the message with `-m` and
//!   the pathspecs on standard input; the C++ gives the message on standard input and the
//!   pathspecs in a temporary file.
//! * `conflict_markers` reads the files in one deferred turn (the C++ reads sixteen at a time
//!   between turns of the event loop).

use brulion_codefiles::FileStat;
use brulion_gitcli::{
    FilePatch, has_conflict_markers, hunks_touching, is_safe_relative_path, is_safe_revision,
    is_valid_branch_name, lines_only, looks_binary, parse_patch, patch_of, subject_of,
};
use brulion_tr::tr;
use std::collections::HashSet;
use std::sync::Arc;

use crate::diffrows::LineRanges;
use crate::gitclient::{
    GitClient, Outcome, args, failed, in_tree, nul_list, plain_way, ro, stat_of, succeeded,
};
use crate::runtime::{GitOptions, RunResult};

/// The biggest file whose conflict markers are looked for (the viewer's limit: 2 MiB).
const MAX_TEXT_BYTES: i64 = 2 * 1024 * 1024;

/// What [`GitClient::apply_hunk`] / [`GitClient::apply_lines`] does with the hunks it finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HunkAction {
    /// From the work tree into the index (`git apply --cached`).
    Stage,
    /// Out of the index (`git apply --cached -R` of HEAD → index).
    Unstage,
    /// Out of the work tree (`git apply -R` of index → work tree).
    Discard,
}

/// How a conflicted file is settled ([`GitClient::resolve`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// `git checkout --ours` (HEAD's side; while rebasing the branch rebased onto).
    Ours,
    /// `git checkout --theirs`.
    Theirs,
    /// As it is in the work tree (no conflict markers left), `git add`.
    Resolved,
}

/// Which hunk of another source (`base` → `target`) [`GitClient::revert_hunk`] or
/// [`GitClient::stage_hunk_of`] applies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RangeHunkRequest {
    pub path: String,
    pub base: String,
    /// "" = the work tree now.
    pub target: String,
    /// 1-based line range on `target`'s side.
    pub first: i32,
    pub last: i32,
}

/// What a commit takes (`gitcli::CommitRequest`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitRequest {
    pub message: String,
    /// "all": every change, new files too (`git add -A`); "staged": the index as it is (a plain
    /// `git commit`); "paths": only `paths`, as they are in the work tree (`git commit --only`),
    /// what is staged of other files left staged.
    pub mode: String,
    pub paths: Vec<String>,
    /// Of `paths`, the untracked ones: added first (and taken out of the index again when the
    /// commit fails).
    pub untracked: Vec<String>,
    /// A new branch to switch to first ("" none).
    pub new_branch: String,
}

impl Default for CommitRequest {
    fn default() -> Self {
        Self {
            message: String::new(),
            mode: "all".to_string(),
            paths: Vec::new(),
            untracked: Vec::new(),
            new_branch: String::new(),
        }
    }
}

type Done = Box<dyn FnOnce(Outcome)>;

/// The paths read as literal pathspecs from standard input (`--pathspec-from-file=-`).
fn pathspec_input(paths: &[String]) -> GitOptions {
    GitOptions {
        input: nul_list(paths),
        env: vec![("GIT_LITERAL_PATHSPECS".to_string(), "1".to_string())],
        ..GitOptions::default()
    }
}

fn pathspec_args() -> Vec<String> {
    args(["--pathspec-from-file=-", "--pathspec-file-nul"])
}

fn with_pathspecs(mut head: Vec<String>) -> Vec<String> {
    head.extend(pathspec_args());
    head
}

/// The first path that is not inside the work tree ("" when all are).
fn unsafe_path(paths: &[String]) -> String {
    for p in paths {
        if !is_safe_relative_path(p) {
            return if p.is_empty() {
                "\"\"".to_string()
            } else {
                p.clone()
            };
        }
    }
    String::new()
}

fn counted(text: String, n: usize) -> String {
    text.replace("%n", &n.to_string())
}

/// The file (or symbolic link) `path` of the work tree into the system's trash, else deleted:
/// true when it is gone.
fn trash_file(fs: &Arc<dyn crate::host::CodeFs>, root: &str, path: &str) -> bool {
    if !is_safe_relative_path(path) || !plain_way(fs, root, path) {
        return false;
    }
    let full = in_tree(root, path);
    let is_link = fs.is_symlink(&full);
    let st = stat_of(fs, &full);
    if !is_link && st == FileStat::Missing {
        return true;
    }
    if !is_link && !matches!(st, FileStat::File { .. }) {
        return false; // (a folder: never)
    }
    if fs.move_to_trash(&full) {
        return true;
    }
    fs.remove_file(&full)
}

fn discard_remove_new(
    client: GitClient,
    folder: String,
    not_in_head: Vec<String>,
    shown: String,
    done: Done,
) {
    if not_in_head.is_empty() {
        done(succeeded(tr!(
            "GitMessages",
            "Threw away the changes of %1",
            shown
        )));
        return;
    }
    let fs = Arc::clone(client.fs());
    let paths_arg = not_in_head.clone();
    client.git(
        &folder.clone(),
        &with_pathspecs(args(["rm", "--cached", "-q", "--ignore-unmatch"])),
        &pathspec_input(&paths_arg),
        move |rm| {
            if !rm.ok() {
                done(failed(rm.message()));
                return;
            }
            let mut left = Vec::new();
            for p in &not_in_head {
                if !trash_file(&fs, &folder, p) {
                    left.push(p.clone());
                }
            }
            done(if left.is_empty() {
                succeeded(tr!("GitMessages", "Threw away the changes of %1", shown))
            } else {
                failed(tr!(
                    "GitMessages",
                    "%1 could not be moved to the trash",
                    left.join(", ")
                ))
            });
        },
    );
}

fn resolve_add(client: GitClient, folder: String, path: String, message: String, done: Done) {
    let paths = vec![path];
    client.git(
        &folder,
        &with_pathspecs(args(["add", "-A"])),
        &pathspec_input(&paths),
        move |a| {
            done(if a.ok() {
                succeeded(message)
            } else {
                failed(a.message())
            });
        },
    );
}

struct PatchPart {
    patch: Vec<u8>,
    message: String,
}

struct ApplySpec {
    folder: String,
    path: String,
    action: HunkAction,
    range: Vec<String>,
}

fn apply_chosen(
    client: GitClient,
    folder: String,
    action: HunkAction,
    chosen: PatchPart,
    done: Done,
) {
    let a = GitOptions {
        no_hooks: true,
        input: chosen.patch,
        ..GitOptions::default()
    };
    let mut cmd = args(["apply", "--whitespace=nowarn"]);
    if action != HunkAction::Discard {
        cmd.push("--cached".to_string());
    }
    if action != HunkAction::Stage {
        cmd.push("-R".to_string());
    }
    cmd.push("-".to_string());
    let message = chosen.message;
    client.git(&folder, &cmd, &a, move |r| {
        done(if r.ok() {
            succeeded(message)
        } else {
            failed(r.message())
        });
    });
}

fn apply_part(
    client: GitClient,
    spec: ApplySpec,
    part: Box<dyn FnOnce(&FilePatch) -> PatchPart>,
    done: Done,
) {
    if !is_safe_relative_path(&spec.path) {
        let path = spec.path;
        client.later(move || {
            done(failed(tr!(
                "GitMessages",
                "Not a path inside the repository: %1",
                path
            )))
        });
        return;
    }
    // git's own diff of the file: index → work tree (Stage, Discard), HEAD → index (Unstage).
    let mut diff = args([
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "-U3",
    ]);
    if spec.action == HunkAction::Unstage {
        diff.push("--cached".to_string());
    }
    diff.extend(spec.range.iter().cloned());
    diff.push("--".to_string());
    diff.push(format!(":(literal){}", spec.path));
    let next = client.clone();
    let folder = spec.folder.clone();
    client.git(&spec.folder, &diff, &ro(), move |d| {
        if !d.ok() {
            done(failed(d.message()));
            return;
        }
        let patch = parse_patch(&d.out);
        if patch.binary {
            done(failed(tr!(
                "GitMessages",
                "%1 is binary: stage or discard the whole file",
                spec.path
            )));
            return;
        }
        let chosen = part(&patch);
        if chosen.patch.is_empty() {
            let msg = if !spec.range.is_empty() {
                tr!("GitMessages", "These lines have no change to revert")
            } else if spec.action == HunkAction::Unstage {
                tr!("GitMessages", "Nothing of these lines is staged")
            } else {
                tr!("GitMessages", "These lines have no unstaged changes")
            };
            done(failed(msg));
            return;
        }
        apply_chosen(next, folder, spec.action, chosen, done);
    });
}

fn apply_range_hunk(
    client: GitClient,
    folder: String,
    request: RangeHunkRequest,
    action: HunkAction,
    done: Done,
) {
    // (Revisions as git reads them, never an option.)
    if request.base.is_empty()
        || request.base.starts_with('-')
        || request.target.starts_with('-')
        || request.first <= 0
        || request.last <= 0
    {
        client.later(move || done(failed(tr!("GitMessages", "No such change to revert"))));
        return;
    }
    let mut range = vec![request.base];
    if !request.target.is_empty() {
        range.push(request.target.clone());
    }
    let stage = action == HunkAction::Stage;
    let first = request.first;
    let last = request.last;
    let run_apply = move |c: GitClient, dir: String, path: String, finished: Done| {
        apply_part(
            c,
            ApplySpec {
                folder: dir,
                path,
                action,
                range,
            },
            Box::new(move |patch| {
                let hunks = hunks_touching(patch, first, last, true);
                let n = hunks.len();
                let bytes = if hunks.is_empty() {
                    Vec::new()
                } else {
                    patch_of(patch, &hunks, !stage)
                };
                let message = if stage {
                    counted(tr!("GitMessages", "Staged %n hunk(s)"), n)
                } else {
                    counted(tr!("GitMessages", "Reverted %n hunk(s)"), n)
                };
                PatchPart {
                    patch: bytes,
                    message,
                }
            }),
            finished,
        );
    };
    if !request.target.is_empty() {
        run_apply(client, folder, request.path, done);
        return;
    }
    // Against the work tree a file git does not track yet is in no diff: a turn's new file —
    // staged whole (`git add`), or reverted whole (`discard`: to the trash).
    let next = client.clone();
    let dir = folder.clone();
    let path = request.path;
    let check = vec![
        "ls-files".to_string(),
        "--error-unmatch".to_string(),
        "--".to_string(),
        format!(":(literal){path}"),
    ];
    client.git(&folder, &check, &ro(), move |tracked| {
        let full = in_tree(&dir, &path);
        if tracked.ok()
            || !is_safe_relative_path(&path)
            || !matches!(stat_of(next.fs(), &full), FileStat::File { .. })
        {
            run_apply(next, dir, path, done);
            return;
        }
        if stage {
            next.stage(&dir, &[path], done);
        } else {
            next.discard(&dir, &path, "", done);
        }
    });
}

/// A commit's end: its failure told, else its id read.
fn finished(client: GitClient, folder: String, r: RunResult, done: Done) {
    if !r.ok() {
        let out = brulion_qt::from_utf8(&r.out);
        done(failed(
            if r.failure.is_empty() && out.contains("nothing to commit") {
                tr!("GitMessages", "Nothing to commit")
            } else if r.failure.is_empty() && out.contains("no changes added to commit") {
                tr!("GitMessages", "Nothing is staged to commit")
            } else {
                r.message()
            },
        ));
        return;
    }
    client.git(&folder, &args(["rev-parse", "HEAD"]), &ro(), move |h| {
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
}

fn commit_only(client: GitClient, folder: String, request: CommitRequest, added: bool, done: Done) {
    let mut options = pathspec_input(&request.paths);
    options.timeout_ms = client.commit_timeout_ms();
    let mut a = args(["commit", "--only", "-m"]);
    a.push(request.message.clone());
    a.extend(pathspec_args());
    let next = client.clone();
    let dir = folder.clone();
    client.git(&folder, &a, &options, move |r| {
        if r.ok() || !added {
            finished(next, dir, r, done);
            return;
        }
        // The new files added for it go out of the index again (they were untracked).
        let again = next.clone();
        let place = dir.clone();
        next.git(
            &dir,
            &with_pathspecs(args(["rm", "--cached", "-q", "--ignore-unmatch"])),
            &pathspec_input(&request.untracked),
            move |_| finished(again, place, r, done),
        );
    });
}

fn commit_checked(client: GitClient, folder: String, request: CommitRequest, done: Done) {
    let commit = GitOptions {
        input: request.message.clone().into_bytes(),
        timeout_ms: client.commit_timeout_ms(),
        ..GitOptions::default()
    };
    match request.mode.as_str() {
        "staged" => {
            let next = client.clone();
            let dir = folder.clone();
            client.git(&folder, &args(["commit", "--file=-"]), &commit, move |r| {
                finished(next, dir, r, done)
            });
        }
        "all" => {
            let next = client.clone();
            let dir = folder.clone();
            client.git(
                &folder,
                &args(["add", "-A"]),
                &GitOptions::default(),
                move |a| {
                    if !a.ok() {
                        done(failed(a.message()));
                        return;
                    }
                    let last = next.clone();
                    let place = dir.clone();
                    next.git(&dir, &args(["commit", "--file=-"]), &commit, move |r| {
                        finished(last, place, r, done)
                    });
                },
            );
        }
        _ => {
            // Which of the paths git does not track: its answer now, not the caller's list (one
            // made since the list was read is new too) — added for the commit, taken out again if
            // it fails.
            let mut list = args(["ls-files", "-z", "--others", "--exclude-standard", "--"]);
            for p in &request.paths {
                list.push(format!(":(literal){p}"));
            }
            let next = client.clone();
            let dir = folder.clone();
            client.git(&folder, &list, &ro(), move |l| {
                let mut with_new = request;
                for p in l.out.split(|&b| b == 0) {
                    let path = brulion_qt::from_utf8(p);
                    if !path.is_empty() && !with_new.untracked.contains(&path) {
                        with_new.untracked.push(path);
                    }
                }
                if with_new.untracked.is_empty() {
                    commit_only(next, dir, with_new, false, done);
                    return;
                }
                let again = next.clone();
                let place = dir.clone();
                let untracked = with_new.untracked.clone();
                next.git(
                    &dir,
                    &with_pathspecs(args(["add"])),
                    &pathspec_input(&untracked),
                    move |a| {
                        if !a.ok() {
                            done(failed(a.message()));
                            return;
                        }
                        commit_only(again, place, with_new, true, done);
                    },
                );
            });
        }
    }
}

impl GitClient {
    /// `git add -A` of the paths (a deleted file's deletion too).
    pub fn stage(&self, folder: &str, paths: &[String], done: impl FnOnce(Outcome) + 'static) {
        let bad = unsafe_path(paths);
        if paths.is_empty() || !bad.is_empty() {
            self.later(move || {
                done(failed(if bad.is_empty() {
                    tr!("GitMessages", "No file to stage")
                } else {
                    tr!("GitMessages", "Not a path inside the repository: %1", bad)
                }))
            });
            return;
        }
        let n = paths.len();
        self.git(
            folder,
            &with_pathspecs(args(["add", "-A"])),
            &pathspec_input(paths),
            move |r| {
                done(if r.ok() {
                    succeeded(counted(tr!("GitMessages", "Staged %n file(s)"), n))
                } else {
                    failed(r.message())
                })
            },
        );
    }

    /// The paths out of the index (`git restore --staged`; before the first commit `git rm
    /// --cached`): the work tree keeps them.
    pub fn unstage(&self, folder: &str, paths: &[String], done: impl FnOnce(Outcome) + 'static) {
        let bad = unsafe_path(paths);
        if paths.is_empty() || !bad.is_empty() {
            self.later(move || {
                done(failed(if bad.is_empty() {
                    tr!("GitMessages", "No file to unstage")
                } else {
                    tr!("GitMessages", "Not a path inside the repository: %1", bad)
                }))
            });
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let paths = paths.to_vec();
        self.git(
            &folder.clone(),
            &args(["rev-parse", "-q", "--verify", "HEAD^{commit}"]),
            &ro(),
            move |head| {
                // Before the first commit there is no HEAD to restore the index from.
                let a = if head.ok() {
                    with_pathspecs(args(["restore", "--staged"]))
                } else {
                    with_pathspecs(args(["rm", "--cached", "-q", "-r", "--ignore-unmatch"]))
                };
                let n = paths.len();
                client.git(&folder, &a, &pathspec_input(&paths), move |r| {
                    done(if r.ok() {
                        succeeded(counted(tr!("GitMessages", "Unstaged %n file(s)"), n))
                    } else {
                        failed(r.message())
                    })
                });
            },
        );
    }

    /// A file's changes thrown away: `path` (and a rename's `old_path`) back to HEAD in the index
    /// and the work tree; a file HEAD does not have (new, untracked, a rename's new name) out of
    /// the index and into the system's trash (deleted where there is none). Refused for a
    /// conflicted file, a folder, a path that leaves the work tree or goes through a link.
    pub fn discard(
        &self,
        folder: &str,
        path: &str,
        old_path: &str,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        let mut paths = vec![path.to_string()];
        if !old_path.is_empty() && old_path != path {
            paths.push(old_path.to_string());
        }
        let bad = unsafe_path(&paths);
        let mut refused = if !bad.is_empty() {
            tr!("GitMessages", "Not a path inside the repository: %1", bad)
        } else {
            String::new()
        };
        let fs = self.fs();
        for p in &paths {
            let full = in_tree(folder, p);
            if refused.is_empty()
                && (!plain_way(fs, folder, p)
                    || (!fs.is_symlink(&full) && stat_of(fs, &full) == FileStat::Folder))
            {
                refused = tr!(
                    "GitMessages",
                    "%1 is a folder or lies behind a link: its changes are not thrown away here",
                    p
                );
            }
        }
        if !refused.is_empty() {
            self.later(move || done(failed(refused)));
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let done: Done = Box::new(done);
        // Conflicted? Then it is settled (`resolve`), not thrown away.
        let check = vec![
            "ls-files".to_string(),
            "-u".to_string(),
            "-z".to_string(),
            "--".to_string(),
            format!(":(literal){}", paths[0]),
        ];
        self.git(&folder.clone(), &check, &ro(), move |u| {
            if u.ok() && !u.out.is_empty() {
                done(failed(tr!(
                    "GitMessages",
                    "%1 has a conflict: take one side or mark it resolved",
                    paths[0]
                )));
                return;
            }
            // Which of the paths HEAD has (restored from it) and which not (out of the index,
            // into the trash). (ls-tree takes no pathspec magic: literal through the environment.)
            let mut ls_tree = args(["ls-tree", "-z", "--name-only", "--full-tree", "HEAD", "--"]);
            ls_tree.extend(paths.iter().cloned());
            let mut literal = ro();
            literal
                .env
                .push(("GIT_LITERAL_PATHSPECS".to_string(), "1".to_string()));
            let next = client.clone();
            let dir = folder.clone();
            client.git(&folder, &ls_tree, &literal, move |t| {
                let mut listed: HashSet<String> = HashSet::new();
                if t.ok() {
                    for name in t.out.split(|&b| b == 0) {
                        if !name.is_empty() {
                            listed.insert(brulion_qt::from_utf8(name));
                        }
                    }
                }
                let shown = paths[0].clone();
                let mut in_head = Vec::new();
                let mut not_in_head = Vec::new();
                for p in paths {
                    if listed.contains(&p) {
                        in_head.push(p);
                    } else {
                        not_in_head.push(p);
                    }
                }
                if in_head.is_empty() {
                    discard_remove_new(next, dir, not_in_head, shown, done);
                    return;
                }
                let after = next.clone();
                let place = dir.clone();
                next.git(
                    &dir,
                    &with_pathspecs(args(["restore", "--source=HEAD", "--staged", "--worktree"])),
                    &pathspec_input(&in_head),
                    move |r| {
                        if !r.ok() {
                            done(failed(r.message()));
                            return;
                        }
                        discard_remove_new(after, place, not_in_head, shown, done);
                    },
                );
            });
        });
    }

    /// A conflicted file settled: one side taken (a side that deleted it deletes it), or the work
    /// tree's text marked resolved — refused while it holds conflict markers.
    pub fn resolve(
        &self,
        folder: &str,
        path: &str,
        how: Resolution,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        if !is_safe_relative_path(path) {
            let path = path.to_string();
            self.later(move || {
                done(failed(tr!(
                    "GitMessages",
                    "Not a path inside the repository: %1",
                    path
                )))
            });
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let path = path.to_string();
        let done: Done = Box::new(done);
        if how == Resolution::Resolved {
            let check_path = path.clone();
            self.conflict_markers(
                &folder.clone(),
                std::slice::from_ref(&check_path),
                move |found| {
                    if !found.is_empty() {
                        done(failed(tr!(
                            "GitMessages",
                            "%1 still has conflict markers (<<<<<<< / >>>>>>>)",
                            path
                        )));
                        return;
                    }
                    let msg = tr!("GitMessages", "Marked %1 resolved", path);
                    resolve_add(client, folder, path, msg, done);
                },
            );
            return;
        }
        // The stages git keeps of the conflict: 2 ours, 3 theirs — a side without one deleted it.
        let check = vec![
            "ls-files".to_string(),
            "-u".to_string(),
            "-z".to_string(),
            "--".to_string(),
            format!(":(literal){path}"),
        ];
        self.git(&folder.clone(), &check, &ro(), move |u| {
            if !u.ok() || u.out.is_empty() {
                done(failed(if u.ok() {
                    tr!("GitMessages", "%1 has no conflict", path)
                } else {
                    u.message()
                }));
                return;
            }
            let wanted = if how == Resolution::Ours { b'2' } else { b'3' };
            let mut has = false;
            for entry in u.out.split(|&b| b == 0) {
                // "<mode> <oid> <stage>\t<path>"
                if let Some(tab) = entry.iter().position(|&b| b == b'\t')
                    && tab >= 2
                    && entry[tab - 1] == wanted
                {
                    has = true;
                }
            }
            let side = if how == Resolution::Ours {
                "--ours"
            } else {
                "--theirs"
            };
            let message = if how == Resolution::Ours {
                tr!("GitMessages", "Took our side of %1", path)
            } else {
                tr!("GitMessages", "Took their side of %1", path)
            };
            let one = vec![path.clone()];
            if !has {
                // That side deleted the file.
                client.git(
                    &folder,
                    &with_pathspecs(args(["rm", "-q", "--ignore-unmatch"])),
                    &pathspec_input(&one),
                    move |rm| {
                        done(if rm.ok() {
                            succeeded(message)
                        } else {
                            failed(rm.message())
                        });
                    },
                );
                return;
            }
            let next = client.clone();
            let dir = folder.clone();
            client.git(
                &folder,
                &with_pathspecs(args(["checkout", side])),
                &pathspec_input(&one),
                move |c| {
                    if !c.ok() {
                        done(failed(c.message()));
                        return;
                    }
                    resolve_add(next, dir, path, message, done);
                },
            );
        });
    }

    /// The hunks of `path` that change a line of `[first, last]` — the work tree's lines
    /// ([`HunkAction::Stage`], [`HunkAction::Discard`]) or HEAD's ([`HunkAction::Unstage`]) —
    /// staged, unstaged or thrown away, from git's own diff of the file through `git apply`.
    pub fn apply_hunk(
        &self,
        folder: &str,
        path: &str,
        action: HunkAction,
        first: i32,
        last: i32,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        if first <= 0 || last <= 0 {
            let path = path.to_string();
            self.later(move || {
                done(failed(tr!(
                    "GitMessages",
                    "Not a path inside the repository: %1",
                    path
                )))
            });
            return;
        }
        apply_part(
            self.clone(),
            ApplySpec {
                folder: folder.to_string(),
                path: path.to_string(),
                action,
                range: Vec::new(),
            },
            Box::new(move |patch| {
                let hunks = hunks_touching(patch, first, last, action != HunkAction::Unstage);
                let n = hunks.len();
                let bytes = if hunks.is_empty() {
                    Vec::new()
                } else {
                    patch_of(patch, &hunks, action != HunkAction::Stage)
                };
                let message = match action {
                    HunkAction::Stage => counted(tr!("GitMessages", "Staged %n hunk(s)"), n),
                    HunkAction::Unstage => counted(tr!("GitMessages", "Unstaged %n hunk(s)"), n),
                    HunkAction::Discard => counted(tr!("GitMessages", "Threw away %n hunk(s)"), n),
                };
                PatchPart {
                    patch: bytes,
                    message,
                }
            }),
            Box::new(done),
        );
    }

    /// The hunks of `request.path`'s diff `base` → `target` ("" the work tree) that change
    /// `target`'s lines `[first, last]` taken out of the work tree (`git apply -R`, the index
    /// untouched): a commit's, a turn's or a branch's change undone alone.
    pub fn revert_hunk(
        &self,
        folder: &str,
        request: &RangeHunkRequest,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        apply_range_hunk(
            self.clone(),
            folder.to_string(),
            request.clone(),
            HunkAction::Discard,
            Box::new(done),
        );
    }

    /// The same hunks staged (`git apply --cached`, the work tree untouched): a turn's change
    /// into the index alone.
    pub fn stage_hunk_of(
        &self,
        folder: &str,
        request: &RangeHunkRequest,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        apply_range_hunk(
            self.clone(),
            folder.to_string(),
            request.clone(),
            HunkAction::Stage,
            Box::new(done),
        );
    }

    /// Single lines of `path` staged, unstaged or thrown away: the deletions of its old lines and
    /// the insertions of its new lines (0, 0: none of that side) of git's diff, the rest of the
    /// file's changes left (`lines_only`).
    pub fn apply_lines(
        &self,
        folder: &str,
        path: &str,
        action: HunkAction,
        lines: LineRanges,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        apply_part(
            self.clone(),
            ApplySpec {
                folder: folder.to_string(),
                path: path.to_string(),
                action,
                range: Vec::new(),
            },
            Box::new(move |patch| {
                let reverse = action != HunkAction::Stage;
                let cut = lines_only(
                    patch,
                    lines.old_first.min(lines.old_last),
                    lines.old_first.max(lines.old_last),
                    lines.new_first.min(lines.new_last),
                    lines.new_first.max(lines.new_last),
                    reverse,
                );
                let all: Vec<usize> = (0..cut.hunks.len()).collect();
                let bytes = if all.is_empty() {
                    Vec::new()
                } else {
                    patch_of(&cut, &all, reverse)
                };
                let message = match action {
                    HunkAction::Stage => tr!("GitMessages", "Staged the lines"),
                    HunkAction::Unstage => tr!("GitMessages", "Unstaged the lines"),
                    HunkAction::Discard => tr!("GitMessages", "Threw the lines away"),
                };
                PatchPart {
                    patch: bytes,
                    message,
                }
            }),
            Box::new(done),
        );
    }

    /// The files of `paths` (relative) that hold conflict markers (files over 2 MiB, binary,
    /// symbolic links or missing ones not).
    pub fn conflict_markers(
        &self,
        folder: &str,
        paths: &[String],
        done: impl FnOnce(Vec<String>) + 'static,
    ) {
        let fs = std::sync::Arc::clone(self.fs());
        let folder = folder.trim_end_matches('/').to_string();
        let paths = paths.to_vec();
        self.later(move || {
            let mut found = Vec::new();
            for p in &paths {
                if !is_safe_relative_path(p) {
                    continue;
                }
                let full = format!("{folder}/{p}");
                if fs.is_symlink(&full)
                    || !matches!(
                        stat_of(&fs, &full),
                        FileStat::File { size } if size <= MAX_TEXT_BYTES
                    )
                {
                    continue;
                }
                let Some(bytes) = fs.read_small(&full, MAX_TEXT_BYTES) else {
                    continue;
                };
                if !looks_binary(&bytes) && has_conflict_markers(&bytes) {
                    found.push(p.clone());
                }
            }
            done(found);
        });
    }

    /// A commit as `request` says (refused when a file to commit holds conflict markers, naming
    /// them): `Outcome::value` the new commit's id.
    pub fn commit(
        &self,
        folder: &str,
        request: &CommitRequest,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        if subject_of(&request.message).is_empty() {
            self.later(move || done(failed(tr!("GitMessages", "Write a commit message first"))));
            return;
        }
        if !matches!(request.mode.as_str(), "all" | "staged" | "paths") {
            self.later(move || done(failed(tr!("GitMessages", "Not a way to commit"))));
            return;
        }
        let mut everything = request.paths.clone();
        everything.extend(request.untracked.iter().cloned());
        let bad = unsafe_path(&everything);
        if !bad.is_empty()
            || (request.mode == "paths" && request.paths.is_empty())
            || (!request.new_branch.is_empty() && !is_valid_branch_name(&request.new_branch))
        {
            let why = if !bad.is_empty() {
                tr!("GitMessages", "Not a path inside the repository: %1", bad)
            } else if request.paths.is_empty() && request.mode == "paths" {
                tr!("GitMessages", "Choose the files to commit")
            } else {
                tr!(
                    "GitMessages",
                    "“%1” cannot be a branch's name",
                    request.new_branch
                )
            };
            self.later(move || done(failed(why)));
            return;
        }
        // Conflict markers in what goes into the commit: refused, naming the files. ("all" and
        // "staged" check the files the caller named — the panel names every changed file.)
        let client = self.clone();
        let folder = folder.to_string();
        let request = request.clone();
        let done: Done = Box::new(done);
        self.conflict_markers(&folder.clone(), &request.paths.clone(), move |found| {
            if !found.is_empty() {
                done(failed(tr!(
                    "GitMessages",
                    "Resolve the conflicts first — conflict markers in: %1",
                    found.join(", ")
                )));
                return;
            }
            if request.new_branch.is_empty() {
                commit_checked(client, folder, request, done);
                return;
            }
            let next = client.clone();
            let dir = folder.clone();
            let branch = request.new_branch.clone();
            client.create_branch(&folder, &branch, move |b| {
                if !b.ok {
                    done(b);
                    return;
                }
                commit_checked(next, dir, request, done);
            });
        });
    }
}

/// The biggest text a diff shows (each side): 2 MiB.
pub const MAX_TEXT_BYTES_OF_A_DIFF: usize = 2 * 1024 * 1024;

/// The two texts of a file's diff.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTexts {
    pub ok: bool,
    pub error: String,
    pub path: String,
    pub old_text: String,
    pub new_text: String,
    /// The file was in the base / is in the work tree.
    pub old_exists: bool,
    pub new_exists: bool,
    pub binary: bool,
    /// One side is longer than [`MAX_TEXT_BYTES_OF_A_DIFF`]: no texts.
    pub too_large: bool,
}

/// Which texts [`GitClient::file_texts`] reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTextsRequest {
    pub path: String,
    /// A rename: the path in the base.
    pub old_path: String,
    /// The revision of the old text: "HEAD", a commit, a checkpoint's ref; "" none (all new).
    pub base: String,
    /// The revision of the new text: "" the work tree (read from disk), else a commit, a
    /// checkpoint's ref — `path` in it (none there: the file was deleted).
    pub target: String,
}

impl Default for FileTextsRequest {
    fn default() -> Self {
        Self {
            path: String::new(),
            old_path: String::new(),
            base: "HEAD".to_string(),
            target: String::new(),
        }
    }
}

type TextsDone = Box<dyn FnOnce(FileTexts)>;

/// The work tree's side of a file, with the old bytes: the texts, or why not.
fn with_work_tree(
    fs: &Arc<dyn crate::host::CodeFs>,
    folder: &str,
    mut t: FileTexts,
    old: Vec<u8>,
) -> FileTexts {
    let full = in_tree(folder, &t.path);
    let mut new: Vec<u8> = Vec::new();
    if fs.is_symlink(&full) {
        t.new_exists = true;
        new = fs.read_symlink(&full).unwrap_or_default().into_bytes();
    } else {
        match stat_of(fs, &full) {
            FileStat::Missing => {}
            FileStat::Folder => {
                // (a submodule)
                t.new_exists = true;
                t.binary = true;
            }
            FileStat::File { size } => {
                t.new_exists = true;
                if size as usize > MAX_TEXT_BYTES_OF_A_DIFF {
                    t.too_large = true;
                } else {
                    let start = fs.read_start(&full, MAX_TEXT_BYTES_OF_A_DIFF as i64 + 1);
                    match start {
                        Some(bytes) if bytes.len() > MAX_TEXT_BYTES_OF_A_DIFF => t.too_large = true,
                        Some(bytes) => new = bytes,
                        None => t.error = tr!("GitMessages", "The file could not be read"),
                    }
                }
            }
        }
    }
    if !t.error.is_empty() {
        return t;
    }
    t.ok = true;
    if t.too_large {
        return t;
    }
    t.binary = t.binary || looks_binary(&old) || looks_binary(&new);
    if !t.binary {
        t.old_text = brulion_qt::from_utf8(&old);
        t.new_text = brulion_qt::from_utf8(&new);
    }
    t
}

fn blob(base: &str, path: &str) -> Vec<String> {
    vec![
        "cat-file".to_string(),
        "blob".to_string(),
        format!("{base}:{path}"),
    ]
}

impl GitClient {
    /// A file's text in `request.base` and in `request.target` (a revision; "" the work tree
    /// now, read from disk).
    pub fn file_texts(
        &self,
        folder: &str,
        request: &FileTextsRequest,
        done: impl FnOnce(FileTexts) + 'static,
    ) {
        let mut texts = FileTexts {
            path: request.path.clone(),
            ..FileTexts::default()
        };
        let base_path = if request.old_path.is_empty() {
            request.path.clone()
        } else {
            request.old_path.clone()
        };
        if !is_safe_relative_path(&request.path) || !is_safe_relative_path(&base_path) {
            texts.error = tr!(
                "GitMessages",
                "Not a path inside the repository: %1",
                request.path
            );
            self.later(move || done(texts));
            return;
        }
        if (!request.base.is_empty() && !is_safe_revision(&request.base))
            || (!request.target.is_empty() && !is_safe_revision(&request.target))
        {
            texts.error = tr!(
                "GitMessages",
                "Not a revision: %1",
                format!("{} {}", request.base, request.target)
            );
            self.later(move || done(texts));
            return;
        }
        let o = GitOptions {
            read_only: true,
            max_output: MAX_TEXT_BYTES_OF_A_DIFF,
            ..GitOptions::default()
        };
        let client = self.clone();
        let fs = Arc::clone(self.fs());
        let folder = folder.to_string();
        let request = request.clone();
        let done: TextsDone = Box::new(done);
        if !request.target.is_empty() {
            // Both sides in git: the base's and the target's blobs.
            let with_old = {
                let client = client.clone();
                let folder = folder.clone();
                let o = o.clone();
                let request = request.clone();
                move |mut t: FileTexts, old: Vec<u8>, done: TextsDone| {
                    let a = blob(&request.target, &request.path);
                    client.git(&folder, &a, &o, move |r| {
                        t.ok = true;
                        if r.output_cut {
                            t.too_large = true;
                            t.new_exists = true;
                            done(t);
                            return;
                        }
                        t.new_exists = r.ok();
                        let new = if r.ok() { r.out } else { Vec::new() };
                        t.binary = looks_binary(&old) || looks_binary(&new);
                        if !t.binary {
                            t.old_text = brulion_qt::from_utf8(&old);
                            t.new_text = brulion_qt::from_utf8(&new);
                        }
                        done(t);
                    });
                }
            };
            if request.base.is_empty() {
                self.later(move || with_old(texts, Vec::new(), done));
                return;
            }
            client.git(&folder, &blob(&request.base, &base_path), &o, move |r| {
                if r.output_cut {
                    texts.too_large = true;
                    texts.old_exists = true;
                    texts.ok = true;
                    done(texts);
                    return;
                }
                texts.old_exists = r.ok();
                let old = if r.ok() { r.out } else { Vec::new() };
                with_old(texts, old, done);
            });
            return;
        }
        if request.base.is_empty() {
            self.later(move || done(with_work_tree(&fs, &folder, texts, Vec::new())));
            return;
        }
        client.git(
            &folder.clone(),
            &blob(&request.base, &base_path),
            &o,
            move |r| {
                if r.output_cut {
                    texts.too_large = true;
                    texts.old_exists = true;
                    texts.ok = true;
                    done(texts);
                    return;
                }
                // (Not in the base — a new file, a submodule's commit —: no old text.)
                texts.old_exists = r.ok();
                let old = if r.ok() { r.out } else { Vec::new() };
                done(with_work_tree(&fs, &folder, texts, old));
            },
        );
    }
}
