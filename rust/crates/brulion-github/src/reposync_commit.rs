//! RepoSync's commits and proposals (pull requests); pulling is [`crate::reposync`]
//! (`reposync_commit.cpp`).

use std::collections::HashSet;
use std::rc::Rc;

use brulion_sync::{Callback, decode_sync_text, parse_brulion_conflict};
use brulion_vault::types::VaultPath;

use crate::client::{
    ErrorCode, FileChange, GitHubError, NewTreeEntry, PullRequest, Repository, object_of,
};
use crate::gitobjects::{EXECUTABLE_MODE, FILE_MODE, blob_sha};
use crate::reposync::{
    Blob, CONFLICT_DEVICE, Core, INLINE_TEXT_LIMIT, Operation, PROPOSAL_KEY, Proposal,
    REPOSITORY_KEY, RunRc, alive, stamp_of, start_pull,
};

/// UTF-8 text without a byte order mark or NUL, small enough: inline in the new tree (GitHub
/// writes the string as the blob). Everything else is uploaded as a blob, byte for byte.
fn inlineable(bytes: &[u8]) -> bool {
    bytes.len() as i64 <= INLINE_TEXT_LIMIT
        && !bytes.starts_with(b"\xEF\xBB\xBF")
        && !bytes.contains(&0)
        && decode_sync_text(bytes).is_some()
}

pub(crate) fn commit(
    core: &Rc<Core>,
    message: &str,
    paths: &[String],
    done: Callback<crate::reposync::CommitReport>,
) {
    let text = message.trim();
    queue_commit(
        core,
        Operation::Commit,
        if text.is_empty() {
            "Update from Brulion"
        } else {
            text
        },
        "",
        "",
        paths,
        done,
    );
}

pub(crate) fn propose(
    core: &Rc<Core>,
    title: &str,
    body: &str,
    paths: &[String],
    done: Callback<crate::reposync::CommitReport>,
) {
    let heading = if title.trim().is_empty() {
        "Changes from Brulion"
    } else {
        title.trim()
    };
    let text = body.trim();
    let message = if text.is_empty() {
        heading.to_owned()
    } else {
        format!("{heading}\n\n{text}")
    };
    queue_commit(
        core,
        Operation::Propose,
        &message,
        heading,
        text,
        paths,
        done,
    );
}

fn queue_commit(
    core: &Rc<Core>,
    operation: Operation,
    message: &str,
    title: &str,
    body: &str,
    paths: &[String],
    done: Callback<crate::reposync::CommitReport>,
) {
    let Some(run) = core.begin_run(operation) else {
        let report = crate::reposync::CommitReport {
            refused: "busy".to_owned(),
            ..Default::default()
        };
        core.post_task(Box::new(move || done(report)));
        return;
    };
    {
        let mut r = run.borrow_mut();
        r.commit_done = Some(Box::new(move |report| done(report.clone())));
        r.message = message.to_owned();
        r.title = title.to_owned();
        r.body = body.to_owned();
        r.paths = paths.to_vec();
    }
    let weak = Rc::downgrade(core);
    core.post_task(Box::new(move || {
        if let Some(core) = weak.upgrade() {
            if run.borrow().generation == core.generation.get() {
                start_commit(&core, &run);
            }
        }
    }));
}

fn start_commit(core: &Rc<Core>, run: &RunRc) {
    let has_token = core.client().is_some_and(|c| c.has_token());
    if !has_token {
        // Without a token GitHub takes no commit: said before anything is asked.
        run.borrow_mut().commit.refused = "no-token".to_owned();
        report_commit(core, run);
        return;
    }
    // A host that writes no trees makes no proposals (they are merge commits of a branch of
    // theirs).
    let writes_trees = core.client().is_none_or(|c| c.writes_trees());
    if run.borrow().operation == Operation::Propose && !writes_trees {
        run.borrow_mut().commit.refused = "unsupported".to_owned();
        report_commit(core, run);
        return;
    }
    // Always on the branch's newest version: a pull first (end_pull continues here).
    start_pull(core, run);
}

fn store_repository(core: &Rc<Core>, repository: &Repository) {
    let Some(store) = core.store() else {
        return;
    };
    store.borrow_mut().set(
        REPOSITORY_KEY,
        object_of(vec![
            ("defaultBranch", repository.default_branch.as_str().into()),
            ("private", repository.is_private.into()),
            ("fork", repository.is_fork.into()),
            ("archived", repository.archived.into()),
            ("permissionsKnown", repository.permissions_known.into()),
            ("canPush", repository.can_push.into()),
            ("url", repository.html_url.to_display_string().into()),
        ]),
    );
    core.emit_state_changed();
}

pub(crate) fn after_pull_for_commit(core: &Rc<Core>, run: &RunRc) {
    {
        let mut r = run.borrow_mut();
        r.commit.pull = r.pull.clone();
        if r.pull.failed() {
            r.commit.refused = r.pull.refused.clone();
            drop(r);
            report_commit(core, run);
            return;
        }
        if !r.pull.errors.is_empty() {
            // A file that could not be brought up to date must not be committed over GitHub's
            // newer one.
            r.commit.refused = "pull-incomplete".to_owned();
            drop(r);
            report_commit(core, run);
            return;
        }
    }
    if run.borrow().operation == Operation::Propose {
        check_proposal(core, run);
        return;
    }
    if !select_targets(core, run) {
        return;
    }
    core.emit_progress("commit", 0, 0);
    let Some(client) = core.client() else {
        return;
    };
    let repo = core.link().repo;
    let run = run.clone();
    client.repository(
        &repo,
        Box::new(move |error, repository| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.is_error() {
                fail_commit(&core, &run, error);
                return;
            }
            store_repository(&core, &repository);
            if (repository.permissions_known && !repository.can_push) || repository.archived {
                run.borrow_mut().commit.refused = "read-only".to_owned();
                report_commit(&core, &run);
                return;
            }
            let first = {
                let mut r = run.borrow_mut();
                r.target = core.link().repo;
                r.default_branch = repository.default_branch.clone();
                r.state.commit.is_empty()
            };
            if first {
                commit_first_file(&core, &run);
                return;
            }
            let run2 = run.clone();
            prepare_entries(
                &core,
                &run,
                Rc::new(move || {
                    if let Some(core) = alive(&run2) {
                        write_commit(&core, &run2);
                    }
                }),
            );
        }),
    );
}

fn select_targets(core: &Rc<Core>, run: &RunRc) -> bool {
    let Some(vault) = core.vault() else {
        return false;
    };
    let mut unknown = HashSet::new();
    let local = core.local_shas(Some(&mut unknown));
    let changes = core.local_changes();
    let (paths, proposal_files) = {
        let mut r = run.borrow_mut();
        r.unknown = unknown;
        r.local = local;
        r.commit.conflicts_pending.clear();
        r.targets.clear();
        (
            r.paths.clone(),
            r.proposal
                .as_ref()
                .map(|p| p.files.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default(),
        )
    };
    let mut wanted: HashSet<VaultPath> = paths.iter().cloned().collect();
    // Updating a proposal: every file it changes goes along (its version here).
    wanted.extend(proposal_files);
    // Files whose GitHub version waits in a conflict copy: merged first, or the commit would
    // replace GitHub's change with this device's version.
    let mut waiting: HashSet<VaultPath> = HashSet::new();
    let files = vault.borrow().files();
    for file in files {
        if let Some(copy) = parse_brulion_conflict(&file.path) {
            if copy.device == CONFLICT_DEVICE {
                waiting.insert(copy.original);
            }
        }
    }
    {
        let mut r = run.borrow_mut();
        for change in changes {
            if !paths.is_empty() && !wanted.contains(&change.path) {
                continue;
            }
            if waiting.contains(&change.path) {
                r.commit.conflicts_pending.push(change.path.clone());
            }
            r.targets.push(change.path);
        }
        if !r.commit.conflicts_pending.is_empty() {
            r.commit.refused = "conflicts".to_owned();
            drop(r);
            report_commit(core, run);
            return false;
        }
        if r.targets.is_empty() {
            r.commit.nothing_to_commit = true;
            drop(r);
            report_commit(core, run);
            return false;
        }
        let any_left = r
            .state
            .files
            .keys()
            .any(|path| r.local.contains_key(path) || r.unknown.contains(path));
        if r.state.files.len() >= 2 && !any_left {
            // Every file pulled before is gone here: a lost storage, not a wish to empty the
            // folder.
            r.commit.refused = "local-empty".to_owned();
            drop(r);
            report_commit(core, run);
            return false;
        }
    }
    true
}

fn commit_first_file(core: &Rc<Core>, run: &RunRc) {
    // An empty repository: the Git database API writes nothing into it, the contents API makes
    // its first commit. The first new file goes that way, the others in a commit after it.
    let first = {
        let r = run.borrow();
        r.targets.iter().find(|p| r.local.contains_key(*p)).cloned()
    };
    let Some(first) = first else {
        run.borrow_mut().commit.nothing_to_commit = true;
        report_commit(core, run);
        return;
    };
    let (Some(vault), Some(client)) = (core.vault(), core.client()) else {
        return;
    };
    let bytes = vault.borrow_mut().read_binary(&first);
    let Some(bytes) = bytes else {
        let message = vault.borrow().error_string().to_owned();
        run.borrow_mut().commit.error = GitHubError::make(ErrorCode::Validation, &message, 0);
        report_commit(core, run);
        return;
    };
    let link = core.link();
    let (default_branch, message) = {
        let r = run.borrow();
        (r.default_branch.clone(), r.message.clone())
    };
    let branch = if default_branch.is_empty() || default_branch == link.branch {
        String::new()
    } else {
        link.branch.clone()
    };
    let sha = blob_sha(&bytes);
    let run = run.clone();
    client.put_file(
        &link.repo,
        &link.repo_path(&first),
        &branch,
        &message,
        &bytes,
        Box::new(move |error, _| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.is_error() {
                fail_commit(&core, &run, error);
                return;
            }
            let Some(client) = core.client() else {
                return;
            };
            let link = core.link();
            client.branch(
                &link.repo,
                &link.branch,
                "",
                Box::new(move |head_error, head, _| {
                    let Some(core) = alive(&run) else {
                        return;
                    };
                    if head_error.is_error() {
                        fail_commit(&core, &run, head_error);
                        return;
                    }
                    let (state, no_targets_left) = {
                        let mut r = run.borrow_mut();
                        r.state.commit = head.commit.clone();
                        r.state.tree = head.tree.clone();
                        r.state.files.insert(first.clone(), sha);
                        r.state.empty_repository = false;
                        r.state.folder_missing = false;
                        r.state.complete = true;
                        r.first_committed.push(first.clone());
                        r.targets.retain(|p| *p != first);
                        (r.state.clone(), r.targets.is_empty())
                    };
                    core.save_state(&state);
                    if no_targets_left {
                        after_committed(&core, &run, &head.commit, &head.tree);
                        return;
                    }
                    let run2 = run.clone();
                    prepare_entries(
                        &core,
                        &run,
                        Rc::new(move || {
                            if let Some(core) = alive(&run2) {
                                write_commit(&core, &run2);
                            }
                        }),
                    );
                }),
            );
        }),
    );
}

/// One target into the commit's entries (when it differs from the version pulled).
fn add_entry(core: &Rc<Core>, run: &RunRc, path: &VaultPath) {
    let (base, name, executable) = {
        let r = run.borrow();
        (
            r.state.files.get(path).cloned().unwrap_or_default(),
            r.state
                .names
                .get(path)
                .cloned()
                .unwrap_or_else(|| path.clone()),
            r.state.executable.contains(path),
        )
    };
    let Some(current) = core.local_sha(path) else {
        return; // unreadable here (left out)
    };
    if current == base {
        return; // the same as GitHub's
    }
    let mut entry = NewTreeEntry::new(core.link().repo_path(&name));
    let mode = if executable {
        EXECUTABLE_MODE
    } else {
        FILE_MODE
    };
    entry.mode = mode.to_owned();
    run.borrow_mut()
        .bases
        .insert(entry.path.clone(), base.clone());
    if current.is_empty() {
        if base.is_empty() {
            return;
        }
        let mut r = run.borrow_mut();
        r.entries.push(entry); // removed here
        r.new_shas.insert(path.clone(), String::new());
        r.commit.committed.push(path.clone());
        return;
    }
    let Some(vault) = core.vault() else {
        return;
    };
    let bytes = vault.borrow_mut().read_binary(path);
    let Some(bytes) = bytes else {
        return;
    };
    let sha = blob_sha(&bytes);
    let mut r = run.borrow_mut();
    if inlineable(&bytes) {
        entry.content = Some(bytes);
    } else {
        let index = r.entries.len();
        r.blobs.push(Blob {
            entry: index,
            bytes,
            sha: sha.clone(),
        });
    }
    r.entries.push(entry);
    r.new_shas.insert(path.clone(), sha);
    r.commit.committed.push(path.clone());
}

fn prepare_entries(core: &Rc<Core>, run: &RunRc, then: Rc<dyn Fn()>) {
    let targets = {
        let mut r = run.borrow_mut();
        r.entries.clear();
        r.blobs.clear();
        r.next_blob = 0;
        r.active_blobs = 0;
        r.new_shas.clear();
        r.bases.clear();
        r.commit.committed = r.first_committed.clone();
        r.targets.clone()
    };
    for path in &targets {
        add_entry(core, run, path);
    }
    let (empty, first_committed, commit, tree) = {
        let r = run.borrow();
        (
            r.entries.is_empty(),
            !r.first_committed.is_empty(),
            r.state.commit.clone(),
            r.state.tree.clone(),
        )
    };
    if empty {
        if first_committed {
            after_committed(core, run, &commit, &tree);
            return;
        }
        run.borrow_mut().commit.nothing_to_commit = true;
        report_commit(core, run);
        return;
    }
    if !core.client().is_none_or(|c| c.writes_trees()) {
        commit_without_trees(core, run);
        return;
    }
    upload_blobs(core, run, then);
}

/// prepare_entries's files as one `RepoHost::commit_files()` (a host that writes no trees).
fn commit_without_trees(core: &Rc<Core>, run: &RunRc) {
    // Every entry as a file of one commit: its text inline, a larger or binary one's bytes too.
    let (changes, target, parent, message) = {
        let r = run.borrow();
        let mut changes = Vec::new();
        for (i, e) in r.entries.iter().enumerate() {
            let mut change = FileChange {
                path: e.path.clone(),
                bytes: e.content.clone().unwrap_or_default(),
                removed: false,
                mode: e.mode.clone(),
                base: r.bases.get(&e.path).cloned().unwrap_or_default(),
            };
            match r.blobs.iter().find(|b| b.entry == i) {
                Some(blob) => change.bytes = blob.bytes.clone(),
                None if e.is_deletion() => change.removed = true,
                None => {}
            }
            changes.push(change);
        }
        (
            changes,
            r.target.clone(),
            r.state.commit.clone(),
            r.message.clone(),
        )
    };
    core.emit_progress("commit", 0, 0);
    let Some(client) = core.client() else {
        return;
    };
    let branch = core.link().branch;
    let run = run.clone();
    client.commit_files(
        &target,
        &branch,
        &parent,
        &changes,
        &message,
        Box::new(move |error, made| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.code == ErrorCode::NotFastForward && run.borrow().attempts < 1 {
                // Someone pushed meanwhile: their version pulled (and merged) first.
                run.borrow_mut().attempts += 1;
                start_pull(&core, &run);
                return;
            }
            if error.is_error() {
                fail_commit(&core, &run, error);
                return;
            }
            after_committed(&core, &run, &made.commit, &made.tree);
        }),
    );
}

fn upload_blobs(core: &Rc<Core>, run: &RunRc, then: Rc<dyn Fn()>) {
    let Some(client) = core.client() else {
        return;
    };
    let total = run.borrow().blobs.len();
    loop {
        let next = {
            let mut r = run.borrow_mut();
            if r.commit.error.is_error()
                || r.active_blobs >= core.concurrency.get()
                || r.next_blob >= total
            {
                None
            } else {
                let index = r.next_blob;
                r.next_blob += 1;
                r.active_blobs += 1;
                let blob = &r.blobs[index];
                Some((
                    index,
                    blob.entry,
                    blob.bytes.clone(),
                    blob.sha.clone(),
                    r.target.clone(),
                ))
            }
        };
        let Some((index, entry, bytes, expected, target)) = next else {
            break;
        };
        core.emit_progress("upload", index as i32, total as i32);
        let run2 = run.clone();
        let then2 = then.clone();
        client.create_blob(
            &target,
            &bytes,
            Box::new(move |error, sha| {
                let Some(core) = alive(&run2) else {
                    return;
                };
                {
                    let mut r = run2.borrow_mut();
                    r.active_blobs -= 1;
                    if error.is_error() {
                        if !r.commit.error.is_error() {
                            r.commit.error = error;
                        }
                    } else if sha != expected {
                        if !r.commit.error.is_error() {
                            r.commit.error = GitHubError::make(
                                ErrorCode::Integrity,
                                &format!("GitHub stored blob {sha}, not {expected}"),
                                0,
                            );
                        }
                    } else {
                        r.entries[entry].sha = Some(sha);
                    }
                }
                upload_blobs(&core, &run2, then2);
            }),
        );
    }
    let (active, error, all_started) = {
        let r = run.borrow();
        (r.active_blobs, r.commit.error.clone(), r.next_blob >= total)
    };
    if active > 0 {
        return; // the last answer goes on
    }
    if error.is_error() {
        fail_commit(core, run, error);
        return;
    }
    if all_started {
        then();
    }
}

fn write_commit(core: &Rc<Core>, run: &RunRc) {
    core.emit_progress("commit", 0, 0);
    let Some(client) = core.client() else {
        return;
    };
    let (target, base_tree, entries, message, parent) = {
        let r = run.borrow();
        (
            r.target.clone(),
            r.state.tree.clone(),
            r.entries.clone(),
            r.message.clone(),
            r.state.commit.clone(),
        )
    };
    let run = run.clone();
    let target2 = target.clone();
    client.create_tree(
        &target,
        &base_tree,
        &entries,
        Box::new(move |error, tree| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.is_error() {
                fail_commit(&core, &run, error);
                return;
            }
            let Some(client) = core.client() else {
                return;
            };
            let tree2 = tree.clone();
            client.create_commit(
                &target2,
                &message,
                &tree,
                &[parent],
                Box::new(move |commit_error, commit| {
                    let Some(core) = alive(&run) else {
                        return;
                    };
                    if commit_error.is_error() {
                        fail_commit(&core, &run, commit_error);
                        return;
                    }
                    move_branch(&core, &run, &commit, &tree2);
                }),
            );
        }),
    );
}

fn move_branch(core: &Rc<Core>, run: &RunRc, commit: &str, tree: &str) {
    let Some(client) = core.client() else {
        return;
    };
    let link = core.link();
    let run = run.clone();
    let (commit, tree) = (commit.to_owned(), tree.to_owned());
    client.update_branch(
        &link.repo,
        &link.branch,
        &commit.clone(),
        Box::new(move |error| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.code == ErrorCode::NotFastForward && run.borrow().attempts < 1 {
                // Someone pushed meanwhile: their version pulled (and merged), the commit made
                // again.
                run.borrow_mut().attempts += 1;
                start_pull(&core, &run);
                return;
            }
            if error.is_error() {
                fail_commit(&core, &run, error);
                return;
            }
            after_committed(&core, &run, &commit, &tree);
        }),
    );
}

fn after_committed(core: &Rc<Core>, run: &RunRc, commit: &str, tree: &str) {
    let state = {
        let mut guard = run.borrow_mut();
        let r = &mut *guard;
        r.state.commit = commit.to_owned();
        r.state.tree = tree.to_owned();
        // The folder's tree changed with the commit; the branch's next answer has a new ETag.
        r.state.folder_tree.clear();
        r.state.etag.clear();
        r.state.folder_missing = false;
        r.state.empty_repository = false;
        for (path, sha) in &r.new_shas {
            if sha.is_empty() {
                r.state.files.remove(path);
            } else {
                r.state.files.insert(path.clone(), sha.clone());
            }
        }
        r.state.clone()
    };
    core.save_state(&state);
    {
        let mut r = run.borrow_mut();
        r.commit.commit = commit.to_owned();
        if r.commit.committed.is_empty() {
            r.commit.committed = r.first_committed.clone();
        }
    }
    report_commit(core, run);
}

// ---- Proposals ------------------------------------------------------------------------------

fn new_proposal(core: &Rc<Core>, run: &RunRc) {
    run.borrow_mut().proposal = None;
    if select_targets(core, run) {
        new_proposal_head(core, run);
    }
}

fn check_proposal(core: &Rc<Core>, run: &RunRc) {
    let open = core.proposal();
    let Some(open) = open.filter(Proposal::is_open) else {
        new_proposal(core, run);
        return;
    };
    // Still open on GitHub? A merged or closed one is not updated: a new one starts.
    core.emit_progress("proposal", 0, 0);
    let Some(client) = core.client() else {
        return;
    };
    let repo = core.link().repo;
    let run = run.clone();
    client.pull_request(
        &repo,
        open.number,
        Box::new(move |error, pr: PullRequest| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.is_error() && error.code != ErrorCode::NotFound {
                fail_commit(&core, &run, error);
                return;
            }
            if error.is_error() || pr.merged || pr.state != "open" {
                let mut ended = open.clone();
                ended.state = if error.is_error() {
                    "closed".to_owned()
                } else if pr.merged {
                    "merged".to_owned()
                } else {
                    pr.state.clone()
                };
                if let Some(store) = core.store() {
                    store.borrow_mut().set(PROPOSAL_KEY, ended.to_json());
                }
                core.emit_state_changed();
                new_proposal(&core, &run);
                return;
            }
            {
                let mut r = run.borrow_mut();
                r.target = open.head.clone();
                r.proposal = Some(open);
            }
            if select_targets(&core, &run) {
                let run2 = run.clone();
                prepare_entries(
                    &core,
                    &run,
                    Rc::new(move || {
                        if let Some(core) = alive(&run2) {
                            write_proposal(&core, &run2);
                        }
                    }),
                );
            }
        }),
    );
}

fn proposal_then(run: &RunRc) -> Rc<dyn Fn()> {
    let run = run.clone();
    Rc::new(move || {
        if let Some(core) = alive(&run) {
            write_proposal(&core, &run);
        }
    })
}

fn new_proposal_head(core: &Rc<Core>, run: &RunRc) {
    core.emit_progress("fork", 0, 0);
    let Some(client) = core.client() else {
        return;
    };
    let repo = core.link().repo;
    let run = run.clone();
    client.repository(
        &repo,
        Box::new(move |error, repository| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.is_error() {
                fail_commit(&core, &run, error);
                return;
            }
            store_repository(&core, &repository);
            if repository.can_push && !repository.archived {
                // A branch of the repository itself.
                run.borrow_mut().target = core.link().repo;
                prepare_entries(&core, &run, proposal_then(&run));
                return;
            }
            // No push: a branch of the user's fork (GitHub answers with the existing one, if
            // any).
            let Some(client) = core.client() else {
                return;
            };
            let repo = core.link().repo;
            client.create_fork(
                &repo,
                Box::new(move |fork_error, fork| {
                    let Some(core) = alive(&run) else {
                        return;
                    };
                    if fork_error.is_error() {
                        fail_commit(&core, &run, fork_error);
                        return;
                    }
                    {
                        let mut r = run.borrow_mut();
                        r.target = fork.id.clone();
                        r.commit.forked = true;
                    }
                    wait_for_fork(&core, &run, 0);
                }),
            );
        }),
    );
}

fn wait_for_fork(core: &Rc<Core>, run: &RunRc, attempt: i32) {
    // A new fork takes a moment: ready once it has its branches.
    let Some(client) = core.client() else {
        return;
    };
    let target = run.borrow().target.clone();
    let run = run.clone();
    client.branch_names(
        &target.clone(),
        "",
        Box::new(move |error, names| {
            let Some(core) = alive(&run) else {
                return;
            };
            if !error.is_error() && !names.is_empty() {
                prepare_entries(&core, &run, proposal_then(&run));
                return;
            }
            if error.is_fatal() {
                fail_commit(&core, &run, error);
                return;
            }
            if attempt + 1 >= core.fork_attempts.get() {
                fail_commit(
                    &core,
                    &run,
                    GitHubError::make(
                        ErrorCode::Timeout,
                        &format!("The fork {} is not ready yet", target.full_name()),
                        0,
                    ),
                );
                return;
            }
            let wait = core.fork_wait_ms.get().max(0) as u32;
            let post_after = core.post_after.clone();
            post_after(
                wait,
                Box::new(move || {
                    if let Some(core) = alive(&run) {
                        wait_for_fork(&core, &run, attempt + 1);
                    }
                }),
            );
        }),
    );
}

fn write_proposal(core: &Rc<Core>, run: &RunRc) {
    core.emit_progress("commit", 0, 0);
    // One more commit on the open proposal's branch — a merge commit when the notebook's branch
    // moved meanwhile (the tree is that branch's newest plus this device's files) — or the first
    // commit of a new proposal's branch.
    let Some(client) = core.client() else {
        return;
    };
    let (target, base_tree, entries, message, parents) = {
        let r = run.borrow();
        let mut parents = Vec::new();
        if let Some(p) = &r.proposal {
            parents.push(p.commit.clone());
        }
        if r.proposal.as_ref().is_none_or(|p| p.base != r.state.commit) {
            parents.push(r.state.commit.clone());
        }
        (
            r.target.clone(),
            r.state.tree.clone(),
            r.entries.clone(),
            r.message.clone(),
            parents,
        )
    };
    let run = run.clone();
    let target2 = target.clone();
    client.create_tree(
        &target,
        &base_tree,
        &entries,
        Box::new(move |error, tree| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.is_error() {
                fail_commit(&core, &run, error);
                return;
            }
            let Some(client) = core.client() else {
                return;
            };
            client.create_commit(
                &target2,
                &message,
                &tree,
                &parents,
                Box::new(move |commit_error, commit| {
                    let Some(core) = alive(&run) else {
                        return;
                    };
                    if commit_error.is_error() {
                        fail_commit(&core, &run, commit_error);
                        return;
                    }
                    if run.borrow().proposal.is_some() {
                        move_proposal_branch(&core, &run, &commit);
                        return;
                    }
                    run.borrow_mut().branch_name = format!("brulion/{}", stamp_of(&core.now()));
                    create_proposal_branch(&core, &run, &commit, 0);
                }),
            );
        }),
    );
}

fn move_proposal_branch(core: &Rc<Core>, run: &RunRc, commit: &str) {
    let Some(client) = core.client() else {
        return;
    };
    let (target, branch) = {
        let r = run.borrow();
        (
            r.target.clone(),
            r.proposal
                .as_ref()
                .map(|p| p.branch.clone())
                .unwrap_or_default(),
        )
    };
    let run = run.clone();
    let commit = commit.to_owned();
    client.update_branch(
        &target,
        &branch,
        &commit.clone(),
        Box::new(move |error| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.code == ErrorCode::NotFastForward {
                // Someone else added commits to the proposal on GitHub: nothing overwritten.
                {
                    let mut r = run.borrow_mut();
                    r.commit.refused = "proposal-moved".to_owned();
                    r.commit.proposal = r.proposal.clone();
                }
                report_commit(&core, &run);
                return;
            }
            if error.is_error() {
                fail_commit(&core, &run, error);
                return;
            }
            finish_proposal(&core, &run, &commit);
        }),
    );
}

fn create_proposal_branch(core: &Rc<Core>, run: &RunRc, commit: &str, attempt: i32) {
    let Some(client) = core.client() else {
        return;
    };
    let (target, branch_name) = {
        let r = run.borrow();
        (r.target.clone(), r.branch_name.clone())
    };
    let name = if attempt == 0 {
        branch_name
    } else {
        format!("{branch_name}-{}", attempt + 1)
    };
    let run = run.clone();
    let commit = commit.to_owned();
    client.create_branch(
        &target,
        &name.clone(),
        &commit.clone(),
        Box::new(move |error| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.code == ErrorCode::Validation && attempt < 5 {
                create_proposal_branch(&core, &run, &commit, attempt + 1); // the name is taken
                return;
            }
            if error.is_error() {
                fail_commit(&core, &run, error);
                return;
            }
            run.borrow_mut().branch_name = name;
            open_pull_request(&core, &run, &commit, 0);
        }),
    );
}

fn open_pull_request(core: &Rc<Core>, run: &RunRc, commit: &str, attempt: i32) {
    core.emit_progress("proposal", 0, 0);
    let Some(client) = core.client() else {
        return;
    };
    let link = core.link();
    let (head, title, body) = {
        let r = run.borrow();
        let head = if r.target == link.repo {
            r.branch_name.clone()
        } else {
            format!("{}:{}", r.target.owner, r.branch_name)
        };
        (head, r.title.clone(), r.body.clone())
    };
    let run = run.clone();
    let commit = commit.to_owned();
    client.create_pull_request(
        &link.repo,
        &title,
        &body,
        &head,
        &link.branch,
        Box::new(move |error, pr| {
            let Some(core) = alive(&run) else {
                return;
            };
            if error.code == ErrorCode::Validation && run.borrow().commit.forked && attempt < 3 {
                // A branch of a fork made a moment ago is not always seen at once.
                let wait = core.fork_wait_ms.get().max(0) as u32;
                let post_after = core.post_after.clone();
                post_after(
                    wait,
                    Box::new(move || {
                        if let Some(core) = alive(&run) {
                            open_pull_request(&core, &run, &commit, attempt + 1);
                        }
                    }),
                );
                return;
            }
            if error.is_error() {
                fail_commit(&core, &run, error);
                return;
            }
            {
                let mut r = run.borrow_mut();
                let proposal = Proposal {
                    number: pr.number,
                    url: pr.html_url,
                    title: if pr.title.is_empty() {
                        r.title.clone()
                    } else {
                        pr.title
                    },
                    state: "open".to_owned(),
                    head: r.target.clone(),
                    branch: r.branch_name.clone(),
                    ..Proposal::default()
                };
                r.proposal = Some(proposal);
            }
            finish_proposal(&core, &run, &commit);
        }),
    );
}

fn finish_proposal(core: &Rc<Core>, run: &RunRc, commit: &str) {
    let proposal = {
        let mut r = run.borrow_mut();
        let Some(mut proposal) = r.proposal.clone() else {
            return;
        };
        proposal.commit = commit.to_owned();
        proposal.base = r.state.commit.clone();
        proposal.files.clear();
        for (path, sha) in &r.new_shas {
            proposal.files.insert(path.clone(), sha.clone());
        }
        r.commit.proposal = Some(proposal.clone());
        r.commit.commit = commit.to_owned();
        proposal
    };
    if let Some(store) = core.store() {
        store.borrow_mut().set(PROPOSAL_KEY, proposal.to_json());
    }
    core.emit_state_changed();
    report_commit(core, run);
}

fn fail_commit(core: &Rc<Core>, run: &RunRc, error: GitHubError) {
    run.borrow_mut().commit.error = error;
    report_commit(core, run);
}

fn report_commit(core: &Rc<Core>, run: &RunRc) {
    {
        let mut r = run.borrow_mut();
        r.commit.pull = r.pull.clone();
    }
    core.finish_operation();
    core.emit_progress("done", 0, 0);
    let (done, report) = {
        let mut r = run.borrow_mut();
        (r.commit_done.take(), r.commit.clone())
    };
    if let Some(done) = done {
        done(&report);
    }
}
