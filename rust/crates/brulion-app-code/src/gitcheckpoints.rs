//! Checkpoints of the work tree (`src/core/gitcli/checkpoints.cpp`, docs/CODE-GIT.md
//! "Checkpoints"): snapshots through a temporary index, kept by `refs/brulion/checkpoints/<id>`;
//! the changes since one or between any two revisions; the work tree put back to one or an older
//! turn reverted.

use brulion_codefiles::FileStat;
use brulion_gitcli::{
    GITLINK_MODE, NumstatEntry, change_of_raw_status, is_safe_relative_path, is_safe_revision,
    is_valid_checkpoint_id, parse_diff,
};
use brulion_tr::tr;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use crate::codegit::FileChange;
use crate::gitclient::{
    GitClient, Outcome, TempDirGuard, args, failed, in_tree, nul_list, parent_of, plain_way, ro,
    stat_of, succeeded,
};
use crate::host::CodeFs;
use crate::runtime::{GitOptions, RunResult, output_lines};

/// The files that differ between two trees ([`GitClient::changes_since`],
/// [`GitClient::changes_between`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangesReport {
    pub ok: bool,
    pub error: String,
    pub changes: Vec<FileChange>,
}

/// What [`GitClient::restore`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestoreReport {
    pub ok: bool,
    pub error: String,
    /// Files written back as the checkpoint had them (changed or deleted since).
    pub restored: Vec<String>,
    /// Files added since, deleted.
    pub removed: Vec<String>,
    /// Left as they are: added since but ignored now (by the restored `.gitignore`), submodules, a
    /// path in the way that could not be cleared.
    pub kept: Vec<String>,
}

/// The checkpoint ids a repository keeps ([`GitClient::checkpoints`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckpointList {
    pub ok: bool,
    pub ids: Vec<String>,
    pub error: String,
}

type ChangesDone = Box<dyn FnOnce(ChangesReport)>;
type RestoreDone = Box<dyn FnOnce(RestoreReport)>;

/// The identity of the snapshot commits (not the user's: a repository without `user.name` still
/// gets checkpoints, and they are not the user's commits).
fn snapshot_identity() -> Vec<(String, String)> {
    vec![
        ("GIT_AUTHOR_NAME".to_string(), "Brulion".to_string()),
        (
            "GIT_AUTHOR_EMAIL".to_string(),
            "brulion@localhost".to_string(),
        ),
        ("GIT_COMMITTER_NAME".to_string(), "Brulion".to_string()),
        (
            "GIT_COMMITTER_EMAIL".to_string(),
            "brulion@localhost".to_string(),
        ),
    ]
}

/// Deletes the file (or symbolic link) `path` of the work tree: true when it is gone.
fn delete_file(fs: &Arc<dyn CodeFs>, root: &str, path: &str) -> bool {
    if !is_safe_relative_path(path) || !plain_way(fs, root, path) {
        return false;
    }
    let full = in_tree(root, path);
    if fs.is_symlink(&full) || matches!(stat_of(fs, &full), FileStat::File { .. }) {
        return fs.remove_file(&full);
    }
    stat_of(fs, &full) == FileStat::Missing
}

/// The folders on the way to `path` that are empty now, deleted (the deepest first, never the
/// work tree's own folder).
fn prune_empty_folders(fs: &Arc<dyn CodeFs>, root: &str, path: &str) {
    let mut dir = parent_of(path);
    while !dir.is_empty() {
        let full = in_tree(root, dir);
        if fs.is_symlink(&full) || stat_of(fs, &full) != FileStat::Folder {
            return;
        }
        if !fs.list_dir(&full).is_empty() {
            return;
        }
        if !fs.remove_empty_dir(&full) {
            return;
        }
        dir = parent_of(dir);
    }
}

/// `diff-tree --raw --numstat` of two trees as [`FileChange`] rows.
fn changes_of(d: &RunResult) -> ChangesReport {
    let mut r = ChangesReport::default();
    if !d.ok() {
        r.error = d.message();
        return r;
    }
    r.ok = true;
    let records = parse_diff(&d.out);
    let counts: HashMap<&str, &NumstatEntry> = records
        .numstat
        .iter()
        .map(|n| (n.path.as_str(), n))
        .collect();
    for e in &records.raw {
        let mut f = FileChange {
            path: e.path.clone(),
            old_path: e.old_path.clone(),
            change: change_of_raw_status(e.status),
            staged: false,
            unstaged: true,
            additions: -1,
            deletions: -1,
            binary: false,
            old_mode: e.old_mode,
            new_mode: e.new_mode,
        };
        if let Some(n) = counts.get(e.path.as_str()) {
            f.binary = n.binary;
            f.additions = if n.binary { -1 } else { n.additions as i32 };
            f.deletions = if n.binary { -1 } else { n.deletions as i32 };
        }
        r.changes.push(f);
    }
    r
}

fn diff_trees(
    client: GitClient,
    folder: String,
    base_tree: String,
    target_tree: String,
    done: ChangesDone,
) {
    let a = vec![
        "diff-tree".to_string(),
        "-r".to_string(),
        "-z".to_string(),
        "-M".to_string(),
        "--raw".to_string(),
        "--numstat".to_string(),
        "--no-ext-diff".to_string(),
        "--no-textconv".to_string(),
        base_tree,
        target_tree,
    ];
    client.git(&folder, &a, &ro(), move |d| done(changes_of(&d)));
}

fn changes_with_base(
    client: GitClient,
    folder: String,
    target: String,
    base_tree: String,
    done: ChangesDone,
) {
    if target.is_empty() {
        let next = client.clone();
        let dir = folder.clone();
        client.snapshot_tree(&folder, move |now, error| {
            if now.is_empty() {
                done(ChangesReport {
                    error,
                    ..ChangesReport::default()
                });
                return;
            }
            diff_trees(next, dir, base_tree, now, done);
        });
        return;
    }
    let next = client.clone();
    let dir = folder.clone();
    let verify = vec![
        "rev-parse".to_string(),
        "-q".to_string(),
        "--verify".to_string(),
        format!("{target}^{{tree}}"),
    ];
    client.git(&folder, &verify, &ro(), move |t| {
        let tree = brulion_qt::from_utf8(&t.out).trim().to_string();
        if !t.ok() || tree.is_empty() {
            let error = if t.failure.is_empty() {
                tr!("GitMessages", "There is no %1 in the repository", target)
            } else {
                t.failure
            };
            done(ChangesReport {
                error,
                ..ChangesReport::default()
            });
            return;
        }
        diff_trees(next, dir, base_tree, tree, done);
    });
}

fn restore_remove_rest(
    client: GitClient,
    folder: String,
    rest: Vec<String>,
    mut report: RestoreReport,
    done: RestoreDone,
) {
    if rest.is_empty() {
        report.ok = report.error.is_empty();
        done(report);
        return;
    }
    // Ignored now (by the .gitignore just written back): it may have been there before the
    // checkpoint, ignored — left alone.
    let mut ci = ro();
    ci.input = nul_list(&rest);
    let fs = Arc::clone(client.fs());
    client.git(
        &folder.clone(),
        &args(["check-ignore", "-z", "--stdin"]),
        &ci,
        move |ig| {
            if !ig.failure.is_empty() || (ig.exit_code != 0 && ig.exit_code != 1) {
                report.error = ig.message();
                done(report);
                return;
            }
            let mut ignored: HashSet<String> = HashSet::new();
            for p in ig.out.split(|&b| b == 0) {
                if !p.is_empty() {
                    ignored.insert(brulion_qt::from_utf8(p));
                }
            }
            for a in rest {
                if ignored.contains(&a) {
                    report.kept.push(a);
                } else if delete_file(&fs, &folder, &a) {
                    prune_empty_folders(&fs, &folder, &a);
                    report.removed.push(a);
                } else {
                    report.kept.push(a);
                }
            }
            report.ok = report.error.is_empty();
            done(report);
        },
    );
}

impl GitClient {
    /// A new id: 32 random hex digits.
    pub fn new_checkpoint_id() -> String {
        let mut raw = [0u8; 16];
        getrandom::fill(&mut raw).expect("the system's random generator failed");
        let mut id = String::with_capacity(32);
        for b in raw {
            let _ = write!(&mut id, "{b:02x}");
        }
        id
    }

    /// `refs/brulion/checkpoints/<id>`.
    pub fn checkpoint_ref(id: &str) -> String {
        format!("refs/brulion/checkpoints/{id}")
    }

    /// The work tree as a tree object, through a temporary index (`tree` "" on failure).
    pub(crate) fn snapshot_tree(
        &self,
        folder: &str,
        done: impl FnOnce(String, String) + 'static,
    ) {
        let client = self.clone();
        let folder = folder.to_string();
        self.git(
            &folder.clone(),
            &args(["rev-parse", "--path-format=absolute", "--git-path", "index"]),
            &ro(),
            move |p| {
                if !p.ok() {
                    done(String::new(), p.message());
                    return;
                }
                let temp = match TempDirGuard::new(client.fs(), "brulion-cp-") {
                    Ok(t) => t,
                    Err(err) => {
                        done(
                            String::new(),
                            tr!("GitMessages", "No temporary folder: %1", err),
                        );
                        return;
                    }
                };
                // A copy of the real index: `git add -A` then only hashes what changed since. It
                // keeps the index's time: git trusts an entry's stat only when the file is older
                // than its index — a copy made later would make a file changed in the index's own
                // second (same size) look unchanged, and the snapshot keep its old text.
                let index_path = brulion_qt::from_utf8(&p.out).trim().to_string();
                let temp_index = temp.file_path("index");
                if stat_of(client.fs(), &index_path) != FileStat::Missing
                    && !client.fs().copy_with_mtime(&index_path, &temp_index)
                {
                    let _ = client.fs().remove_file(&temp_index);
                }
                let o = GitOptions {
                    no_hooks: true,
                    env: vec![("GIT_INDEX_FILE".to_string(), temp_index)],
                    ..GitOptions::default()
                };
                let next = client.clone();
                let dir = folder.clone();
                let write_opts = o.clone();
                client.git(
                    &folder,
                    &args(["-c", "core.splitIndex=false", "add", "-A"]),
                    &o,
                    move |a| {
                        if !a.ok() {
                            drop(temp);
                            done(String::new(), a.message());
                            return;
                        }
                        next.git(
                            &dir,
                            &args(["-c", "core.splitIndex=false", "write-tree"]),
                            &write_opts,
                            move |w| {
                                let _keep = temp;
                                let tree = brulion_qt::from_utf8(&w.out).trim().to_string();
                                if !w.ok() || tree.is_empty() {
                                    done(String::new(), w.message());
                                } else {
                                    done(tree, String::new());
                                }
                            },
                        );
                    },
                );
            },
        );
    }

    /// A snapshot of the work tree kept as [`GitClient::checkpoint_ref`] (replaced when it exists).
    /// `Outcome::value`: the snapshot's commit.
    pub fn checkpoint(&self, folder: &str, id: &str, done: impl FnOnce(Outcome) + 'static) {
        if !is_valid_checkpoint_id(id) {
            let id = id.to_string();
            self.later(move || {
                done(failed(tr!(
                    "GitMessages",
                    "Not a checkpoint's id: %1",
                    id
                )))
            });
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let id = id.to_string();
        self.snapshot_tree(&folder.clone(), move |tree, error| {
            if tree.is_empty() {
                done(failed(error));
                return;
            }
            let next = client.clone();
            let dir = folder.clone();
            client.git(
                &folder,
                &args(["rev-parse", "-q", "--verify", "HEAD^{commit}"]),
                &ro(),
                move |h| {
                    let parent = if h.ok() {
                        brulion_qt::from_utf8(&h.out).trim().to_string()
                    } else {
                        String::new()
                    };
                    let mut a = vec![
                        "commit-tree".to_string(),
                        "--no-gpg-sign".to_string(),
                        tree,
                    ];
                    if !parent.is_empty() {
                        a.push("-p".to_string());
                        a.push(parent);
                    }
                    a.push("-m".to_string());
                    a.push(format!("Brulion checkpoint {id}"));
                    let c = GitOptions {
                        no_hooks: true,
                        env: snapshot_identity(),
                        ..GitOptions::default()
                    };
                    let last = next.clone();
                    let place = dir.clone();
                    next.git(&dir, &a, &c, move |commit| {
                        let oid = brulion_qt::from_utf8(&commit.out).trim().to_string();
                        if !commit.ok() || oid.is_empty() {
                            done(failed(commit.message()));
                            return;
                        }
                        let u = GitOptions {
                            no_hooks: true,
                            ..GitOptions::default()
                        };
                        let ref_args = vec![
                            "update-ref".to_string(),
                            "-m".to_string(),
                            "Brulion checkpoint".to_string(),
                            Self::checkpoint_ref(&id),
                            oid.clone(),
                        ];
                        last.git(&place, &ref_args, &u, move |ref_res| {
                            done(Outcome {
                                ok: ref_res.ok(),
                                message: if ref_res.ok() {
                                    tr!("GitMessages", "Checkpoint made")
                                } else {
                                    ref_res.message()
                                },
                                value: oid,
                                ..Outcome::default()
                            });
                        });
                    });
                },
            );
        });
    }

    /// The files that differ between the checkpoint and the work tree now (renames found), with
    /// lines added / deleted.
    pub fn changes_since(
        &self,
        folder: &str,
        id: &str,
        done: impl FnOnce(ChangesReport) + 'static,
    ) {
        if !is_valid_checkpoint_id(id) {
            let id = id.to_string();
            self.later(move || {
                done(ChangesReport {
                    error: tr!("GitMessages", "Not a checkpoint's id: %1", id),
                    ..ChangesReport::default()
                })
            });
            return;
        }
        self.changes_between(folder, &Self::checkpoint_ref(id), "", done);
    }

    /// The changes between `base` ("" the empty tree) and `target` ("" the work tree now —
    /// untracked files too, through a snapshot tree as [`GitClient::changes_since`] — else a
    /// revision): renames found, lines added / deleted.
    pub fn changes_between(
        &self,
        folder: &str,
        base: &str,
        target: &str,
        done: impl FnOnce(ChangesReport) + 'static,
    ) {
        if (!base.is_empty() && !is_safe_revision(base))
            || (!target.is_empty() && !is_safe_revision(target))
        {
            let bad = if base.is_empty() || is_safe_revision(base) {
                target.to_string()
            } else {
                base.to_string()
            };
            self.later(move || {
                done(ChangesReport {
                    error: tr!("GitMessages", "Not a revision: %1", bad),
                    ..ChangesReport::default()
                })
            });
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let target = target.to_string();
        let done: ChangesDone = Box::new(done);
        if base.is_empty() {
            // The empty tree (of this repository's hash: SHA-1 or SHA-256), not written anywhere.
            let next = client.clone();
            let dir = folder.clone();
            client.git(
                &folder,
                &args(["hash-object", "-t", "tree", "--stdin"]),
                &ro(),
                move |e| {
                    let empty = brulion_qt::from_utf8(&e.out).trim().to_string();
                    if !e.ok() || empty.is_empty() {
                        done(ChangesReport {
                            error: e.message(),
                            ..ChangesReport::default()
                        });
                        return;
                    }
                    changes_with_base(next, dir, target, empty, done);
                },
            );
            return;
        }
        let checkpoint = base.starts_with(&Self::checkpoint_ref(""));
        let base_owned = base.to_string();
        let verify = vec![
            "rev-parse".to_string(),
            "-q".to_string(),
            "--verify".to_string(),
            format!("{base}^{{tree}}"),
        ];
        let next = client.clone();
        let dir = folder.clone();
        client.git(&folder, &verify, &ro(), move |c| {
            let tree = brulion_qt::from_utf8(&c.out).trim().to_string();
            if !c.ok() || tree.is_empty() {
                let error = if !c.failure.is_empty() {
                    c.failure
                } else if checkpoint {
                    tr!("GitMessages", "The checkpoint does not exist")
                } else {
                    tr!(
                        "GitMessages",
                        "There is no %1 in the repository",
                        base_owned
                    )
                };
                done(ChangesReport {
                    error,
                    ..ChangesReport::default()
                });
                return;
            }
            changes_with_base(next, dir, target, tree, done);
        });
    }

    /// The work tree without what `base` → `target` changed (both revisions: an older turn's
    /// checkpoints): the reverse of their diff applied to the work tree (`git apply -R`, all or
    /// nothing — a file changed since in the same lines refuses it). Index, HEAD untouched.
    pub fn revert_between(
        &self,
        folder: &str,
        base: &str,
        target: &str,
        done: impl FnOnce(Outcome) + 'static,
    ) {
        if !is_safe_revision(base) || !is_safe_revision(target) {
            self.later(move || done(failed(tr!("GitMessages", "Not a revision to revert"))));
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let diff_args = vec![
            "diff-tree".to_string(),
            "-r".to_string(),
            "-p".to_string(),
            "--binary".to_string(),
            "--no-renames".to_string(),
            "--no-ext-diff".to_string(),
            "--no-textconv".to_string(),
            "--no-color".to_string(),
            base.to_string(),
            target.to_string(),
        ];
        self.git(&folder.clone(), &diff_args, &ro(), move |d| {
            if !d.ok() {
                done(failed(d.message()));
                return;
            }
            if d.out.iter().all(|&b| brulion_qt::ascii_space(b)) {
                done(succeeded(tr!(
                    "GitMessages",
                    "Nothing to revert: the turn changed no file"
                )));
                return;
            }
            let a = GitOptions {
                no_hooks: true,
                input: d.out,
                ..GitOptions::default()
            };
            client.git(
                &folder,
                &args(["apply", "-R", "--whitespace=nowarn", "-"]),
                &a,
                move |r| {
                    done(if r.ok() {
                        succeeded(tr!("GitMessages", "Reverted the turn's changes"))
                    } else {
                        failed(tr!(
                            "GitMessages",
                            "The files changed since in the same places, so the turn cannot be taken out alone: %1",
                            r.message()
                        ))
                    });
                },
            );
        });
    }

    /// The work tree back to the checkpoint: changed and deleted files written back, files added
    /// since deleted (with folders left empty) — not ignored ones, not submodules. The index,
    /// HEAD and the branches stay as they are.
    pub fn restore(&self, folder: &str, id: &str, done: impl FnOnce(RestoreReport) + 'static) {
        if !is_valid_checkpoint_id(id) {
            let id = id.to_string();
            self.later(move || {
                done(RestoreReport {
                    error: tr!("GitMessages", "Not a checkpoint's id: %1", id),
                    ..RestoreReport::default()
                })
            });
            return;
        }
        let client = self.clone();
        let folder = folder.to_string();
        let done: RestoreDone = Box::new(done);
        let verify = vec![
            "rev-parse".to_string(),
            "-q".to_string(),
            "--verify".to_string(),
            format!("{}^{{tree}}", Self::checkpoint_ref(id)),
        ];
        self.git(&folder.clone(), &verify, &ro(), move |c| {
            let base = brulion_qt::from_utf8(&c.out).trim().to_string();
            if !c.ok() || base.is_empty() {
                done(RestoreReport {
                    error: if c.failure.is_empty() {
                        tr!("GitMessages", "The checkpoint does not exist")
                    } else {
                        c.failure
                    },
                    ..RestoreReport::default()
                });
                return;
            }
            let next = client.clone();
            let dir = folder.clone();
            client.snapshot_tree(&folder, move |now, error| {
                if now.is_empty() {
                    done(RestoreReport {
                        error,
                        ..RestoreReport::default()
                    });
                    return;
                }
                let diff = vec![
                    "diff-tree".to_string(),
                    "-r".to_string(),
                    "-z".to_string(),
                    "--no-renames".to_string(),
                    "--raw".to_string(),
                    base.clone(),
                    now,
                ];
                let after = next.clone();
                let place = dir.clone();
                next.git(&dir, &diff, &ro(), move |d| {
                    let mut report = RestoreReport::default();
                    if !d.ok() {
                        report.error = d.message();
                        done(report);
                        return;
                    }
                    // What to write back (changed or deleted since) and what to delete (added
                    // since); submodules stay as they are.
                    let mut restore_paths: Vec<String> = Vec::new();
                    let mut added: Vec<String> = Vec::new();
                    for e in parse_diff(&d.out).raw {
                        if !is_safe_relative_path(&e.path) {
                            report.kept.push(e.path);
                            continue;
                        }
                        if e.status == 'A' {
                            if e.new_mode == GITLINK_MODE {
                                report.kept.push(e.path);
                            } else {
                                added.push(e.path);
                            }
                        } else if e.old_mode == GITLINK_MODE || e.new_mode == GITLINK_MODE {
                            report.kept.push(e.path);
                        } else {
                            restore_paths.push(e.path);
                        }
                    }
                    // Files added since that stand where a file comes back: a file where a folder
                    // was ("x" over "x/inner"), files in a folder where a file was.
                    let mut blockers: HashSet<String> = HashSet::new();
                    for a in &added {
                        let a_slash = format!("{a}/");
                        for p in &restore_paths {
                            if p.starts_with(&a_slash) || a.starts_with(&format!("{p}/")) {
                                blockers.insert(a.clone());
                                break;
                            }
                        }
                    }
                    let fs = Arc::clone(after.fs());
                    let mut rest: Vec<String> = Vec::new();
                    for a in added {
                        if !blockers.contains(&a) {
                            rest.push(a);
                            continue;
                        }
                        if delete_file(&fs, &place, &a) {
                            report.removed.push(a);
                        } else {
                            report.kept.push(a);
                        }
                    }
                    for a in &report.removed {
                        prune_empty_folders(&fs, &place, a);
                    }
                    // A folder still where a file comes back (it holds ignored files): left.
                    let mut writable: Vec<String> = Vec::new();
                    for p in restore_paths {
                        let full = in_tree(&place, &p);
                        if !plain_way(&fs, &place, &p)
                            || (!fs.is_symlink(&full) && stat_of(&fs, &full) == FileStat::Folder)
                        {
                            report.kept.push(p);
                        } else {
                            writable.push(p);
                        }
                    }
                    if writable.is_empty() {
                        restore_remove_rest(after, place, rest, report, done);
                        return;
                    }
                    // The checkpoint's files written out of a temporary index of its tree: the
                    // real index is not read or written.
                    let temp = match TempDirGuard::new(&fs, "brulion-restore-") {
                        Ok(t) => t,
                        Err(err) => {
                            report.error = tr!("GitMessages", "No temporary folder: %1", err);
                            done(report);
                            return;
                        }
                    };
                    let t = GitOptions {
                        no_hooks: true,
                        env: vec![("GIT_INDEX_FILE".to_string(), temp.file_path("index"))],
                        ..GitOptions::default()
                    };
                    let last = after.clone();
                    let work = place.clone();
                    let co_opts = t.clone();
                    after.git(
                        &place,
                        &["read-tree".to_string(), base],
                        &t,
                        move |rt| {
                            if !rt.ok() {
                                drop(temp);
                                report.error = rt.message();
                                done(report);
                                return;
                            }
                            let mut co = co_opts;
                            co.input = nul_list(&writable);
                            let fin = last.clone();
                            let dir2 = work.clone();
                            last.git(
                                &work,
                                &args(["checkout-index", "-f", "-z", "--stdin"]),
                                &co,
                                move |out| {
                                    drop(temp);
                                    if !out.ok() {
                                        report.error = out.message();
                                    }
                                    report.restored = writable;
                                    restore_remove_rest(fin, dir2, rest, report, done);
                                },
                            );
                        },
                    );
                });
            });
        });
    }

    /// The refs of these checkpoints deleted (their objects go with git's next gc).
    pub fn drop_checkpoints(
        &self,
        folder: &str,
        ids: &[String],
        done: impl FnOnce(Outcome) + 'static,
    ) {
        let mut input = Vec::new();
        for id in ids {
            if is_valid_checkpoint_id(id) {
                input.extend_from_slice(b"delete ");
                input.extend_from_slice(Self::checkpoint_ref(id).as_bytes());
                input.push(b'\n');
            }
        }
        if input.is_empty() {
            self.later(move || {
                done(Outcome {
                    ok: true,
                    ..Outcome::default()
                })
            });
            return;
        }
        let o = GitOptions {
            no_hooks: true,
            input,
            ..GitOptions::default()
        };
        self.git(folder, &args(["update-ref", "--stdin"]), &o, move |r| {
            done(if r.ok() {
                succeeded(tr!("GitMessages", "Checkpoints deleted"))
            } else {
                failed(r.message())
            });
        });
    }

    /// The ids of the checkpoints the repository keeps.
    pub fn checkpoints(&self, folder: &str, done: impl FnOnce(CheckpointList) + 'static) {
        self.git(
            folder,
            &args(["for-each-ref", "--format=%(refname)", "refs/brulion/checkpoints/"]),
            &ro(),
            move |r| {
                if !r.ok() {
                    done(CheckpointList {
                        error: r.message(),
                        ..CheckpointList::default()
                    });
                    return;
                }
                let prefix = Self::checkpoint_ref("");
                let ids = output_lines(&r.out)
                    .into_iter()
                    .filter_map(|line| line.strip_prefix(&prefix).map(str::to_string))
                    .collect();
                done(CheckpointList {
                    ok: true,
                    ids,
                    error: String::new(),
                });
            },
        );
    }
}
