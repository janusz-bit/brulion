//! A Forgejo or Gitea server (Codeberg, a server of one's own) as a [`RepoHost`] (`forgejo.h`):
//! its REST API (/api/v1) for a notebook kept in a repository there — the branch's head, trees,
//! blobs, the contents API, a file's commits — and commits through ChangeFiles (POST
//! …/contents: the files of one commit, each with the blob it came from, so a file changed there
//! meanwhile is refused). It writes no trees of its own (`writes_trees` false): RepoSync commits
//! through `commit_files` and makes no proposals.

use std::rc::Rc;

use brulion_host::Http;
use brulion_qt::base64;
use brulion_qtjson::Value;
use brulion_qurl::Url;
use brulion_sync::Post;

use crate::address::encode_path;
use crate::client::{
    Done, ErrorCode, FileChange, FileCommit, FileCommitResult, GitHubError, RepoId, Repository,
    Tree, TreeEntry, User, detail, object_of, text,
};
use crate::gitobjects::is_sha;
use crate::resthost::{Flavor, RestHost, RestInner};

fn query_value(value: &str) -> String {
    brulion_qt::percent_encoded(value)
}

fn parse_error(what: &str) -> GitHubError {
    GitHubError::make(ErrorCode::Parse, what, 0)
}

fn repo_path(repo: &RepoId) -> String {
    format!(
        "repos/{}/{}",
        encode_path(&repo.owner),
        encode_path(&repo.name)
    )
}

/// One file of a ChangeFiles.
fn change_of(change: &FileChange) -> Value {
    let operation = if change.removed {
        "delete"
    } else if change.base.is_empty() {
        "create"
    } else {
        "update"
    };
    let mut members = vec![
        ("path", Value::from(change.path.as_str())),
        ("operation", operation.into()),
    ];
    if !change.removed {
        members.push(("content", base64::encode(&change.bytes).into()));
    }
    // (The blob this device's version came from: a file changed there meanwhile is refused.)
    if !change.base.is_empty() {
        members.push(("sha", change.base.as_str().into()));
    }
    object_of(members)
}

struct Forgejo;

impl Flavor for Forgejo {
    fn name(&self) -> &'static str {
        "Forgejo"
    }

    fn api_prefix(&self) -> &'static str {
        "api/v1/"
    }

    fn authorization(&self, token: &str) -> (&'static str, String) {
        ("Authorization", format!("token {token}"))
    }

    fn user_of(&self, object: &Value) -> User {
        User {
            login: text(object, "login"),
            name: text(object, "full_name"),
            ..User::default()
        }
    }

    fn branch_path(&self, repo: &RepoId, name: &str) -> String {
        format!("{}/branches/{}", repo_path(repo), encode_path(name))
    }

    fn branch_list_path(&self, repo: &RepoId, _prefix: &str) -> String {
        format!("{}/branches?limit=100", repo_path(repo))
    }

    fn commits_path(&self, repo: &RepoId, git_ref: &str, path: &str, count: usize) -> String {
        format!(
            "{}/commits?sha={}&path={}&limit={}&stat=false",
            repo_path(repo),
            query_value(git_ref),
            query_value(path),
            count
        )
    }

    fn file_commits_in(&self, list: &[Value], count: usize) -> Vec<FileCommit> {
        detail::file_commits_of(list, count, detail::github_commit_of)
    }

    fn tree_of_commit(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        commit: &str,
        done: Done<String>,
    ) {
        host.api(
            "GET",
            &format!("{}/git/commits/{commit}", repo_path(repo)),
            None,
            Box::new(move |error, doc| {
                let tree = doc.get("commit").get("tree").get("sha").to_qstring();
                let answer = if error.is_error() || is_sha(&tree) {
                    error
                } else {
                    parse_error("No tree in the answer")
                };
                done(answer, tree);
            }),
        );
    }

    fn repository(&self, host: &Rc<RestInner>, repo: &RepoId, done: Done<Repository>) {
        host.api(
            "GET",
            &repo_path(repo),
            None,
            Box::new(move |error, doc| {
                let repository = if error.is_error() {
                    Repository::default()
                } else {
                    detail::repository_of(&doc)
                };
                done(error, repository);
            }),
        );
    }

    fn tree(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        sha: &str,
        recursive: bool,
        done: Done<Tree>,
    ) {
        host.api(
            "GET",
            &format!(
                "{}/git/trees/{}{}",
                repo_path(repo),
                encode_path(sha),
                if recursive {
                    "?recursive=true&per_page=100000"
                } else {
                    ""
                }
            ),
            None,
            Box::new(move |error, doc| {
                let tree = if error.is_error() {
                    Tree::default()
                } else {
                    detail::tree_of(&doc)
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
        let place = if path.is_empty() {
            String::new()
        } else {
            format!("/{}", encode_path(path))
        };
        host.api(
            "GET",
            &format!(
                "{}/contents{place}?ref={}",
                repo_path(repo),
                query_value(git_ref)
            ),
            None,
            Box::new(move |error, doc| {
                if error.is_error() || !doc.is_array() {
                    let answer = if error.is_error() {
                        error
                    } else {
                        GitHubError::make(ErrorCode::NotFound, "Not a folder", 404)
                    };
                    done(answer, Vec::new());
                    return;
                }
                let entries = doc
                    .items()
                    .iter()
                    .map(|o| {
                        let kind = text(o, "type");
                        TreeEntry {
                            path: text(o, "name"),
                            mode: String::new(),
                            entry_type: crate::client::folder_entry_type(&kind).to_owned(),
                            sha: text(o, "sha"),
                            size: o.get("size").to_integer_or(-1),
                        }
                    })
                    .collect();
                done(GitHubError::default(), entries);
            }),
        );
    }

    fn blob(&self, host: &Rc<RestInner>, repo: &RepoId, sha: &str, done: Done<Vec<u8>>) {
        let sha_owned = sha.to_owned();
        host.api(
            "GET",
            &format!("{}/git/blobs/{}", repo_path(repo), encode_path(sha)),
            None,
            Box::new(move |error, doc| {
                let bytes = base64::decode_lenient(text(&doc, "content").as_bytes());
                RestInner::verified_blob(&sha_owned, error, bytes, done);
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
                "{}/raw/{}?ref={}",
                repo_path(repo),
                encode_path(path),
                query_value(commit)
            ),
            done,
        );
    }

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
    ) {
        let mut members = vec![
            ("message", Value::from(message)),
            ("content", base64::encode(content).into()),
        ];
        // ("" the default branch: an empty repository's first file makes it.)
        if !branch.is_empty() {
            members.push(("branch", branch.into()));
        }
        host.api(
            "POST",
            &format!("{}/contents/{}", repo_path(repo), encode_path(path)),
            Some(object_of(members)),
            Box::new(move |error, doc| {
                let sha = doc.get("commit").get("sha").to_qstring();
                let answer = if error.is_error() || is_sha(&sha) {
                    error
                } else {
                    parse_error("No commit in the answer")
                };
                done(answer, sha);
            }),
        );
    }

    fn write_files(
        &self,
        host: &Rc<RestInner>,
        repo: &RepoId,
        branch: &str,
        changes: &[FileChange],
        message: &str,
        done: Done<FileCommitResult>,
    ) {
        let files: Vec<Value> = changes.iter().map(change_of).collect();
        let body = object_of(vec![
            ("branch", branch.into()),
            ("message", message.into()),
            ("files", Value::Array(files)),
        ]);
        let weak = Rc::downgrade(host);
        let repo = repo.clone();
        host.api(
            "POST",
            &format!("{}/contents", repo_path(&repo)),
            Some(body),
            Box::new(move |error, doc| {
                let commit = doc.get("commit").get("sha").to_qstring();
                let host = weak.upgrade();
                let Some(host) = host.filter(|_| !error.is_error() && is_sha(&commit)) else {
                    let answer = if error.is_error() {
                        error
                    } else {
                        parse_error("No commit in the answer")
                    };
                    done(answer, FileCommitResult::default());
                    return;
                };
                let made = commit.clone();
                Forgejo.tree_of_commit(
                    &host,
                    &repo,
                    &commit,
                    Box::new(move |tree_error, tree| {
                        done(tree_error, FileCommitResult { commit: made, tree });
                    }),
                );
            }),
        );
    }
}

/// Forgejo's and Gitea's REST API as a [`RepoHost`](crate::RepoHost).
#[derive(Debug, Clone, Copy)]
pub struct ForgejoClient;

impl ForgejoClient {
    /// The client of the server at `base` ("https://codeberg.org").
    pub fn create(http: Rc<dyn Http>, post: Post, base: &Url) -> RestHost {
        RestHost::new(http, post, base.clone(), Box::new(Forgejo))
    }
}
