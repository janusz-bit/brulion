//! GitHub Pages: the site as one commit on the target's branch (docs/UI.md "Publishing"). The
//! branch's tree is the target's state (blob ids compared with the site's: unchanged files are
//! never sent, also from another device), text goes inline in the new tree, other files as blobs;
//! a branch that is missing is made without history; the branch moves only as a fast-forward
//! (`backend_github.cpp`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use brulion_github::{
    BranchHead, ErrorCode, GitHubClient, GitHubError, NewTreeEntry, PagesSite, RepoHost, RepoId,
    Repository, Tree, commit_url, normalize_folder,
};
use brulion_host::Http;
use brulion_qt::from_utf8;
use brulion_sync::Post;

use crate::backend::{Backend, Job, count_done, failed, manifest_after, report_for};
use crate::plan::{FileAction, PublishPlan, RemoteFile, RemoteState, VersionKind};
use crate::target::{pages_path, site_address};

/// The inline text of one tree request at most (a large site takes several, each on the last).
const INLINE_BYTES_PER_TREE: usize = 4 * 1024 * 1024;

/// Text GitHub takes inline in a tree ("content": a UTF-8 string, no NUL).
fn is_inline_text(data: &[u8]) -> bool {
    !data.contains(&0) && from_utf8(data).as_bytes() == data
}

fn error_code(error: &GitHubError) -> &'static str {
    match error.code {
        ErrorCode::Auth => "auth",
        ErrorCode::Forbidden => "forbidden",
        ErrorCode::RateLimited => "rate-limited",
        ErrorCode::NotFound => "not-found",
        ErrorCode::NotFastForward => "not-fast-forward",
        ErrorCode::Server => "server",
        ErrorCode::Network => "network",
        ErrorCode::Timeout => "timeout",
        ErrorCode::TooLarge => "too-large",
        ErrorCode::Cancelled => "cancelled",
        ErrorCode::Parse => "parse",
        ErrorCode::EmptyRepository
        | ErrorCode::Conflict
        | ErrorCode::Validation
        | ErrorCode::Integrity
        | ErrorCode::None => "refused",
    }
}

#[derive(Default)]
struct State {
    job: Option<Rc<Job>>,
    repo: RepoId,
    branch: String,
    folder: String,
    head: BranchHead,
    branch_missing: bool,
    retried: bool,
    started_empty: bool,
    committed: bool,
    remote: RemoteState,
    plan: PublishPlan,
    trees: Vec<Vec<NewTreeEntry>>,
    tree_index: usize,
    tree_sha: String,
    blob_queue: Vec<String>,
    blob_index: usize,
    blob_total: usize,
    /// Git blob id → the blob made (the same id).
    blobs: HashMap<String, String>,
    commit: String,
    pages_url: String,
    pages_folder: String,
    warnings: Vec<(String, String)>,
}

pub struct GitHubBackend {
    client: Option<GitHubClient>,
    post: Post,
    st: RefCell<State>,
}

impl GitHubBackend {
    pub fn new(http: Option<Rc<dyn Http>>, post: Post, browser: bool, timeout_ms: u32) -> Self {
        let client = http.map(|http| {
            let client = GitHubClient::new(http, Rc::clone(&post));
            client.set_browser(browser);
            client.set_timeout_ms(timeout_ms);
            client
        });
        GitHubBackend {
            client,
            post,
            st: RefCell::new(State::default()),
        }
    }

    fn client(&self) -> &GitHubClient {
        self.client.as_ref().expect("a client (checked in run)")
    }

    fn job(&self) -> Rc<Job> {
        self.st
            .borrow()
            .job
            .clone()
            .expect("a job (set in run)")
    }

    fn prefix(&self) -> String {
        let st = self.st.borrow();
        if st.folder.is_empty() {
            String::new()
        } else {
            format!("{}/", st.folder)
        }
    }

    fn fail_with(&self, code: &str, message: &str) {
        let job = self.job();
        let plan = self.st.borrow().plan.clone();
        job.done(failed(&job, code, message, &plan));
    }

    fn fail(&self, error: &GitHubError) {
        self.fail_with(error_code(error), &error.message);
    }

    /// A callback with an error and a value, for as long as the backend lives.
    fn on<T: 'static>(
        self: &Rc<Self>,
        f: impl FnOnce(&Rc<Self>, GitHubError, T) + 'static,
    ) -> brulion_github::Done<T> {
        let weak: Weak<Self> = Rc::downgrade(self);
        Box::new(move |error, value| {
            if let Some(me) = weak.upgrade() {
                f(&me, error, value);
            }
        })
    }

    /// A callback with an error, for as long as the backend lives.
    fn on_finished(
        self: &Rc<Self>,
        f: impl FnOnce(&Rc<Self>, GitHubError) + 'static,
    ) -> brulion_github::Finished {
        let weak: Weak<Self> = Rc::downgrade(self);
        Box::new(move |error| {
            if let Some(me) = weak.upgrade() {
                f(&me, error);
            }
        })
    }

    /// A dry run that cannot reach GitHub: the plan from the manifest alone.
    fn preview_offline(&self, error: &GitHubError) {
        let job = self.job();
        let mut r = report_for(&job, &job.plan(None, VersionKind::GitSha));
        r.remote_error_code = error_code(error).to_owned();
        r.remote_error = error.message.clone();
        r.url = site_address(&job.target, &job.manifest.url, "", "");
        job.done(r);
    }

    fn fail_or_offline(&self, error: &GitHubError) {
        if self.job().preview() {
            self.preview_offline(error);
        } else {
            self.fail(error);
        }
    }

    fn on_repository(self: &Rc<Self>, error: GitHubError, repository: Repository) {
        if error.is_error() {
            self.fail_or_offline(&error);
            return;
        }
        let job = self.job();
        if !job.preview() && repository.permissions_known && !repository.can_push {
            self.fail_with("no-push", "");
            return;
        }
        if repository.archived && !job.preview() {
            self.fail_with("archived", "");
            return;
        }
        self.read_branch();
    }

    fn read_branch(self: &Rc<Self>) {
        let (repo, branch) = {
            let st = self.st.borrow();
            (st.repo.clone(), st.branch.clone())
        };
        let weak: Weak<Self> = Rc::downgrade(self);
        self.client().branch(
            &repo,
            &branch,
            "",
            Box::new(move |error, head, _| {
                if let Some(me) = weak.upgrade() {
                    me.on_branch(error, head);
                }
            }),
        );
    }

    fn on_branch(self: &Rc<Self>, error: GitHubError, head: BranchHead) {
        if error.code == ErrorCode::NotFound {
            // No such branch yet (or an empty repository): the first publish makes it.
            {
                let mut st = self.st.borrow_mut();
                st.branch_missing = true;
                st.head = BranchHead::default();
                st.remote.clear();
            }
            self.on_remote();
            return;
        }
        if error.is_error() {
            self.fail_or_offline(&error);
            return;
        }
        let repo = {
            let mut st = self.st.borrow_mut();
            st.branch_missing = false;
            st.head = head.clone();
            st.repo.clone()
        };
        self.client().tree(
            &repo,
            &head.tree,
            true,
            self.on(|me, error, tree: Tree| me.on_tree(error, tree)),
        );
    }

    fn on_tree(self: &Rc<Self>, error: GitHubError, tree: Tree) {
        if error.is_error() {
            self.fail_or_offline(&error);
            return;
        }
        if tree.truncated {
            self.fail_with("too-large", "GitHub left entries of the tree out");
            return;
        }
        let prefix = self.prefix();
        {
            let mut st = self.st.borrow_mut();
            st.remote.clear();
            for e in &tree.entries {
                if e.entry_type != "blob" {
                    continue;
                }
                let Some(relative) = e.path.strip_prefix(&prefix) else {
                    continue;
                };
                st.remote.insert(
                    relative.to_owned(),
                    RemoteFile {
                        version: e.sha.clone(),
                        size: e.size,
                    },
                );
            }
        }
        self.on_remote();
    }

    fn on_remote(self: &Rc<Self>) {
        let job = self.job();
        let plan = {
            let remote = self.st.borrow().remote.clone();
            job.plan(Some(&remote), VersionKind::GitSha)
        };
        self.st.borrow_mut().plan = plan.clone();
        if job.preview() {
            let mut r = report_for(&job, &plan);
            r.url = site_address(&job.target, &job.manifest.url, "", "");
            job.done(r);
            return;
        }
        if !plan.conflicts().is_empty() && !job.force && !job.unpublish() {
            self.fail_with("conflicts", "");
            return;
        }
        if !plan.has_changes() {
            {
                let mut st = self.st.borrow_mut();
                st.commit = st.head.commit.clone();
            }
            self.after_commit();
            return;
        }
        // The entries of the new tree.
        let prefix = self.prefix();
        let branch_missing = self.st.borrow().branch_missing;
        let mut trees: Vec<Vec<NewTreeEntry>> = Vec::new();
        let mut blob_queue: Vec<String> = Vec::new();
        let mut current: Vec<NewTreeEntry> = Vec::new();
        let mut inline_bytes = 0usize;
        for p in &plan.files {
            if p.action == FileAction::Delete {
                if !branch_missing {
                    current.push(NewTreeEntry::new(format!("{prefix}{}", p.path)));
                }
                continue;
            }
            if p.action != FileAction::Upload && p.action != FileAction::Update {
                continue;
            }
            let Some(f) = job.site.file(&p.path) else {
                continue;
            };
            if is_inline_text(&f.data) {
                if inline_bytes > 0 && inline_bytes + f.data.len() > INLINE_BYTES_PER_TREE {
                    trees.push(std::mem::take(&mut current));
                    inline_bytes = 0;
                }
                inline_bytes += f.data.len();
                let mut entry = NewTreeEntry::new(format!("{prefix}{}", p.path));
                entry.content = Some(f.data.clone());
                current.push(entry);
            } else {
                blob_queue.push(p.path.clone());
            }
        }
        trees.push(current);
        {
            let mut st = self.st.borrow_mut();
            st.trees = trees;
            st.blob_total = blob_queue.len();
            st.blob_queue = blob_queue;
            st.blob_index = 0;
        }
        self.next_blob();
    }

    fn next_blob(self: &Rc<Self>) {
        let job = self.job();
        let prefix = self.prefix();
        loop {
            let (path, repo) = {
                let mut st = self.st.borrow_mut();
                if st.blob_index >= st.blob_queue.len() {
                    st.tree_index = 0;
                    st.tree_sha = if st.branch_missing {
                        String::new()
                    } else {
                        st.head.tree.clone()
                    };
                    drop(st);
                    self.next_tree();
                    return;
                }
                let path = st.blob_queue[st.blob_index].clone();
                st.blob_index += 1;
                (path, st.repo.clone())
            };
            let Some(f) = job.site.file(&path) else {
                continue;
            };
            let (index, total) = {
                let st = self.st.borrow();
                (st.blob_index, st.blob_total)
            };
            job.progress("uploading", index, total);
            let known = self.st.borrow().blobs.get(&f.git_sha).cloned();
            if let Some(sha) = known {
                let mut entry = NewTreeEntry::new(format!("{prefix}{path}"));
                entry.sha = Some(sha);
                if let Some(last) = self.st.borrow_mut().trees.last_mut() {
                    last.push(entry);
                }
                continue;
            }
            let git = f.git_sha.clone();
            let entry_path = format!("{prefix}{path}");
            self.client().create_blob(
                &repo,
                &f.data,
                self.on(move |me, error, sha: String| {
                    if error.code == ErrorCode::EmptyRepository {
                        me.start_empty_repository();
                        return;
                    }
                    if error.is_error() {
                        me.fail(&error);
                        return;
                    }
                    {
                        let mut st = me.st.borrow_mut();
                        st.blobs.insert(git, sha.clone());
                        let mut entry = NewTreeEntry::new(entry_path);
                        entry.sha = Some(sha);
                        if let Some(last) = st.trees.last_mut() {
                            last.push(entry);
                        }
                    }
                    me.next_blob();
                }),
            );
            return;
        }
    }

    fn next_tree(self: &Rc<Self>) {
        let job = self.job();
        let (entries, base, repo, index, count) = {
            let mut st = self.st.borrow_mut();
            if st.tree_index >= st.trees.len() {
                drop(st);
                self.make_commit();
                return;
            }
            let entries = st.trees[st.tree_index].clone();
            st.tree_index += 1;
            (
                entries,
                st.tree_sha.clone(),
                st.repo.clone(),
                st.tree_index,
                st.trees.len(),
            )
        };
        job.progress("committing", index, count);
        self.client().create_tree(
            &repo,
            &base,
            &entries,
            self.on(|me, error, sha: String| {
                if error.code == ErrorCode::EmptyRepository {
                    me.start_empty_repository();
                    return;
                }
                if error.is_error() {
                    me.fail(&error);
                    return;
                }
                me.st.borrow_mut().tree_sha = sha;
                me.next_tree();
            }),
        );
    }

    /// An empty repository takes no tree: its first file through the contents API, then again.
    fn start_empty_repository(self: &Rc<Self>) {
        let (repo, branch, path) = {
            let mut st = self.st.borrow_mut();
            if st.started_empty {
                drop(st);
                self.fail_with("refused", "The repository stays empty");
                return;
            }
            st.started_empty = true;
            let prefix = if st.folder.is_empty() {
                String::new()
            } else {
                format!("{}/", st.folder)
            };
            (st.repo.clone(), st.branch.clone(), format!("{prefix}.nojekyll"))
        };
        self.client().put_file(
            &repo,
            &path,
            &branch,
            "Start the site (Brulion)",
            &[],
            self.on(|me, error, _: String| {
                if error.is_error() {
                    me.fail(&error);
                    return;
                }
                me.read_branch();
            }),
        );
    }

    fn commit_message(&self) -> String {
        let job = self.job();
        if job.unpublish() {
            return "Unpublish the site (Brulion)".to_owned();
        }
        let st = self.st.borrow();
        let added = st.plan.count(FileAction::Upload);
        let changed = st.plan.count(FileAction::Update);
        let removed = if st.branch_missing {
            0
        } else {
            st.plan.count(FileAction::Delete)
        };
        let mut parts: Vec<String> = Vec::new();
        if added > 0 {
            parts.push(format!("{added} new"));
        }
        if changed > 0 {
            parts.push(format!("{changed} changed"));
        }
        if removed > 0 {
            parts.push(format!("{removed} removed"));
        }
        format!("Publish from Brulion: {}", parts.join(", "))
    }

    fn make_commit(self: &Rc<Self>) {
        let message = self.commit_message();
        let (repo, tree, parents) = {
            let st = self.st.borrow();
            let parents = if st.branch_missing {
                Vec::new()
            } else {
                vec![st.head.commit.clone()]
            };
            (st.repo.clone(), st.tree_sha.clone(), parents)
        };
        self.client().create_commit(
            &repo,
            &message,
            &tree,
            &parents,
            self.on(|me, error, sha: String| {
                if error.is_error() {
                    me.fail(&error);
                    return;
                }
                me.move_branch(sha);
            }),
        );
    }

    fn move_branch(self: &Rc<Self>, commit: String) {
        let (repo, branch, missing) = {
            let st = self.st.borrow();
            (st.repo.clone(), st.branch.clone(), st.branch_missing)
        };
        let sha = commit.clone();
        let answered = self.on_finished(move |me, error| {
            let moved = error.code == ErrorCode::NotFastForward
                || (me.st.borrow().branch_missing && error.code == ErrorCode::Validation);
            if moved && !me.st.borrow().retried {
                // Someone pushed (or made the branch) meanwhile: the plan again on its newest
                // version.
                me.st.borrow_mut().retried = true;
                me.read_branch();
                return;
            }
            if error.is_error() {
                let code = if moved {
                    "not-fast-forward"
                } else {
                    error_code(&error)
                };
                me.fail_with(code, &error.message);
                return;
            }
            {
                let mut st = me.st.borrow_mut();
                st.commit = commit;
                st.committed = true;
            }
            me.after_commit();
        });
        if missing {
            self.client().create_branch(&repo, &branch, &sha, answered);
        } else {
            self.client().update_branch(&repo, &branch, &sha, answered);
        }
    }

    fn after_commit(self: &Rc<Self>) {
        let job = self.job();
        if job.unpublish() {
            self.finish_ok();
            return;
        }
        // GitHub Pages: on for the branch's root or docs/ when it is off.
        job.progress("pages", 0, 0);
        let repo = self.st.borrow().repo.clone();
        self.client().pages(
            &repo,
            self.on(|me, error, site: PagesSite| me.on_pages(error, site)),
        );
    }

    fn on_pages(self: &Rc<Self>, error: GitHubError, site: PagesSite) {
        let job = self.job();
        let wanted = pages_path(&job.target);
        let (repo, branch, folder) = {
            let st = self.st.borrow();
            (st.repo.clone(), st.branch.clone(), st.folder.clone())
        };
        if !error.is_error() {
            self.note_pages(&site);
            let same_branch = site.branch == branch;
            let served = if site.path == "/" {
                ""
            } else {
                site.path.get(1..).unwrap_or("")
            };
            let below = served.is_empty()
                || folder == served
                || folder
                    .strip_prefix(served)
                    .is_some_and(|rest| rest.starts_with('/'));
            if !same_branch || !below {
                let detail = if site.path.is_empty() {
                    site.branch.clone()
                } else {
                    format!("{} {}", site.branch, site.path)
                };
                self.warn("pages-elsewhere", &detail);
            }
            self.finish_ok();
            return;
        }
        if error.code != ErrorCode::NotFound {
            self.warn("pages-unknown", &error.message);
            self.finish_ok();
            return;
        }
        if wanted.is_empty() {
            self.warn("pages-folder", &folder);
            self.finish_ok();
            return;
        }
        self.client().enable_pages(
            &repo,
            &branch,
            &wanted,
            self.on(|me, error, made: PagesSite| {
                if error.is_error() {
                    me.warn("pages-not-enabled", &error.message);
                } else {
                    me.note_pages(&made);
                }
                me.finish_ok();
            }),
        );
    }

    fn note_pages(&self, site: &PagesSite) {
        let mut st = self.st.borrow_mut();
        st.pages_url = site.html_url.to_string_removing(false, false, false);
        st.pages_folder = site.path.clone();
    }

    fn warn(&self, code: &str, detail: &str) {
        self.st
            .borrow_mut()
            .warnings
            .push((code.to_owned(), detail.to_owned()));
    }

    fn finish_ok(&self) {
        let job = self.job();
        let st = self.st.borrow();
        let mut r = report_for(&job, &st.plan);
        let mut written: HashMap<String, String> = HashMap::new();
        let mut deleted = std::collections::HashSet::new();
        for p in &st.plan.files {
            if matches!(p.action, FileAction::Upload | FileAction::Update) && st.committed {
                if let Some(f) = job.site.file(&p.path) {
                    written.insert(p.path.clone(), f.git_sha.clone());
                }
            } else if p.action == FileAction::Delete && st.committed {
                deleted.insert(p.path.clone());
            }
        }
        count_done(&mut r, &st.plan, &written, &deleted);
        r.manifest = manifest_after(&job, &st.plan, &written, &deleted, VersionKind::GitSha);
        r.manifest.published_at = Some(job.now);
        r.commit = st.commit.clone();
        if !st.commit.is_empty() {
            r.commit_url = commit_url(&st.repo.owner, &st.repo.name, &st.commit)
                .to_string_removing(false, false, false);
        }
        r.manifest.commit = st.commit.clone();
        r.url = if job.unpublish() {
            String::new()
        } else {
            site_address(&job.target, &st.pages_url, &st.pages_folder, "")
        };
        r.manifest.url = r.url.clone();
        r.manifest_changed = true;
        for (code, detail) in &st.warnings {
            r.warning_codes.push(code.clone());
            r.warning_details.push(detail.clone());
        }
        r.ok = true;
        drop(st);
        job.done(r);
    }
}

impl Backend for GitHubBackend {
    fn run(self: Rc<Self>, job: Rc<Job>) {
        if self.client.is_none() {
            let weak = Rc::downgrade(&self);
            let post = Rc::clone(&self.post);
            post(Box::new(move || {
                if weak.upgrade().is_some() {
                    job.done(failed(&job, "network", "No network", &PublishPlan::default()));
                }
            }));
            return;
        }
        let full = job.target.repository.trim().to_owned();
        let mut fields = full.split('/');
        let owner = fields.next().unwrap_or("").to_owned();
        let name = fields.next().unwrap_or("").to_owned();
        {
            let mut st = self.st.borrow_mut();
            st.repo = RepoId::new(owner, name);
            st.branch = job.target.branch.trim().to_owned();
            st.folder = normalize_folder(&job.target.folder).unwrap_or_default();
            st.job = Some(Rc::clone(&job));
        }
        self.client().set_token(&job.credentials.token);
        if !job.preview() && job.credentials.token.trim().is_empty() {
            self.fail_with("no-token", "");
            return;
        }
        job.progress("checking", 0, 0);
        let repo = self.st.borrow().repo.clone();
        self.client().repository(
            &repo,
            self.on(|me, error, repository: Repository| me.on_repository(error, repository)),
        );
    }

    fn cancel(&self) {
        if let Some(client) = &self.client {
            client.cancel();
        }
    }
}
