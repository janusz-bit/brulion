//! A Git host that writes no trees of its own, reached through its REST API (Forgejo, GitLab;
//! `resthost.h`): the requests to the server given (its API's prefix, its token's header),
//! `cancel`, what every such host does alike — the user, a branch's head (an empty repository told
//! apart from a missing branch), branch names, a commit of files after the head is checked — and
//! the calls such a host does not have (trees, blobs, commits, refs, forks, pull requests:
//! RepoSync commits through `commit_files` and makes no proposals there). Each host gives its
//! paths and JSON as a [`Flavor`].

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use brulion_host::{Header, Http, HttpRequest};
use brulion_log::ScopedSecret;
use brulion_qtjson::Value;
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::Post;

use crate::client::{
    BranchDone, BranchHead, Done, ErrorCode, FileChange, FileCommit, FileCommitResult, Finished,
    GitHubError, NewTreeEntry, PullRequest, RepoHost, RepoId, Repository, Tree, TreeEntry, User,
    compact, error_of, json_of, text,
};
use crate::gitobjects::is_sha;
use crate::hostaddress::origin_of;
use crate::transport::{Reply, Transport};

/// A finished request's callback: its error (none for a 2xx answer) and the whole answer.
pub(crate) type RawDone = Box<dyn FnOnce(GitHubError, &Reply)>;

/// What each host gives (paths after the API's prefix) and does of its own.
pub(crate) trait Flavor {
    fn name(&self) -> &'static str;
    /// The API's path after the server ("api/v1/", "api/v4/").
    fn api_prefix(&self) -> &'static str;
    /// The token's header.
    fn authorization(&self, token: &str) -> (&'static str, String);
    fn user_of(&self, object: &Value) -> User;
    fn branch_path(&self, repo: &RepoId, name: &str) -> String;
    fn branch_list_path(&self, repo: &RepoId, prefix: &str) -> String;
    /// The newest `count` commits of `git_ref` touching `path`.
    fn commits_path(&self, repo: &RepoId, git_ref: &str, path: &str, count: usize) -> String;
    /// … and their JSON read.
    fn file_commits_in(&self, list: &[Value], count: usize) -> Vec<FileCommit>;
    /// The tree of `commit` (GitLab names none: the commit itself).
    fn tree_of_commit(&self, host: &Rc<RestInner>, repo: &RepoId, commit: &str, done: Done<String>);
    /// One commit of `changes` on `branch` (its head checked before): the commit and its tree.
    fn write_files(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        branch: &str,
        changes: &[FileChange],
        message: &str,
        done: Done<FileCommitResult>,
    );
    fn repository(&self, host: &Rc<RestInner>, repo: &RepoId, done: Done<Repository>);
    fn tree(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        sha: &str,
        recursive: bool,
        done: Done<Tree>,
    );
    fn folder(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        path: &str,
        git_ref: &str,
        done: Done<Vec<TreeEntry>>,
    );
    fn blob(&self, host: &Rc<RestInner>, repo: &RepoId, sha: &str, done: Done<Vec<u8>>);
    fn raw_file(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        commit: &str,
        path: &str,
        done: Done<Vec<u8>>,
    );
    #[allow(clippy::too_many_arguments)]
    fn put_file(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        path: &str,
        branch: &str,
        message: &str,
        content: &[u8],
        done: Done<String>,
    );
}

/// The state of a [`RestHost`]; the flavours' functions work on it.
pub(crate) struct RestInner {
    transport: Transport,
    base: Url,
    token: RefCell<String>,
    secret: RefCell<ScopedSecret<'static>>,
    flavor: Box<dyn Flavor>,
}

impl std::fmt::Debug for RestInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RestInner")
            .field("name", &self.flavor.name())
            .finish_non_exhaustive()
    }
}

impl RestInner {
    pub(crate) fn flavor(&self) -> &dyn Flavor {
        self.flavor.as_ref()
    }

    /// The URL of `path` (after the prefix; its query after "?") at the server.
    pub(crate) fn url_of(&self, path: &str) -> String {
        let base_path = self.base.path_fully_encoded();
        let root = if base_path.ends_with('/') {
            base_path
        } else {
            format!("{base_path}/")
        };
        let (route, query) = match path.split_once('?') {
            Some((route, query)) => (route, Some(query)),
            None => (path, None),
        };
        let mut text = format!(
            "{}{root}{}{route}",
            origin_of(&self.base),
            self.flavor.api_prefix()
        );
        if let Some(query) = query {
            text.push('?');
            text.push_str(query);
        }
        Url::parse(&text, ParsingMode::Tolerant).to_encoded()
    }

    /// `method` of `path`: its whole answer (raw files; headers of pages).
    pub(crate) fn request(&self, method: &str, path: &str, body: Option<Value>, done: RawDone) {
        let mut request = HttpRequest::new(method, self.url_of(path));
        request.body = body.map(compact).unwrap_or_default();
        request.timeout_ms = 60_000;
        request
            .headers
            .push(Header::new("Accept", "application/json"));
        if !request.body.is_empty() {
            request
                .headers
                .push(Header::new("Content-Type", "application/json"));
        }
        // (Only to the server given: the transport follows no redirect elsewhere.)
        let token = self.token.borrow().clone();
        if !token.is_empty() {
            let (name, value) = self.flavor.authorization(&token);
            request.headers.push(Header::new(name, value));
        }
        self.transport.send(
            request,
            Box::new(move |reply| {
                let ok = (200..300).contains(&reply.status);
                done(
                    if ok {
                        GitHubError::default()
                    } else {
                        error_of(reply)
                    },
                    reply,
                );
            }),
        );
    }

    /// `method` of `path`: its JSON (undefined for an error), or its error.
    pub(crate) fn api(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        done: Box<dyn FnOnce(GitHubError, Value)>,
    ) {
        self.request(
            method,
            path,
            body,
            Box::new(move |error, reply| {
                let doc = if error.is_error() {
                    Value::Undefined
                } else {
                    json_of(&reply.body)
                };
                done(error, doc);
            }),
        );
    }

    /// The whole body of `path` (raw files and blobs).
    pub(crate) fn bytes(&self, path: &str, done: Done<Vec<u8>>) {
        self.request(
            "GET",
            path,
            None,
            Box::new(move |error, reply| {
                let body = if error.is_error() {
                    Vec::new()
                } else {
                    reply.body.clone()
                };
                done(error, body);
            }),
        );
    }

    /// `bytes` to `done` when they are blob `sha` (else Integrity), or `error`.
    pub(crate) fn verified_blob(
        sha: &str,
        error: GitHubError,
        bytes: Vec<u8>,
        done: Done<Vec<u8>>,
    ) {
        let e = if error.is_error() {
            error
        } else {
            crate::client::detail::verified_blob(sha, &bytes)
        };
        if e.is_error() {
            done(e, Vec::new());
        } else {
            done(e, bytes);
        }
    }

    fn unsupported<T: Default + 'static>(&self, done: Done<T>) {
        let name = self.flavor.name();
        self.transport.later(Box::new(move || {
            done(
                GitHubError::make(ErrorCode::Validation, &format!("Not on a {name} server"), 0),
                T::default(),
            );
        }));
    }

    fn unsupported_finished(&self, done: Finished) {
        let name = self.flavor.name();
        self.transport.later(Box::new(move || {
            done(GitHubError::make(
                ErrorCode::Validation,
                &format!("Not on a {name} server"),
                0,
            ));
        }));
    }
}

/// A Forgejo, Gitea or GitLab server as a [`RepoHost`].
pub struct RestHost {
    inner: Rc<RestInner>,
}

impl std::fmt::Debug for RestHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.fmt(f)
    }
}

impl RestHost {
    /// `base`: the server ("https://codeberg.org").
    pub(crate) fn new(http: Rc<dyn Http>, post: Post, base: Url, flavor: Box<dyn Flavor>) -> Self {
        RestHost {
            inner: Rc::new(RestInner {
                transport: Transport::new(http, post),
                base,
                token: RefCell::new(String::new()),
                secret: RefCell::new(ScopedSecret::new("")),
                flavor,
            }),
        }
    }

    pub fn base(&self) -> &Url {
        &self.inner.base
    }

    fn weak(&self) -> Weak<RestInner> {
        Rc::downgrade(&self.inner)
    }
}

/// The head named by a branch's JSON: its commit, then the commit's tree.
fn head_of(inner: &Rc<RestInner>, repo: &RepoId, name: &str, branch: &Value, done: BranchDone) {
    let commit = branch.get("commit").get("id").to_qstring();
    if !is_sha(&commit) {
        done(
            GitHubError::make(ErrorCode::Parse, "No commit in the answer", 0),
            BranchHead::default(),
            false,
        );
        return;
    }
    let name = name.to_owned();
    let named = commit.clone();
    inner.flavor.tree_of_commit(
        inner,
        repo,
        &commit,
        Box::new(move |error, tree| {
            let head = if error.is_error() {
                BranchHead::default()
            } else {
                BranchHead {
                    name,
                    commit: named,
                    tree,
                    etag: String::new(),
                }
            };
            done(error, head, false);
        }),
    );
}

fn empty_or_missing(inner: &Rc<RestInner>, repo: &RepoId, missing: GitHubError, done: BranchDone) {
    // (No branch at all: a repository made without a first commit — as GitHub's 409.)
    inner.flavor.repository(
        inner,
        repo,
        Box::new(move |error, repository| {
            let answer = if !error.is_error() && repository.empty {
                GitHubError::make(ErrorCode::EmptyRepository, "The repository is empty", 409)
            } else {
                missing
            };
            done(answer, BranchHead::default(), false);
        }),
    );
}

impl RepoHost for RestHost {
    fn has_token(&self) -> bool {
        !self.inner.token.borrow().is_empty()
    }

    /// An access token ("" none: public repositories, read only). Masked in every log line.
    fn set_token(&self, token: &str) {
        let token = token.trim().to_owned();
        self.inner.secret.borrow_mut().reset(&token);
        *self.inner.token.borrow_mut() = token;
    }

    fn cancel(&self) {
        self.inner.transport.cancel_all();
    }

    fn writes_trees(&self) -> bool {
        false
    }

    fn user(&self, done: Done<User>) {
        let weak = self.weak();
        self.inner.api(
            "GET",
            "user",
            None,
            Box::new(move |error, doc| {
                let user = weak
                    .upgrade()
                    .map_or_else(User::default, |inner| inner.flavor.user_of(&doc));
                let answer = if error.is_error() || !user.login.is_empty() {
                    error
                } else {
                    GitHubError::make(ErrorCode::Parse, "No user in the answer", 0)
                };
                done(answer, user);
            }),
        );
    }

    /// No ETags there: the head is always given (`not_modified` false). A missing branch of a
    /// repository with no commit yet is EmptyRepository.
    fn branch(&self, repo: &RepoId, name: &str, _etag: &str, done: BranchDone) {
        let weak = self.weak();
        let (repo, name) = (repo.clone(), name.to_owned());
        let path = self.inner.flavor.branch_path(&repo, &name);
        self.inner.api(
            "GET",
            &path,
            None,
            Box::new(move |error, doc| {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                if error.code == ErrorCode::NotFound {
                    empty_or_missing(&inner, &repo, error, done);
                } else if error.is_error() {
                    done(error, BranchHead::default(), false);
                } else {
                    head_of(&inner, &repo, &name, &doc, done);
                }
            }),
        );
    }

    fn branch_names(&self, repo: &RepoId, prefix: &str, done: Done<Vec<String>>) {
        let prefix = prefix.to_owned();
        let path = self.inner.flavor.branch_list_path(repo, &prefix);
        self.inner.api(
            "GET",
            &path,
            None,
            Box::new(move |error, doc| {
                let names = doc
                    .items()
                    .iter()
                    .map(|v| text(v, "name"))
                    .filter(|name| !name.is_empty() && name.starts_with(&prefix))
                    .collect();
                done(error, names);
            }),
        );
    }

    /// None (no error) in a repository with no commit yet.
    fn commits(
        &self,
        repo: &RepoId,
        git_ref: &str,
        path: &str,
        limit: i32,
        done: Done<Vec<FileCommit>>,
    ) {
        let count = limit.clamp(1, 100) as usize;
        let weak = self.weak();
        let route = self.inner.flavor.commits_path(repo, git_ref, path, count);
        self.inner.api(
            "GET",
            &route,
            None,
            Box::new(move |error, doc| {
                if matches!(
                    error.code,
                    ErrorCode::Conflict | ErrorCode::EmptyRepository | ErrorCode::NotFound
                ) {
                    done(GitHubError::default(), Vec::new()); // no commit yet (Forgejo: 409, GitLab: 404)
                    return;
                }
                let commits = match weak.upgrade() {
                    Some(inner) if !error.is_error() => {
                        inner.flavor.file_commits_in(doc.items(), count)
                    }
                    _ => Vec::new(),
                };
                done(error, commits);
            }),
        );
    }

    /// The branch's head checked first (NotFastForward when it is no longer `parent`), then
    /// `write_files`; a file changed there meanwhile is NotFastForward too.
    fn commit_files(
        &self,
        repo: &RepoId,
        branch: &str,
        parent: &str,
        changes: &[FileChange],
        message: &str,
        done: Done<FileCommitResult>,
    ) {
        // The head first: a branch that moved on is pulled again (RepoSync) before anything is
        // written.
        let weak = self.weak();
        let (repo_id, branch_name) = (repo.clone(), branch.to_owned());
        let (parent, message) = (parent.to_owned(), message.to_owned());
        let changes = changes.to_vec();
        self.branch(
            repo,
            branch,
            "",
            Box::new(move |error, head, _| {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                if error.is_error() || head.commit != parent {
                    let answer = if error.is_error() {
                        error
                    } else {
                        GitHubError::make(ErrorCode::NotFastForward, "The branch moved on", 409)
                    };
                    done(answer, FileCommitResult::default());
                    return;
                }
                inner.flavor.write_files(
                    &inner,
                    &repo_id,
                    &branch_name,
                    &changes,
                    &message,
                    Box::new(move |written, made| {
                        // (A file changed there meanwhile: as a branch that moved on.)
                        let mut e = written;
                        if matches!(e.code, ErrorCode::Validation | ErrorCode::Conflict) {
                            e.code = ErrorCode::NotFastForward;
                        }
                        done(e, made);
                    }),
                );
            }),
        );
    }

    fn repository(&self, repo: &RepoId, done: Done<Repository>) {
        self.inner.flavor.repository(&self.inner, repo, done);
    }

    fn tree(&self, repo: &RepoId, sha: &str, recursive: bool, done: Done<Tree>) {
        self.inner
            .flavor
            .tree(&self.inner, repo, sha, recursive, done);
    }

    fn folder(&self, repo: &RepoId, path: &str, git_ref: &str, done: Done<Vec<TreeEntry>>) {
        self.inner
            .flavor
            .folder(&self.inner, repo, path, git_ref, done);
    }

    fn blob(&self, repo: &RepoId, sha: &str, done: Done<Vec<u8>>) {
        self.inner.flavor.blob(&self.inner, repo, sha, done);
    }

    fn raw_file(&self, repo: &RepoId, commit: &str, path: &str, done: Done<Vec<u8>>) {
        self.inner
            .flavor
            .raw_file(&self.inner, repo, commit, path, done);
    }

    fn put_file(
        &self,
        repo: &RepoId,
        path: &str,
        branch: &str,
        message: &str,
        content: &[u8],
        done: Done<String>,
    ) {
        self.inner
            .flavor
            .put_file(&self.inner, repo, path, branch, message, content, done);
    }

    // Not there (writes_trees() false; proposals refused before): answered with Validation.

    fn create_blob(&self, _repo: &RepoId, _content: &[u8], done: Done<String>) {
        self.inner.unsupported(done);
    }

    fn create_tree(
        &self,
        _repo: &RepoId,
        _base_tree: &str,
        _entries: &[NewTreeEntry],
        done: Done<String>,
    ) {
        self.inner.unsupported(done);
    }

    fn create_commit(
        &self,
        _repo: &RepoId,
        _message: &str,
        _tree: &str,
        _parents: &[String],
        done: Done<String>,
    ) {
        self.inner.unsupported(done);
    }

    fn update_branch(&self, _repo: &RepoId, _branch: &str, _sha: &str, done: Finished) {
        self.inner.unsupported_finished(done);
    }

    fn create_branch(&self, _repo: &RepoId, _branch: &str, _sha: &str, done: Finished) {
        self.inner.unsupported_finished(done);
    }

    fn create_fork(&self, _repo: &RepoId, done: Done<Repository>) {
        self.inner.unsupported(done);
    }

    fn create_pull_request(
        &self,
        _repo: &RepoId,
        _title: &str,
        _body: &str,
        _head: &str,
        _base: &str,
        done: Done<PullRequest>,
    ) {
        self.inner.unsupported(done);
    }

    fn pull_request(&self, _repo: &RepoId, _number: i32, done: Done<PullRequest>) {
        self.inner.unsupported(done);
    }
}
