//! A GitLab server (gitlab.com, a server of one's own) as a [`RepoHost`] (`gitlab.h`): its REST API
//! (/api/v4) for a notebook kept in a project there — the branch's head, the repository's tree
//! listed by commit and path (page by page), raw blobs and files, a file's commits — and commits
//! of actions (POST …/repository/commits: the files of one commit, after the branch's head is
//! checked). GitLab names no commit's tree: a commit stands for its root tree (the folder trees
//! listed are Git's own ids), and a listing gives no sizes. It writes no trees of its own
//! (`writes_trees` false): RepoSync commits through `commit_files` and makes no proposals there.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use brulion_host::Http;
use brulion_qt::{base64, bytes_to_i32};
use brulion_qtjson::Value;
use brulion_qurl::Url;
use brulion_sync::Post;

use crate::client::detail::{cut, iso_utc_ms};
use crate::client::{
    Done, ErrorCode, FileChange, FileCommit, FileCommitResult, GitHubError, RepoId, Repository,
    Tree, TreeEntry, User, detail, object_of, text,
};
use crate::gitobjects::is_sha;
use crate::resthost::{Flavor, RestHost, RestInner};

const PAGE_SIZE: i32 = 100;
/// Pages of a tree's listing at most (100 000 entries): more is a folder too large to list.
const MAX_PAGES: i32 = 1000;

fn encoded(value: &str) -> String {
    brulion_qt::percent_encoded(value)
}

fn parse_error(what: &str) -> GitHubError {
    GitHubError::make(ErrorCode::Parse, what, 0)
}

fn entry_of(o: &Value, prefix: &str) -> TreeEntry {
    let path = text(o, "path");
    TreeEntry {
        path: path
            .strip_prefix(prefix)
            .map_or(path.clone(), str::to_owned),
        mode: text(o, "mode"),
        entry_type: text(o, "type"),
        sha: text(o, "id"),
        size: -1,
    }
}

fn commit_of(o: &Value) -> FileCommit {
    FileCommit {
        sha: text(o, "id"),
        message: cut(&text(o, "title"), 300),
        author: cut(&text(o, "author_name"), 200),
        when_ms: iso_utc_ms(&text(o, "authored_date")),
    }
}

/// One action of a commit.
fn action_of(change: &FileChange) -> Value {
    let action = if change.removed {
        "delete"
    } else if change.base.is_empty() {
        "create"
    } else {
        "update"
    };
    let mut members = vec![
        ("file_path", Value::from(change.path.as_str())),
        ("action", action.into()),
    ];
    if !change.removed {
        members.push(("encoding", "base64".into()));
        members.push(("content", base64::encode(&change.bytes).into()));
    }
    object_of(members)
}

fn project_path(repo: &RepoId) -> String {
    format!(
        "projects/{}",
        encoded(&format!("{}/{}", repo.owner, repo.name))
    )
}

/// Where a folder's tree is: the ref it was listed at and its path.
#[derive(Debug, Clone, Default)]
struct Place {
    git_ref: String,
    path: String,
}

fn tree_path(repo: &RepoId, place: &Place, recursive: bool, page: i32) -> String {
    let mut path = format!(
        "{}/repository/tree?ref={}",
        project_path(repo),
        encoded(&place.git_ref)
    );
    if !place.path.is_empty() {
        path.push_str(&format!("&path={}", encoded(&place.path)));
    }
    if recursive {
        path.push_str("&recursive=true");
    }
    path.push_str(&format!("&per_page={PAGE_SIZE}&page={page}"));
    path
}

/// Every entry of the listing of `place` (from page `page` on, after `got`).
fn list_tree(
    host: &Rc<RestInner>,
    repo: RepoId,
    place: Place,
    recursive: bool,
    page: i32,
    got: Vec<TreeEntry>,
    done: Done<Vec<TreeEntry>>,
) {
    let weak = Rc::downgrade(host);
    let path = tree_path(&repo, &place, recursive, page);
    host.request(
        "GET",
        &path,
        None,
        Box::new(move |error, reply| {
            let Some(host) = weak.upgrade() else {
                return;
            };
            let doc = crate::client::json_of(&reply.body);
            if error.is_error() || !doc.is_array() {
                let answer = if error.is_error() {
                    error
                } else {
                    parse_error("No tree in the answer")
                };
                done(answer, Vec::new());
                return;
            }
            let prefix = if place.path.is_empty() {
                String::new()
            } else {
                format!("{}/", place.path)
            };
            let mut got = got;
            got.extend(doc.items().iter().map(|v| entry_of(v, &prefix)));
            let next = bytes_to_i32(reply.header("x-next-page").as_bytes()).unwrap_or(0);
            if next <= page {
                done(GitHubError::default(), got);
                return;
            }
            if next > MAX_PAGES {
                done(
                    GitHubError::make(
                        ErrorCode::TooLarge,
                        "The folder has too many files to list",
                        0,
                    ),
                    Vec::new(),
                );
                return;
            }
            list_tree(&host, repo, place, recursive, next, got, done);
        }),
    );
}

fn create_file(
    host: &Rc<RestInner>,
    repo: &RepoId,
    path: &str,
    branch: &str,
    message: &str,
    content: &[u8],
    done: Done<String>,
) {
    let body = object_of(vec![
        ("branch", branch.into()),
        ("commit_message", message.into()),
        ("encoding", "base64".into()),
        ("content", base64::encode(content).into()),
    ]);
    // (The answer names no commit: the caller reads the branch's head after it.)
    host.api(
        "POST",
        &format!("{}/repository/files/{}", project_path(repo), encoded(path)),
        Some(body),
        Box::new(move |error, _| done(error, String::new())),
    );
}

#[derive(Default)]
struct GitLab {
    /// Folder trees listed (their id → where): what `tree` of such an id lists.
    places: Rc<RefCell<HashMap<String, Place>>>,
}

impl Flavor for GitLab {
    fn name(&self) -> &'static str {
        "GitLab"
    }

    fn api_prefix(&self) -> &'static str {
        "api/v4/"
    }

    fn authorization(&self, token: &str) -> (&'static str, String) {
        ("PRIVATE-TOKEN", token.to_owned())
    }

    fn user_of(&self, object: &Value) -> User {
        User {
            login: text(object, "username"),
            name: text(object, "name"),
            ..User::default()
        }
    }

    fn branch_path(&self, repo: &RepoId, name: &str) -> String {
        format!(
            "{}/repository/branches/{}",
            project_path(repo),
            encoded(name)
        )
    }

    fn branch_list_path(&self, repo: &RepoId, prefix: &str) -> String {
        format!(
            "{}/repository/branches?per_page=100&search=^{}",
            project_path(repo),
            encoded(prefix)
        )
    }

    fn commits_path(&self, repo: &RepoId, git_ref: &str, path: &str, count: usize) -> String {
        format!(
            "{}/repository/commits?ref_name={}&path={}&per_page={}",
            project_path(repo),
            encoded(git_ref),
            encoded(path),
            count
        )
    }

    fn file_commits_in(&self, list: &[Value], count: usize) -> Vec<FileCommit> {
        detail::file_commits_of(list, count, commit_of)
    }

    fn tree_of_commit(
        &self,
        _host: &Rc<RestInner>,
        _repo: &RepoId,
        commit: &str,
        done: Done<String>,
    ) {
        // (A commit stands for its root tree: tree() lists it by the commit.)
        done(GitHubError::default(), commit.to_owned());
    }

    fn repository(&self, host: &Rc<RestInner>, repo: &RepoId, done: Done<Repository>) {
        host.api(
            "GET",
            &project_path(repo),
            None,
            Box::new(move |error, doc| {
                let path = text(&doc, "path_with_namespace");
                let (owner, name) = match path.rfind('/') {
                    Some(at) => (&path[..at], &path[at + 1..]),
                    None => ("", path.as_str()),
                };
                let permissions = doc.get("permissions");
                // (Developer, 30, or more — through the project or its group.)
                let level = permissions
                    .get("project_access")
                    .get("access_level")
                    .to_int()
                    .max(permissions.get("group_access").get("access_level").to_int());
                let repository = Repository {
                    id: RepoId::new(owner, name),
                    default_branch: text(&doc, "default_branch"),
                    is_private: text(&doc, "visibility") != "public",
                    is_fork: doc.get("forked_from_project").is_object(),
                    archived: doc.get("archived").to_bool(),
                    empty: doc.get("empty_repo").to_bool(),
                    permissions_known: permissions.as_object().is_some_and(|o| !o.is_empty()),
                    can_push: level >= 30,
                    html_url: Url::new(&text(&doc, "web_url")),
                };
                let answer = if error.is_error() || !path.is_empty() {
                    error
                } else {
                    parse_error("No project in the answer")
                };
                done(answer, repository);
            }),
        );
    }

    /// `sha`: a commit (its root) or a folder's tree listed before by `folder`.
    fn tree(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        sha: &str,
        recursive: bool,
        done: Done<Tree>,
    ) {
        // A folder listed before, else a commit (its root).
        let place = self
            .places
            .borrow()
            .get(sha)
            .cloned()
            .unwrap_or_else(|| Place {
                git_ref: sha.to_owned(),
                path: String::new(),
            });
        let sha = sha.to_owned();
        list_tree(
            host,
            repo.clone(),
            place,
            recursive,
            1,
            Vec::new(),
            Box::new(move |error, entries| {
                let tree = if error.is_error() {
                    Tree::default()
                } else {
                    Tree {
                        sha,
                        entries,
                        truncated: false,
                    }
                };
                done(error, tree);
            }),
        );
    }

    fn folder(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        path: &str,
        git_ref: &str,
        done: Done<Vec<TreeEntry>>,
    ) {
        let places = Rc::clone(&self.places);
        let (path, git_ref) = (path.to_owned(), git_ref.to_owned());
        let place = Place {
            git_ref: git_ref.clone(),
            path: path.clone(),
        };
        list_tree(
            host,
            repo.clone(),
            place,
            false,
            1,
            Vec::new(),
            Box::new(move |error, entries| {
                for e in &entries {
                    if e.entry_type == "tree" {
                        places.borrow_mut().insert(
                            e.sha.clone(),
                            Place {
                                git_ref: git_ref.clone(),
                                path: if path.is_empty() {
                                    e.path.clone()
                                } else {
                                    format!("{path}/{}", e.path)
                                },
                            },
                        );
                    }
                }
                done(error, entries);
            }),
        );
    }

    fn blob(&self, host: &Rc<RestInner>, repo: &RepoId, sha: &str, done: Done<Vec<u8>>) {
        let sha_owned = sha.to_owned();
        host.bytes(
            &format!(
                "{}/repository/blobs/{}/raw",
                project_path(repo),
                encoded(sha)
            ),
            Box::new(move |error, content| {
                RestInner::verified_blob(&sha_owned, error, content, done);
            }),
        );
    }

    fn raw_file(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        commit: &str,
        path: &str,
        done: Done<Vec<u8>>,
    ) {
        host.bytes(
            &format!(
                "{}/repository/files/{}/raw?ref={}",
                project_path(repo),
                encoded(path),
                encoded(commit)
            ),
            done,
        );
    }

    /// A new file (an empty project's first commit); `branch` "" the project's default ("main"
    /// when it has none yet).
    fn put_file(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        path: &str,
        branch: &str,
        message: &str,
        content: &[u8],
        done: Done<String>,
    ) {
        if !branch.is_empty() {
            create_file(host, repo, path, branch, message, content, done);
            return;
        }
        let weak = Rc::downgrade(host);
        let (repo_id, path, message, content) = (
            repo.clone(),
            path.to_owned(),
            message.to_owned(),
            content.to_vec(),
        );
        self.repository(
            host,
            repo,
            Box::new(move |error, repository| {
                let Some(host) = weak.upgrade() else {
                    return;
                };
                if error.is_error() {
                    done(error, String::new());
                    return;
                }
                let branch = if repository.default_branch.is_empty() {
                    "main"
                } else {
                    repository.default_branch.as_str()
                };
                create_file(&host, &repo_id, &path, branch, &message, &content, done);
            }),
        );
    }

    /// One commit of actions (POST …/repository/commits); its tree: the commit.
    fn write_files(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        branch: &str,
        changes: &[FileChange],
        message: &str,
        done: Done<FileCommitResult>,
    ) {
        let actions: Vec<Value> = changes.iter().map(action_of).collect();
        let body = object_of(vec![
            ("branch", branch.into()),
            ("commit_message", message.into()),
            ("actions", Value::Array(actions)),
        ]);
        host.api(
            "POST",
            &format!("{}/repository/commits", project_path(repo)),
            Some(body),
            Box::new(move |error, doc| {
                let commit = text(&doc, "id");
                let answer = if error.is_error() || is_sha(&commit) {
                    error
                } else {
                    parse_error("No commit in the answer")
                };
                done(
                    answer,
                    FileCommitResult {
                        commit: commit.clone(),
                        tree: commit,
                    },
                );
            }),
        );
    }
}

/// GitLab's REST API as a [`RepoHost`](crate::RepoHost).
#[derive(Debug, Clone, Copy)]
pub struct GitLabClient;

impl GitLabClient {
    /// The client of the server at `base` ("https://gitlab.com").
    pub fn create(http: Rc<dyn Http>, post: Post, base: &Url) -> RestHost {
        RestHost::new(http, post, base.clone(), Box::new(GitLab::default()))
    }
}
