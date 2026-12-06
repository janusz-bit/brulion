//! The GitHub REST API (<https://docs.github.com/rest>, version 2022-11-28) as Brulion uses it:
//! repositories, branches, trees, blobs, commits, references, forks, pull requests, the contents
//! API and GitHub Pages, plus raw.githubusercontent.com for files of public repositories without
//! a token (`client.h`, `client.cpp`).
//!
//! Every call answers through its callback exactly once, from the event loop (never inside the
//! call), unless the client is dropped first; [`RepoHost::cancel`] answers every open call with
//! Cancelled. Requests go to api.github.com and raw.githubusercontent.com only.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use brulion_host::{Header, Http, HttpRequest};
use brulion_log::{ScopedSecret, redact};
use brulion_qt::{
    bytes_to_i32, bytes_to_i64, date_time_from_iso, from_latin1, from_utf8, simplified,
};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::Url;
use brulion_sync::Post;

use crate::address::{API_HOST, RAW_HOST, encode_path};
use crate::gitobjects::{blob_sha, is_sha};
use crate::transport::{Handler, Reply, Transport};

/// What a failed request was, by kind; the app translates the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ErrorCode {
    #[default]
    None,
    /// 401: the token is wrong, expired or revoked.
    Auth,
    /// 403: the token may not do this (scopes, a fine-grained token's repositories, SSO).
    Forbidden,
    /// 403 / 429 with the limit used up, or a secondary limit (`reset_at`, `retry_after_seconds`).
    RateLimited,
    /// 404: no such repository, branch, file — or a private one the token cannot see.
    NotFound,
    /// 409 "Git Repository is empty.": no commit yet.
    EmptyRepository,
    /// Any other 409.
    Conflict,
    /// 422: the branch moved meanwhile (a reference update that is no fast-forward).
    NotFastForward,
    /// Any other 422 (a pull request that exists, a branch name taken, …).
    Validation,
    /// 5xx.
    Server,
    /// No HTTP answer (offline, DNS, TLS, refused, CORS in the browser).
    Network,
    /// No answer in time.
    Timeout,
    /// An answer that is not what the API sends.
    Parse,
    /// Downloaded bytes that are not the blob the tree names.
    Integrity,
    /// A tree or file beyond what the API returns (or Brulion takes).
    TooLarge,
    Cancelled,
}

/// A failed request (`GitHubError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubError {
    pub code: ErrorCode,
    /// HTTP status (0: none).
    pub status: i32,
    /// Technical (English, redacted): GitHub's message or the transport's.
    pub message: String,
    /// RateLimited: when the limit resets (X-RateLimit-Reset), ms since epoch (0 = unknown) …
    pub reset_at: i64,
    /// … or how long to wait (Retry-After: a secondary limit), seconds (-1 = unknown).
    pub retry_after_seconds: i32,
}

impl Default for GitHubError {
    fn default() -> Self {
        GitHubError {
            code: ErrorCode::None,
            status: 0,
            message: String::new(),
            reset_at: 0,
            retry_after_seconds: -1,
        }
    }
}

impl GitHubError {
    pub fn is_error(&self) -> bool {
        self.code != ErrorCode::None
    }

    /// Failures after which continuing is pointless: Auth, RateLimited, Network, Timeout,
    /// Cancelled.
    pub fn is_fatal(&self) -> bool {
        matches!(
            self.code,
            ErrorCode::Auth
                | ErrorCode::RateLimited
                | ErrorCode::Network
                | ErrorCode::Timeout
                | ErrorCode::Cancelled
        )
    }

    /// An error of `code` with `message` (secrets masked) and the HTTP `status`.
    pub fn make(code: ErrorCode, message: &str, status: i32) -> GitHubError {
        GitHubError {
            code,
            status,
            message: redact(message),
            ..GitHubError::default()
        }
    }
}

/// "auth", "forbidden", "rate-limited", "not-found", "empty-repository", "conflict",
/// "not-fast-forward", "validation", "server", "network", "timeout", "parse", "integrity",
/// "too-large", "cancelled"; "" for None.
pub fn error_code_name(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::None => "",
        ErrorCode::Auth => "auth",
        ErrorCode::Forbidden => "forbidden",
        ErrorCode::RateLimited => "rate-limited",
        ErrorCode::NotFound => "not-found",
        ErrorCode::EmptyRepository => "empty-repository",
        ErrorCode::Conflict => "conflict",
        ErrorCode::NotFastForward => "not-fast-forward",
        ErrorCode::Validation => "validation",
        ErrorCode::Server => "server",
        ErrorCode::Network => "network",
        ErrorCode::Timeout => "timeout",
        ErrorCode::Parse => "parse",
        ErrorCode::Integrity => "integrity",
        ErrorCode::TooLarge => "too-large",
        ErrorCode::Cancelled => "cancelled",
    }
}

/// An empty URL (`QUrl()`).
pub fn no_url() -> Url {
    Url::new("")
}

/// owner/name of a repository.
#[derive(Debug, Clone, PartialEq, Eq, Default, Hash)]
pub struct RepoId {
    pub owner: String,
    pub name: String,
}

impl RepoId {
    pub fn new(owner: impl Into<String>, name: impl Into<String>) -> Self {
        RepoId {
            owner: owner.into(),
            name: name.into(),
        }
    }

    pub fn is_valid(&self) -> bool {
        !self.owner.is_empty() && !self.name.is_empty()
    }

    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub id: RepoId,
    pub default_branch: String,
    pub is_private: bool,
    pub is_fork: bool,
    pub archived: bool,
    /// No commit yet (Forgejo's `empty`, GitLab's `empty_repo`; GitHub answers 409 instead).
    pub empty: bool,
    /// What the token may do here (GitHub sends `permissions` only to a signed-in user).
    pub permissions_known: bool,
    pub can_push: bool,
    pub html_url: Url,
}

impl Default for Repository {
    fn default() -> Self {
        Repository {
            id: RepoId::default(),
            default_branch: String::new(),
            is_private: false,
            is_fork: false,
            archived: false,
            empty: false,
            permissions_known: false,
            can_push: false,
            html_url: no_url(),
        }
    }
}

/// A branch's newest commit.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchHead {
    pub name: String,
    /// Sha of the commit.
    pub commit: String,
    /// Sha of its root tree.
    pub tree: String,
    /// Of the answer, for the next request's If-None-Match.
    pub etag: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    /// Relative to the tree asked for.
    pub path: String,
    /// "100644", "100755", "120000", "160000", "040000".
    pub mode: String,
    /// "blob", "tree", "commit".
    pub entry_type: String,
    pub sha: String,
    /// Blobs; -1 unknown.
    pub size: i64,
}

impl Default for TreeEntry {
    fn default() -> Self {
        TreeEntry {
            path: String::new(),
            mode: String::new(),
            entry_type: String::new(),
            sha: String::new(),
            size: -1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tree {
    pub sha: String,
    pub entries: Vec<TreeEntry>,
    /// GitHub left entries out (above 100 000 entries or 7 MB).
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct User {
    pub login: String,
    pub name: String,
    /// The classic token's scopes (X-OAuth-Scopes); a fine-grained token sends none.
    pub scopes: Vec<String>,
    pub scopes_known: bool,
}

/// A commit that changed a file ([`RepoHost::commits`]): its id, its message's first line, who
/// wrote it and when.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileCommit {
    pub sha: String,
    pub message: String,
    /// The commit's author's name ("" none).
    pub author: String,
    /// ms since the epoch (UTC); `None` when the answer's date is no ISO date. A date without a
    /// zone is read as UTC.
    pub when_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    pub number: i32,
    pub html_url: Url,
    pub title: String,
    /// "open" | "closed".
    pub state: String,
    pub merged: bool,
    /// The proposal's branch.
    pub head_ref: String,
    /// The owner of the repository holding it.
    pub head_owner: String,
}

impl Default for PullRequest {
    fn default() -> Self {
        PullRequest {
            number: 0,
            html_url: no_url(),
            title: String::new(),
            state: String::new(),
            merged: false,
            head_ref: String::new(),
            head_owner: String::new(),
        }
    }
}

/// One entry of a new tree: a file written (content inline for text, else an uploaded blob's sha)
/// or removed (neither).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTreeEntry {
    /// From the repository's root.
    pub path: String,
    pub mode: String,
    /// A blob ([`RepoHost::create_blob`]).
    pub sha: Option<String>,
    /// UTF-8 text GitHub stores as the file.
    pub content: Option<Vec<u8>>,
}

impl NewTreeEntry {
    pub fn new(path: impl Into<String>) -> Self {
        NewTreeEntry {
            path: path.into(),
            mode: crate::gitobjects::FILE_MODE.to_owned(),
            sha: None,
            content: None,
        }
    }

    pub fn is_deletion(&self) -> bool {
        self.sha.is_none() && self.content.is_none()
    }
}

/// A repository's GitHub Pages site (publishing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagesSite {
    /// Where it is served ("https://jan.github.io/notatki/", or its custom domain).
    pub html_url: Url,
    /// "built", "building", "errored", … ("" unknown).
    pub status: String,
    /// Served from this branch …
    pub branch: String,
    /// … and its folder: "/" or "/docs".
    pub path: String,
    /// The custom domain ("" none).
    pub cname: String,
}

impl Default for PagesSite {
    fn default() -> Self {
        PagesSite {
            html_url: no_url(),
            status: String::new(),
            branch: String::new(),
            path: String::new(),
            cname: String::new(),
        }
    }
}

/// The rate limit of the last answer that named one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimit {
    pub limit: i32,
    pub remaining: i32,
    /// ms since epoch.
    pub reset_at: i64,
}

impl Default for RateLimit {
    fn default() -> Self {
        RateLimit {
            limit: -1,
            remaining: -1,
            reset_at: 0,
        }
    }
}

/// One file of a commit made without trees ([`RepoHost::commit_files`]): from the repository's
/// root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    /// The file's new content.
    pub bytes: Vec<u8>,
    /// Deleted (no bytes).
    pub removed: bool,
    pub mode: String,
    /// The blob this device's version came from ("" a new file): a host that checks each file
    /// (Forgejo's ChangeFiles) refuses a change of a file that moved on meanwhile.
    pub base: String,
}

/// What [`RepoHost::commit_files`] made: the new commit and its root tree.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileCommitResult {
    pub commit: String,
    pub tree: String,
}

/// A callback with an error and a value.
pub type Done<T> = Box<dyn FnOnce(GitHubError, T)>;
/// A callback with an error.
pub type Finished = Box<dyn FnOnce(GitHubError)>;
/// [`RepoHost::branch`]'s callback: the error, the head, and whether the branch is unchanged.
pub type BranchDone = Box<dyn FnOnce(GitHubError, BranchHead, bool)>;

/// A Git host as RepoSync uses one ([`GitHubClient`]; other hosts — Forgejo, GitLab — through
/// their own REST APIs): a repository's branches, trees, blobs, commits, forks and pull requests.
/// Asynchronous; every callback runs exactly once from the event loop, unless the host is dropped
/// first; `cancel` answers every open call with Cancelled.
pub trait RepoHost {
    /// A token is set (writes need one).
    fn has_token(&self) -> bool;
    /// The access token ("" none: public repositories, read only), masked in every log line.
    fn set_token(&self, token: &str);
    fn cancel(&self);
    fn user(&self, done: Done<User>);
    fn repository(&self, repo: &RepoId, done: Done<Repository>);
    fn branch(&self, repo: &RepoId, name: &str, etag: &str, done: BranchDone);
    fn branch_names(&self, repo: &RepoId, prefix: &str, done: Done<Vec<String>>);
    fn tree(&self, repo: &RepoId, sha: &str, recursive: bool, done: Done<Tree>);
    fn folder(&self, repo: &RepoId, path: &str, git_ref: &str, done: Done<Vec<TreeEntry>>);
    fn blob(&self, repo: &RepoId, sha: &str, done: Done<Vec<u8>>);
    fn raw_file(&self, repo: &RepoId, commit: &str, path: &str, done: Done<Vec<u8>>);
    fn commits(
        &self,
        repo: &RepoId,
        git_ref: &str,
        path: &str,
        limit: i32,
        done: Done<Vec<FileCommit>>,
    );
    fn create_blob(&self, repo: &RepoId, content: &[u8], done: Done<String>);
    fn create_tree(
        &self,
        repo: &RepoId,
        base_tree: &str,
        entries: &[NewTreeEntry],
        done: Done<String>,
    );
    fn create_commit(
        &self,
        repo: &RepoId,
        message: &str,
        tree: &str,
        parents: &[String],
        done: Done<String>,
    );
    fn update_branch(&self, repo: &RepoId, branch: &str, sha: &str, done: Finished);
    fn create_branch(&self, repo: &RepoId, branch: &str, sha: &str, done: Finished);
    fn create_fork(&self, repo: &RepoId, done: Done<Repository>);
    fn create_pull_request(
        &self,
        repo: &RepoId,
        title: &str,
        body: &str,
        head: &str,
        base: &str,
        done: Done<PullRequest>,
    );
    fn pull_request(&self, repo: &RepoId, number: i32, done: Done<PullRequest>);
    fn put_file(
        &self,
        repo: &RepoId,
        path: &str,
        branch: &str,
        message: &str,
        content: &[u8],
        done: Done<String>,
    );

    /// The host writes trees and commits of its own ([`RepoHost::create_blob`],
    /// [`RepoHost::create_tree`], [`RepoHost::create_commit`], [`RepoHost::update_branch`]:
    /// GitHub); a host that does not commits through [`RepoHost::commit_files`] alone — and makes
    /// no proposals.
    fn writes_trees(&self) -> bool {
        true
    }

    /// One commit of `changes` on `branch`, whose head must still be `parent` (NotFastForward
    /// when it moved): the new commit and tree. Hosts that write trees answer Validation.
    fn commit_files(
        &self,
        repo: &RepoId,
        branch: &str,
        parent: &str,
        changes: &[FileChange],
        message: &str,
        done: Done<FileCommitResult>,
    );
}

// ---- What the JSON of a host says ---------------------------------------------------------------

/// The text of a JSON member, "" when it is none.
pub(crate) fn text(value: &Value, key: &str) -> String {
    value.get(key).to_qstring()
}

/// `QUrl(text)`.
pub(crate) fn url_of(text: &str) -> Url {
    Url::new(text)
}

/// The type a contents listing's entry of this kind has in a tree.
pub(crate) fn folder_entry_type(kind: &str) -> &'static str {
    match kind {
        "dir" => "tree",
        "submodule" => "commit",
        _ => "blob",
    }
}

/// The parsed body (`QJsonDocument::fromJson`): the document, or undefined (a null document).
pub(crate) fn json_of(body: &[u8]) -> Value {
    parse(body).unwrap_or(Value::Undefined)
}

pub(crate) fn compact(value: Value) -> Vec<u8> {
    to_json(&value, JsonFormat::Compact).into_bytes()
}

pub(crate) fn object_of(members: Vec<(&str, Value)>) -> Value {
    let mut object = Object::new();
    for (key, value) in members {
        object.insert(key, value);
    }
    Value::Object(object)
}

fn repository_of(object: &Value) -> Repository {
    let permissions = object.get("permissions");
    Repository {
        id: RepoId::new(
            object.get("owner").get("login").to_qstring(),
            text(object, "name"),
        ),
        default_branch: text(object, "default_branch"),
        is_private: object.get("private").to_bool(),
        is_fork: object.get("fork").to_bool(),
        archived: object.get("archived").to_bool(),
        empty: object.get("empty").to_bool(),
        permissions_known: permissions.is_object(),
        can_push: permissions.get("push").to_bool(),
        html_url: url_of(&text(object, "html_url")),
    }
}

fn pull_request_of(object: &Value) -> PullRequest {
    let head = object.get("head");
    PullRequest {
        number: object.get("number").to_int(),
        html_url: url_of(&text(object, "html_url")),
        title: text(object, "title"),
        state: text(object, "state"),
        merged: object.get("merged").to_bool() || !text(object, "merged_at").is_empty(),
        head_ref: text(head, "ref"),
        head_owner: head.get("repo").get("owner").get("login").to_qstring(),
    }
}

fn tree_entry_of(object: &Value) -> TreeEntry {
    TreeEntry {
        path: text(object, "path"),
        mode: text(object, "mode"),
        entry_type: text(object, "type"),
        sha: text(object, "sha"),
        size: object.get("size").to_integer_or(-1),
    }
}

fn tree_of(object: &Value) -> Tree {
    Tree {
        sha: text(object, "sha"),
        truncated: object.get("truncated").to_bool(),
        entries: object
            .get("tree")
            .items()
            .iter()
            .map(tree_entry_of)
            .collect(),
    }
}

fn pages_site_of(object: &Value) -> PagesSite {
    let source = object.get("source");
    PagesSite {
        html_url: url_of(&text(object, "html_url")),
        status: text(object, "status"),
        branch: text(source, "branch"),
        path: text(source, "path"),
        cname: text(object, "cname"),
    }
}

/// The id of what a call of the Git database API made.
fn sha_of(object: &Value) -> String {
    text(object, "sha")
}

/// The id of the commit a write of the contents API made.
fn commit_sha_of(object: &Value) -> String {
    sha_of(object.get("commit"))
}

/// GitHub's JSON of a repository and of a tree — Forgejo's has the same shape.
pub(crate) mod detail {
    use super::*;

    pub(crate) fn repository_of(object: &Value) -> Repository {
        super::repository_of(object)
    }

    pub(crate) fn tree_of(object: &Value) -> Tree {
        super::tree_of(object)
    }

    /// One commit of GitHub's JSON of a file's commits (Forgejo's too).
    pub(crate) fn github_commit_of(object: &Value) -> FileCommit {
        let commit = object.get("commit");
        let author = commit.get("author");
        let message = text(commit, "message");
        let first_line = message.split('\n').next().unwrap_or("");
        FileCommit {
            sha: text(object, "sha"),
            message: cut(first_line, 300),
            author: cut(&text(author, "name"), 200),
            when_ms: iso_utc_ms(&text(author, "date")),
        }
    }

    /// The first `count` commits of `list` read by `of` (those without a commit id left out).
    pub(crate) fn file_commits_of(
        list: &[Value],
        count: usize,
        of: fn(&Value) -> FileCommit,
    ) -> Vec<FileCommit> {
        let mut commits = Vec::new();
        for value in list {
            let commit = of(value);
            if is_sha(&commit.sha) {
                commits.push(commit);
            }
            if commits.len() >= count {
                break;
            }
        }
        commits
    }

    /// Nothing when `bytes` are blob `sha`, else Integrity.
    pub(crate) fn verified_blob(sha: &str, bytes: &[u8]) -> GitHubError {
        // (Only the blob asked for: its bytes must be it.)
        if blob_sha(bytes) == sha {
            GitHubError::default()
        } else {
            GitHubError::make(ErrorCode::Integrity, "The server sent another blob", 0)
        }
    }

    /// `QString::left(n)` in UTF-16 units, never inside a surrogate pair.
    pub(crate) fn cut(text: &str, units: usize) -> String {
        let mut used = 0;
        let mut end = 0;
        for (i, c) in text.char_indices() {
            used += c.len_utf16();
            if used > units {
                break;
            }
            end = i + c.len_utf8();
        }
        text[..end].to_owned()
    }

    /// `QDateTime::fromString(text, Qt::ISODate).toUTC()` in ms since the epoch.
    pub(crate) fn iso_utc_ms(text: &str) -> Option<i64> {
        let date = date_time_from_iso(text)?;
        // Days since 1970-01-01 of the civil date (Howard Hinnant's algorithm).
        let (year, month, day) = (
            i64::from(date.year),
            i64::from(date.month),
            i64::from(date.day),
        );
        let y = if month <= 2 { year - 1 } else { year };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (month + 9) % 12;
        let doy = (153 * mp + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        let seconds = days * 86_400
            + i64::from(date.hour) * 3600
            + i64::from(date.minute) * 60
            + i64::from(date.second)
            - i64::from(date.offset_seconds().unwrap_or(0));
        Some(seconds * 1000 + i64::from(date.msec))
    }
}

// ---- GitHubClient --------------------------------------------------------------------------------

/// X-RateLimit-Reset (seconds since the epoch) in ms since the epoch; 0 when missing or out of
/// range (no overflow on a bogus header).
fn rate_limit_reset_ms(reply: &Reply) -> i64 {
    match bytes_to_i64(reply.header("x-ratelimit-reset").trim().as_bytes()) {
        Some(seconds) if seconds > 0 && seconds <= i64::MAX / 1000 => seconds * 1000,
        _ => 0,
    }
}

/// GitHub's explanation of a failed request: "message" and the "errors" it lists.
fn message_of(body: &[u8]) -> String {
    let doc = json_of(body);
    if !doc.is_object() {
        return simplified(&from_utf8(&body[..body.len().min(200)]));
    }
    let mut message = text(&doc, "message");
    for error in doc.get("errors").items() {
        let shown = if error.is_object() {
            text(error, "message")
        } else {
            error.to_qstring()
        };
        let part = if shown.is_empty() {
            error.get("code").to_qstring()
        } else {
            shown
        };
        if !part.is_empty() {
            if !message.is_empty() {
                message.push_str(": ");
            }
            message.push_str(&part);
        }
    }
    message
}

/// The error of a finished request (status, headers, GitHub's JSON message).
pub(crate) fn error_of(reply: &Reply) -> GitHubError {
    use ErrorCode as C;
    let status = reply.status;
    if status == crate::transport::CANCELLED_STATUS {
        return GitHubError::make(C::Cancelled, "Cancelled", 0);
    }
    if status == 0 {
        let code = if reply.timed_out {
            C::Timeout
        } else {
            C::Network
        };
        return GitHubError::make(code, &reply.network_error, 0);
    }
    let message = message_of(&reply.body);
    let lower = |text: &str| brulion_util::unicode::to_lower(text);
    if status == 401 {
        return GitHubError::make(C::Auth, &message, status);
    }
    if status == 403 || status == 429 {
        let remaining = reply.header("x-ratelimit-remaining").trim();
        let retry_after = reply.header("retry-after").trim();
        if status == 429
            || remaining == "0"
            || !retry_after.is_empty()
            || lower(&message).contains("rate limit")
        {
            let mut error = GitHubError::make(C::RateLimited, &message, status);
            if remaining == "0" {
                error.reset_at = rate_limit_reset_ms(reply);
            }
            if let Some(seconds) = bytes_to_i32(retry_after.as_bytes()) {
                if seconds >= 0 {
                    error.retry_after_seconds = seconds;
                }
            }
            return error;
        }
        return GitHubError::make(C::Forbidden, &message, status);
    }
    if status == 404 || status == 410 {
        return GitHubError::make(C::NotFound, &message, status);
    }
    if status == 409 {
        let empty = lower(&message).contains("is empty");
        return GitHubError::make(
            if empty {
                C::EmptyRepository
            } else {
                C::Conflict
            },
            &message,
            status,
        );
    }
    if status == 422 {
        let m = lower(&message);
        let fast_forward = m.contains("fast forward") || m.contains("fast-forward");
        return GitHubError::make(
            if fast_forward {
                C::NotFastForward
            } else {
                C::Validation
            },
            &message,
            status,
        );
    }
    if status == 413 {
        return GitHubError::make(C::TooLarge, &message, status);
    }
    if status >= 500 {
        return GitHubError::make(C::Server, &message, status);
    }
    GitHubError::make(C::Validation, &message, status)
}

/// A callback of [`GitHubInner::api`]: the error, the JSON (undefined: none) and the reply.
type Json = Box<dyn FnOnce(GitHubError, Value, &Reply)>;

fn path_of(repo: &RepoId) -> String {
    format!(
        "repos/{}/{}",
        encode_path(&repo.owner),
        encode_path(&repo.name)
    )
}

fn query_value(value: &str) -> String {
    brulion_qt::percent_encoded(value)
}

fn api_url(encoded_path: &str) -> String {
    format!("https://{API_HOST}/{encoded_path}")
}

/// Whether an answer holds what was asked for (else it is a Parse error).
trait HoldsAnswer {
    fn holds_answer(&self) -> bool;
}

impl HoldsAnswer for Repository {
    fn holds_answer(&self) -> bool {
        self.id.is_valid()
    }
}

impl HoldsAnswer for PullRequest {
    fn holds_answer(&self) -> bool {
        self.number > 0
    }
}

impl HoldsAnswer for Tree {
    fn holds_answer(&self) -> bool {
        !self.sha.is_empty()
    }
}

impl HoldsAnswer for String {
    fn holds_answer(&self) -> bool {
        !self.is_empty()
    }
}

impl HoldsAnswer for PagesSite {
    fn holds_answer(&self) -> bool {
        self.html_url.is_valid() || !self.branch.is_empty()
    }
}

/// The handler of an API call answering `done` with what `read` takes from GitHub's JSON object:
/// the request's error, or Parse with `missing` when the answer holds nothing.
fn answer<T: HoldsAnswer + Default + 'static>(
    done: Done<T>,
    read: fn(&Value) -> T,
    missing: &'static str,
) -> Json {
    Box::new(move |error, doc, reply| {
        if error.is_error() {
            done(error, T::default());
            return;
        }
        let value = read(&doc);
        if value.holds_answer() {
            done(GitHubError::default(), value);
        } else {
            done(
                GitHubError::make(ErrorCode::Parse, missing, reply.status),
                value,
            );
        }
    })
}

/// The handler of a download answering `done` with the bytes, or the request's error.
fn bytes_answer(done: Done<Vec<u8>>) -> Handler {
    Box::new(move |reply| {
        if reply.status < 200 || reply.status >= 300 {
            done(error_of(reply), Vec::new());
            return;
        }
        done(GitHubError::default(), reply.body.clone());
    })
}

fn finished(done: Finished) -> Json {
    Box::new(move |error, _, _| done(error))
}

type Headers = Vec<(&'static str, String)>;

pub(crate) struct GitHubInner {
    transport: Transport,
    token: RefCell<String>,
    secret: RefCell<ScopedSecret<'static>>,
    browser: Cell<bool>,
    timeout_ms: Cell<u32>,
    requests: Cell<i32>,
    rate_limit: Cell<RateLimit>,
}

/// The GitHub REST client (`GitHubClient`).
pub struct GitHubClient {
    inner: Rc<GitHubInner>,
}

impl std::fmt::Debug for GitHubClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubClient")
            .field("requests", &self.inner.requests.get())
            .finish_non_exhaustive()
    }
}

impl GitHubInner {
    fn note_rate_limit(&self, reply: &Reply) {
        let Some(limit) = bytes_to_i32(reply.header("x-ratelimit-limit").trim().as_bytes()) else {
            return;
        };
        let remaining =
            bytes_to_i32(reply.header("x-ratelimit-remaining").trim().as_bytes()).unwrap_or(0);
        self.rate_limit.set(RateLimit {
            limit,
            remaining,
            reset_at: rate_limit_reset_ms(reply),
        });
    }
}

impl GitHubClient {
    /// A client over `http`; `post` runs tasks from the host's event loop.
    pub fn new(http: Rc<dyn Http>, post: Post) -> Self {
        GitHubClient {
            inner: Rc::new(GitHubInner {
                transport: Transport::new(http, post),
                token: RefCell::new(String::new()),
                secret: RefCell::new(ScopedSecret::new("")),
                browser: Cell::new(false),
                timeout_ms: Cell::new(60_000),
                requests: Cell::new(0),
                rate_limit: Cell::new(RateLimit::default()),
            }),
        }
    }

    /// In a browser: no User-Agent (the browser sends its own and refuses one set by a page).
    pub fn set_browser(&self, browser: bool) {
        self.inner.browser.set(browser);
    }

    /// Time limit of one request (default 60 s).
    pub fn set_timeout_ms(&self, ms: u32) {
        self.inner.timeout_ms.set(ms);
    }

    /// Requests sent so far.
    pub fn request_count(&self) -> i32 {
        self.inner.requests.get()
    }

    /// The rate limit last reported.
    pub fn rate_limit(&self) -> RateLimit {
        self.inner.rate_limit.get()
    }

    /// The error of a finished request (status, headers, GitHub's JSON message).
    pub fn error_of(reply: &Reply) -> GitHubError {
        error_of(reply)
    }

    fn send(&self, method: &str, url: &str, body: Vec<u8>, headers: Headers, done: Handler) {
        let inner = &self.inner;
        let mut request = HttpRequest::new(method, url);
        request.body = body;
        request.timeout_ms = inner.timeout_ms.get();
        request.headers = headers
            .into_iter()
            .map(|(name, value)| Header::new(name, value))
            .collect();
        let token = inner.token.borrow().clone();
        if Url::new(url).host() == API_HOST && !token.is_empty() {
            request
                .headers
                .push(Header::new("Authorization", format!("Bearer {token}")));
        }
        if !inner.browser.get() {
            request.headers.push(Header::new("User-Agent", "Brulion"));
        }
        inner.requests.set(inner.requests.get() + 1);
        let weak: Weak<GitHubInner> = Rc::downgrade(inner);
        inner.transport.send(
            request,
            Box::new(move |reply| {
                if let Some(inner) = weak.upgrade() {
                    inner.note_rate_limit(reply);
                }
                done(reply);
            }),
        );
    }

    fn api(&self, method: &str, path: &str, body: Option<Value>, done: Json, headers: Headers) {
        let mut all = headers;
        if !all
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("Accept"))
        {
            all.push(("Accept", "application/vnd.github+json".to_owned()));
        }
        all.push(("X-GitHub-Api-Version", "2022-11-28".to_owned()));
        if body.is_some() {
            all.push(("Content-Type", "application/json".to_owned()));
        }
        let bytes = body.map(compact).unwrap_or_default();
        self.send(
            method,
            &api_url(path),
            bytes,
            all,
            Box::new(move |reply| {
                if reply.status == 304 {
                    done(GitHubError::default(), Value::Undefined, reply);
                    return;
                }
                if reply.status < 200 || reply.status >= 300 {
                    done(error_of(reply), Value::Undefined, reply);
                    return;
                }
                if reply
                    .body
                    .iter()
                    .all(|b| b.is_ascii_whitespace() || *b == 0x0b)
                {
                    done(GitHubError::default(), Value::Undefined, reply);
                    return;
                }
                match parse(&reply.body) {
                    Ok(doc) => done(GitHubError::default(), doc, reply),
                    Err(error) => done(
                        GitHubError::make(
                            ErrorCode::Parse,
                            &format!("Not JSON: {}", error.error_string()),
                            reply.status,
                        ),
                        Value::Undefined,
                        reply,
                    ),
                }
            }),
        );
    }

    /// The repository's Pages site; NotFound while Pages is off.
    pub fn pages(&self, repo: &RepoId, done: Done<PagesSite>) {
        self.api(
            "GET",
            &format!("{}/pages", path_of(repo)),
            None,
            answer(done, pages_site_of, "No Pages site in the answer"),
            Vec::new(),
        );
    }

    /// Turn Pages on, served from `branch`'s `path` ("/" or "/docs"): the new site (Conflict when
    /// it is on already).
    pub fn enable_pages(&self, repo: &RepoId, branch: &str, path: &str, done: Done<PagesSite>) {
        let body = object_of(vec![(
            "source",
            object_of(vec![("branch", branch.into()), ("path", path.into())]),
        )]);
        self.api(
            "POST",
            &format!("{}/pages", path_of(repo)),
            Some(body),
            answer(done, pages_site_of, "No Pages site in the answer"),
            Vec::new(),
        );
    }

    /// Serve an existing Pages site from `branch`'s `path` instead.
    pub fn update_pages(&self, repo: &RepoId, branch: &str, path: &str, done: Finished) {
        let body = object_of(vec![(
            "source",
            object_of(vec![("branch", branch.into()), ("path", path.into())]),
        )]);
        self.api(
            "PUT",
            &format!("{}/pages", path_of(repo)),
            Some(body),
            finished(done),
            Vec::new(),
        );
    }
}

impl RepoHost for GitHubClient {
    fn has_token(&self) -> bool {
        !self.inner.token.borrow().is_empty()
    }

    fn set_token(&self, token: &str) {
        let token = token.trim().to_owned();
        self.inner.secret.borrow_mut().reset(&token);
        *self.inner.token.borrow_mut() = token;
    }

    fn cancel(&self) {
        self.inner.transport.cancel_all();
    }

    fn user(&self, done: Done<User>) {
        self.api(
            "GET",
            "user",
            None,
            Box::new(move |error, doc, reply| {
                let mut user = User::default();
                if error.is_error() {
                    done(error, user);
                    return;
                }
                user.login = text(&doc, "login");
                user.name = text(&doc, "name");
                if reply.has_header("x-oauth-scopes") {
                    user.scopes_known = true;
                    for scope in reply.header("x-oauth-scopes").split(',') {
                        let name = scope.trim();
                        if !name.is_empty() {
                            user.scopes.push(name.to_owned());
                        }
                    }
                }
                if user.login.is_empty() {
                    done(
                        GitHubError::make(ErrorCode::Parse, "No login in the answer", reply.status),
                        user,
                    );
                    return;
                }
                done(GitHubError::default(), user);
            }),
            Vec::new(),
        );
    }

    fn repository(&self, repo: &RepoId, done: Done<Repository>) {
        self.api(
            "GET",
            &path_of(repo),
            None,
            answer(done, repository_of, "No repository in the answer"),
            Vec::new(),
        );
    }

    fn branch(&self, repo: &RepoId, name: &str, etag: &str, done: BranchDone) {
        let mut headers: Headers = Vec::new();
        if !etag.is_empty() {
            headers.push(("If-None-Match", etag.to_owned()));
        }
        let name = name.to_owned();
        self.api(
            "GET",
            &format!("{}/branches/{}", path_of(repo), encode_path(&name)),
            None,
            Box::new(move |error, doc, reply| {
                let mut head = BranchHead::default();
                if error.is_error() {
                    done(error, head, false);
                    return;
                }
                if reply.status == 304 {
                    done(GitHubError::default(), head, true);
                    return;
                }
                let commit = doc.get("commit");
                head.name = doc.get("name").as_str().map_or(name, str::to_owned);
                head.commit = text(commit, "sha");
                head.tree = commit.get("commit").get("tree").get("sha").to_qstring();
                head.etag = from_latin1(reply.header("etag").as_bytes());
                if head.commit.is_empty() || head.tree.is_empty() {
                    done(
                        GitHubError::make(
                            ErrorCode::Parse,
                            "No commit in the branch's answer",
                            reply.status,
                        ),
                        head,
                        false,
                    );
                    return;
                }
                done(GitHubError::default(), head, false);
            }),
            headers,
        );
    }

    fn branch_names(&self, repo: &RepoId, prefix: &str, done: Done<Vec<String>>) {
        let filter = if prefix.is_empty() {
            String::new()
        } else {
            format!("/{}", encode_path(prefix))
        };
        self.api(
            "GET",
            &format!(
                "{}/git/matching-refs/heads{filter}?per_page=100",
                path_of(repo)
            ),
            None,
            Box::new(move |error, doc, _| {
                if error.code == ErrorCode::EmptyRepository {
                    done(GitHubError::default(), Vec::new()); // no commit: no branch either
                    return;
                }
                if error.is_error() {
                    done(error, Vec::new());
                    return;
                }
                const HEADS: &str = "refs/heads/";
                let names = doc
                    .items()
                    .iter()
                    .filter_map(|r| text(r, "ref").strip_prefix(HEADS).map(str::to_owned))
                    .collect();
                done(GitHubError::default(), names);
            }),
            Vec::new(),
        );
    }

    fn commits(
        &self,
        repo: &RepoId,
        git_ref: &str,
        path: &str,
        limit: i32,
        done: Done<Vec<FileCommit>>,
    ) {
        let per_page = limit.clamp(1, 100);
        self.api(
            "GET",
            &format!(
                "{}/commits?sha={}&path={}&per_page={}",
                path_of(repo),
                query_value(git_ref),
                query_value(path),
                per_page
            ),
            None,
            Box::new(move |error, doc, _| {
                if error.code == ErrorCode::EmptyRepository {
                    done(GitHubError::default(), Vec::new());
                    return;
                }
                if error.is_error() {
                    done(error, Vec::new());
                    return;
                }
                done(
                    GitHubError::default(),
                    detail::file_commits_of(
                        doc.items(),
                        per_page as usize,
                        detail::github_commit_of,
                    ),
                );
            }),
            Vec::new(),
        );
    }

    fn tree(&self, repo: &RepoId, sha: &str, recursive: bool, done: Done<Tree>) {
        self.api(
            "GET",
            &format!(
                "{}/git/trees/{}{}",
                path_of(repo),
                encode_path(sha),
                if recursive { "?recursive=1" } else { "" }
            ),
            None,
            answer(done, tree_of, "No tree in the answer"),
            Vec::new(),
        );
    }

    fn folder(&self, repo: &RepoId, path: &str, git_ref: &str, done: Done<Vec<TreeEntry>>) {
        let place = if path.is_empty() {
            String::new()
        } else {
            format!("/{}", encode_path(path))
        };
        self.api(
            "GET",
            &format!(
                "{}/contents{place}?ref={}",
                path_of(repo),
                query_value(git_ref)
            ),
            None,
            Box::new(move |error, doc, reply| {
                if error.is_error() {
                    done(error, Vec::new());
                    return;
                }
                if !doc.is_array() {
                    // a file
                    done(
                        GitHubError::make(ErrorCode::NotFound, "Not a folder", reply.status),
                        Vec::new(),
                    );
                    return;
                }
                let entries = doc
                    .items()
                    .iter()
                    .map(|object| {
                        let kind = text(object, "type");
                        TreeEntry {
                            path: text(object, "name"),
                            sha: text(object, "sha"),
                            size: object.get("size").to_integer_or(-1),
                            entry_type: folder_entry_type(&kind).to_owned(),
                            ..TreeEntry::default()
                        }
                    })
                    .collect();
                done(GitHubError::default(), entries);
            }),
            Vec::new(),
        );
    }

    fn blob(&self, repo: &RepoId, sha: &str, done: Done<Vec<u8>>) {
        let headers: Headers = vec![
            ("Accept", "application/vnd.github.raw+json".to_owned()),
            ("X-GitHub-Api-Version", "2022-11-28".to_owned()),
        ];
        self.send(
            "GET",
            &api_url(&format!("{}/git/blobs/{}", path_of(repo), encode_path(sha))),
            Vec::new(),
            headers,
            bytes_answer(done),
        );
    }

    fn raw_file(&self, repo: &RepoId, commit: &str, path: &str, done: Done<Vec<u8>>) {
        let url = format!(
            "https://{RAW_HOST}/{}/{}/{}/{}",
            encode_path(&repo.owner),
            encode_path(&repo.name),
            encode_path(commit),
            encode_path(path)
        );
        self.send("GET", &url, Vec::new(), Vec::new(), bytes_answer(done));
    }

    fn create_blob(&self, repo: &RepoId, content: &[u8], done: Done<String>) {
        let body = object_of(vec![
            ("content", brulion_qt::base64::encode(content).into()),
            ("encoding", "base64".into()),
        ]);
        self.api(
            "POST",
            &format!("{}/git/blobs", path_of(repo)),
            Some(body),
            answer(done, sha_of, "No blob in the answer"),
            Vec::new(),
        );
    }

    fn create_tree(
        &self,
        repo: &RepoId,
        base_tree: &str,
        entries: &[NewTreeEntry],
        done: Done<String>,
    ) {
        let mut tree = Vec::new();
        for entry in entries {
            let mut object = Object::new();
            object.insert("path", entry.path.as_str());
            object.insert("mode", entry.mode.as_str());
            object.insert("type", "blob");
            if let Some(content) = &entry.content {
                object.insert("content", from_utf8(content));
            } else if let Some(sha) = &entry.sha {
                object.insert("sha", sha.as_str());
            } else {
                object.insert("sha", Value::Null); // removed
            }
            tree.push(Value::Object(object));
        }
        let mut body = Object::new();
        body.insert("tree", Value::Array(tree));
        if !base_tree.is_empty() {
            body.insert("base_tree", base_tree);
        }
        self.api(
            "POST",
            &format!("{}/git/trees", path_of(repo)),
            Some(Value::Object(body)),
            answer(done, sha_of, "No tree in the answer"),
            Vec::new(),
        );
    }

    fn create_commit(
        &self,
        repo: &RepoId,
        message: &str,
        tree: &str,
        parents: &[String],
        done: Done<String>,
    ) {
        let body = object_of(vec![
            ("message", message.into()),
            ("tree", tree.into()),
            (
                "parents",
                Value::Array(parents.iter().map(|p| Value::from(p.as_str())).collect()),
            ),
        ]);
        self.api(
            "POST",
            &format!("{}/git/commits", path_of(repo)),
            Some(body),
            answer(done, sha_of, "No commit in the answer"),
            Vec::new(),
        );
    }

    fn update_branch(&self, repo: &RepoId, branch: &str, sha: &str, done: Finished) {
        let body = object_of(vec![("sha", sha.into()), ("force", false.into())]);
        self.api(
            "PATCH",
            &format!("{}/git/refs/heads/{}", path_of(repo), encode_path(branch)),
            Some(body),
            finished(done),
            Vec::new(),
        );
    }

    fn create_branch(&self, repo: &RepoId, branch: &str, sha: &str, done: Finished) {
        let body = object_of(vec![
            ("ref", format!("refs/heads/{branch}").into()),
            ("sha", sha.into()),
        ]);
        self.api(
            "POST",
            &format!("{}/git/refs", path_of(repo)),
            Some(body),
            finished(done),
            Vec::new(),
        );
    }

    fn create_fork(&self, repo: &RepoId, done: Done<Repository>) {
        let body = object_of(vec![("default_branch_only", true.into())]);
        self.api(
            "POST",
            &format!("{}/forks", path_of(repo)),
            Some(body),
            answer(done, repository_of, "No fork in the answer"),
            Vec::new(),
        );
    }

    fn create_pull_request(
        &self,
        repo: &RepoId,
        title: &str,
        body: &str,
        head: &str,
        base: &str,
        done: Done<PullRequest>,
    ) {
        let request = object_of(vec![
            ("title", title.into()),
            ("body", body.into()),
            ("head", head.into()),
            ("base", base.into()),
            ("maintainer_can_modify", true.into()),
        ]);
        self.api(
            "POST",
            &format!("{}/pulls", path_of(repo)),
            Some(request),
            answer(done, pull_request_of, "No pull request in the answer"),
            Vec::new(),
        );
    }

    fn pull_request(&self, repo: &RepoId, number: i32, done: Done<PullRequest>) {
        self.api(
            "GET",
            &format!("{}/pulls/{number}", path_of(repo)),
            None,
            answer(done, pull_request_of, "No pull request in the answer"),
            Vec::new(),
        );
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
        let mut body = Object::new();
        body.insert("message", message);
        body.insert("content", brulion_qt::base64::encode(content));
        if !branch.is_empty() {
            body.insert("branch", branch);
        }
        self.api(
            "PUT",
            &format!("{}/contents/{}", path_of(repo), encode_path(path)),
            Some(Value::Object(body)),
            answer(done, commit_sha_of, "No commit in the answer"),
            Vec::new(),
        );
    }

    fn commit_files(
        &self,
        _repo: &RepoId,
        _branch: &str,
        _parent: &str,
        _changes: &[FileChange],
        _message: &str,
        done: Done<FileCommitResult>,
    ) {
        // (A host that writes trees commits through them: RepoSync never asks it for this.)
        self.inner.transport.later(Box::new(move || {
            done(
                GitHubError::make(ErrorCode::Validation, "This host commits through trees", 0),
                FileCommitResult::default(),
            );
        }));
    }
}
