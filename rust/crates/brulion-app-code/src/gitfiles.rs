//! A file's changes staged and unstaged, conflict markers found and the commit of some files —
//! the next part of `gitcli::Client` (`src/core/gitcli/client_files.cpp`, docs/CODE-GIT.md "The
//! client"), over [`GitClient`].
//!
//! # Differences from the C++
//!
//! * A commit of chosen files (`mode` "paths", `git commit --only`) gives the message with `-m` and
//!   the pathspecs on standard input; the C++ gives the message on standard input and the
//!   pathspecs in a temporary file (a file the host would have to make).
//! * `conflict_markers` reads the files in one step (the C++ reads sixteen at a time between
//!   turns of the event loop) and cannot tell a symbolic link from a file: [`crate::host::CodeFs`]
//!   has no `lstat`.
//!
//! Also here: `file_texts` (`client.cpp`): a file's text in a revision and in the work tree, for the
//! diff view. It cannot tell a symbolic link from a file (no `lstat` in [`crate::host::CodeFs`]):
//! one is read as the file it points to.
//!
//! Not yet: `discard`, `resolve`, `apply_hunk` and its kin (`apply_lines`, `revert_hunk`,
//! `stage_hunk_of`).

use brulion_codefiles::FileStat;
use brulion_gitcli::{
    has_conflict_markers, is_safe_relative_path, is_safe_revision, is_valid_branch_name,
    looks_binary, subject_of,
};
use brulion_tr::tr;
use std::sync::Arc;

use crate::gitclient::{GitClient, Outcome, args};
use crate::runtime::{GitOptions, RunResult};

/// The biggest file whose conflict markers are looked for (the viewer's limit: 2 MiB).
const MAX_TEXT_BYTES: i64 = 2 * 1024 * 1024;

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

fn failed(message: String) -> Outcome {
    Outcome {
        message,
        ..Outcome::default()
    }
}

fn succeeded(message: String) -> Outcome {
    Outcome {
        ok: true,
        message,
        ..Outcome::default()
    }
}

fn nul_paths(paths: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for p in paths {
        out.extend(p.as_bytes());
        out.push(0);
    }
    out
}

/// The paths read as literal pathspecs from standard input (`--pathspec-from-file=-`).
fn pathspec_input(paths: &[String]) -> GitOptions {
    GitOptions {
        input: nul_paths(paths),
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

fn ro() -> GitOptions {
    GitOptions {
        read_only: true,
        ..GitOptions::default()
    }
}

fn counted(text: String, n: usize) -> String {
    text.replace("%n", &n.to_string())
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

    /// The files of `paths` (relative) that hold conflict markers (files over 2 MiB, binary or
    /// missing ones not).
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
                if !matches!(
                    brulion_codefiles::ViewerFs::stat(fs.as_ref(), &full),
                    FileStat::File { size } if size <= MAX_TEXT_BYTES
                ) {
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
    let full = format!("{}/{}", folder.trim_end_matches('/'), t.path);
    let mut new: Vec<u8> = Vec::new();
    match brulion_codefiles::ViewerFs::stat(fs.as_ref(), &full) {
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
                match brulion_codefiles::ViewerFs::read_start(
                    fs.as_ref(),
                    &full,
                    MAX_TEXT_BYTES_OF_A_DIFF as i64 + 1,
                ) {
                    Some(bytes) if bytes.len() > MAX_TEXT_BYTES_OF_A_DIFF => t.too_large = true,
                    Some(bytes) => new = bytes,
                    None => t.error = tr!("GitMessages", "The file could not be read"),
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
