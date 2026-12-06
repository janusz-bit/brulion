//! An in-memory GitHub for the github module's tests (the C++ `FakeGitHub`): the REST API
//! endpoints RepoSync uses — repositories, branches (ETags, 304), matching refs, trees
//! (recursive), the contents API (folder listings, the first file of an empty repository), blobs
//! (raw), commits, references (fast-forward only), forks, pull requests, GitHub Pages — and
//! raw.githubusercontent.com. One object store holds the blobs, trees and commits of every
//! repository (GitHub shares them within a fork network). Blob ids are Git's; trees and commits
//! get ids of their own (unique, not Git's).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use brulion_github::blob_sha;
use brulion_host::{Header, HttpError, HttpRequest, HttpResponse, HttpResult};
use brulion_qt::{base64, percent_decoded};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::Url;

pub fn obj(members: Vec<(&str, Value)>) -> Value {
    let mut object = Object::new();
    for (key, value) in members {
        object.insert(key, value);
    }
    Value::Object(object)
}

pub fn arr(items: Vec<Value>) -> Value {
    Value::Array(items)
}

pub fn text_of(value: &Value) -> String {
    to_json(value, JsonFormat::Compact)
}

pub fn set_header(response: &mut HttpResponse, name: &str, value: &str) {
    response
        .headers
        .retain(|h| !h.name.eq_ignore_ascii_case(name));
    response.headers.push(Header::new(name, value));
}

/// A JSON answer (an object or an array) with `status`.
pub fn json_answer(status: u16, value: &Value) -> HttpResponse {
    HttpResponse {
        status,
        headers: vec![Header::new(
            "content-type",
            "application/json; charset=utf-8",
        )],
        body: text_of(value).into_bytes(),
    }
}

pub fn message(status: u16, text: &str) -> HttpResponse {
    json_answer(
        status,
        &obj(vec![
            ("message", text.into()),
            ("documentation_url", "https://docs.github.com/rest".into()),
        ]),
    )
}

/// The object in an answer's body.
pub fn object_of(response: &HttpResponse) -> Value {
    parse(&response.body).unwrap_or(Value::Undefined)
}

pub fn request_header<'a>(request: &'a HttpRequest, name: &str) -> &'a str {
    request
        .headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map_or("", |h| h.value.as_str())
}

/// The value of `key` in a query ("a=1&b=2"), decoded.
pub fn query_item(query: &str, key: &str) -> String {
    for part in query.split('&') {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        if name == key {
            return percent_decoded(value);
        }
    }
    String::new()
}

/// The value of `key` in a query as written (percent-encoded).
pub fn query_item_raw(query: &str, key: &str) -> String {
    for part in query.split('&') {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        if name == key {
            return value.to_owned();
        }
    }
    String::new()
}

/// The query of a request's URL, as written.
pub fn query_of(url: &str) -> String {
    url.split_once('?')
        .map(|(_, q)| q.split('#').next().unwrap_or("").to_owned())
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// "100644", "100755", "120000", "160000", "040000".
    pub mode: String,
    pub sha: String,
}

#[derive(Debug, Clone)]
pub struct Repo {
    pub owner: String,
    pub name: String,
    pub default_branch: String,
    pub is_private: bool,
    pub archived: bool,
    /// "owner/name" of the repository it was forked from.
    pub parent: String,
    /// Name → commit.
    pub branches: BTreeMap<String, String>,
    /// Logins that may push (the owner may always).
    pub collaborators: Vec<String>,
    pub pages: bool,
    pub pages_branch: String,
    pub pages_path: String,
    pub pages_cname: String,
}

#[derive(Debug, Clone)]
pub struct PullRequest {
    pub number: i32,
    pub repo: String,
    pub title: String,
    pub body: String,
    /// "branch" or "owner:branch".
    pub head: String,
    pub base: String,
    pub state: String,
    pub merged: bool,
}

#[derive(Debug, Clone)]
pub struct Logged {
    pub method: String,
    pub host: String,
    /// Decoded.
    pub path: String,
    pub query: String,
    pub authorized: bool,
    pub body: Vec<u8>,
}

/// A hook may answer instead of the fake (`None`: as usual).
pub type Hook = Rc<dyn Fn(&HttpRequest, &Logged) -> Option<HttpResponse>>;

#[derive(Debug, Clone)]
struct Commit {
    tree: String,
    parents: Vec<String>,
    message: String,
    /// The order it was made in (its date: a minute each, from 2026-11-01 08:00 UTC).
    serial: i32,
}

struct Gh {
    token: String,
    login: String,
    /// The X-OAuth-Scopes header of /user (`None`: a fine-grained token).
    scopes: Option<String>,
    repos: HashMap<String, Repo>,
    blobs: HashMap<String, Vec<u8>>,
    trees: HashMap<String, BTreeMap<String, Entry>>,
    commits: HashMap<String, Commit>,
    fork_waits: HashMap<String, i32>,
    commit_counter: i32,
    anonymous: i32,
    pull_requests: Vec<PullRequest>,
    anonymous_limit: i32,
    fork_delay: i32,
    corrupt: HashMap<String, Vec<u8>>,
    stall_next: bool,
    hook: Option<Hook>,
    requests: Vec<Logged>,
}

/// The fake, shared by the tests, the clients' network and the other hosts' fakes.
#[derive(Clone)]
pub struct FakeGitHub {
    st: Rc<RefCell<Gh>>,
}

impl std::fmt::Debug for FakeGitHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeGitHub").finish_non_exhaustive()
    }
}

fn v(list: &[String], i: usize) -> String {
    list.get(i).cloned().unwrap_or_default()
}

fn full_name(owner: &str, name: &str) -> String {
    format!("{owner}/{name}")
}

impl Gh {
    fn write_tree(&mut self, flat: &BTreeMap<String, Entry>) -> String {
        // Folders first: group the paths by their first segment.
        let mut folders: BTreeMap<String, BTreeMap<String, Entry>> = BTreeMap::new();
        let mut entries: BTreeMap<String, Entry> = BTreeMap::new();
        for (key, value) in flat {
            match key.find('/') {
                None => {
                    entries.insert(key.clone(), value.clone());
                }
                Some(slash) => {
                    folders
                        .entry(key[..slash].to_owned())
                        .or_default()
                        .insert(key[slash + 1..].to_owned(), value.clone());
                }
            }
        }
        for (name, inner) in folders {
            let sha = self.write_tree(&inner);
            entries.insert(
                name,
                Entry {
                    mode: "040000".to_owned(),
                    sha,
                },
            );
        }
        let mut canonical = String::from("tree\n");
        for (name, entry) in &entries {
            canonical.push_str(&format!("{} {} {name}\n", entry.mode, entry.sha));
        }
        let sha = blob_sha(canonical.as_bytes());
        self.trees.insert(sha.clone(), entries);
        sha
    }

    fn flatten(&self, tree_sha: &str) -> BTreeMap<String, Entry> {
        let mut out = BTreeMap::new();
        let Some(tree) = self.trees.get(tree_sha) else {
            return out;
        };
        for (key, value) in tree {
            if value.mode == "040000" {
                for (inner_key, inner) in self.flatten(&value.sha) {
                    out.insert(format!("{key}/{inner_key}"), inner);
                }
            } else {
                out.insert(key.clone(), value.clone());
            }
        }
        out
    }

    fn make_commit(&mut self, tree: &str, parents: &[String], text: &str) -> String {
        self.commit_counter += 1;
        let data = format!(
            "commit {}\n{}\n{}\n{}",
            self.commit_counter,
            tree,
            parents.join(" "),
            text
        );
        let sha = blob_sha(data.as_bytes());
        self.commits.insert(
            sha.clone(),
            Commit {
                tree: tree.to_owned(),
                parents: parents.to_vec(),
                message: text.to_owned(),
                serial: self.commit_counter,
            },
        );
        sha
    }

    fn tree_of(&self, commit: &str) -> String {
        self.commits
            .get(commit)
            .map(|c| c.tree.clone())
            .unwrap_or_default()
    }

    fn commits_touching(&self, r: &Repo, logged: &Logged) -> HttpResponse {
        let git_ref = query_item(&logged.query, "sha");
        let path = query_item(&logged.query, "path");
        let per_page = query_item(&logged.query, "per_page")
            .parse::<i32>()
            .unwrap_or(0)
            .clamp(1, 100) as usize;
        let head = if self.commits.contains_key(&git_ref) {
            git_ref.clone()
        } else {
            let branch = if git_ref.is_empty() {
                &r.default_branch
            } else {
                &git_ref
            };
            r.branches.get(branch).cloned().unwrap_or_default()
        };
        // Every commit reachable from the head, newest first; those where the path differs from
        // a parent.
        let mut reachable: Vec<String> = Vec::new();
        let mut todo = vec![head];
        let mut seen: HashSet<String> = HashSet::new();
        while let Some(c) = todo.pop() {
            if c.is_empty() || seen.contains(&c) || !self.commits.contains_key(&c) {
                continue;
            }
            seen.insert(c.clone());
            reachable.push(c.clone());
            todo.extend(self.commits[&c].parents.clone());
        }
        reachable.sort_by_key(|c| std::cmp::Reverse(self.commits[c].serial));
        let mut list = Vec::new();
        for c in &reachable {
            let commit = &self.commits[c];
            let at = |tree: &str| {
                self.flatten(tree)
                    .get(&path)
                    .map(|e| e.sha.clone())
                    .unwrap_or_default()
            };
            let mine = at(&commit.tree);
            let mut changed = commit.parents.is_empty() && !mine.is_empty();
            for parent in &commit.parents {
                let parent_tree = self.tree_of(parent);
                changed = changed || at(&parent_tree) != mine;
            }
            if !changed {
                continue;
            }
            let when = jiff::civil::date(2026, 11, 1)
                .at(8, 0, 0, 0)
                .checked_add(jiff::SignedDuration::from_secs(
                    60 * i64::from(commit.serial),
                ))
                .expect("a date");
            let date = format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                when.year(),
                when.month(),
                when.day(),
                when.hour(),
                when.minute(),
                when.second()
            );
            let who = obj(vec![
                ("name", "Ala Żółwińska".into()),
                ("email", "ala@example.com".into()),
                ("date", date.into()),
            ]);
            list.push(obj(vec![
                ("sha", c.as_str().into()),
                (
                    "commit",
                    obj(vec![
                        ("message", commit.message.as_str().into()),
                        ("author", who),
                    ]),
                ),
                ("author", obj(vec![("login", "ala".into())])),
            ]));
            if list.len() >= per_page {
                break;
            }
        }
        json_answer(200, &arr(list))
    }

    fn is_ancestor(&self, ancestor: &str, commit: &str) -> bool {
        if ancestor == commit {
            return true;
        }
        let mut todo = vec![commit.to_owned()];
        let mut seen: HashSet<String> = HashSet::new();
        while let Some(c) = todo.pop() {
            if c == ancestor {
                return true;
            }
            if !seen.insert(c.clone()) {
                continue;
            }
            if let Some(commit) = self.commits.get(&c) {
                todo.extend(commit.parents.clone());
            }
        }
        false
    }

    fn create_repo(
        &mut self,
        owner: &str,
        name: &str,
        files: &[(&str, &[u8])],
        branch: &str,
        is_private: bool,
    ) {
        let mut r = Repo {
            owner: owner.to_owned(),
            name: name.to_owned(),
            default_branch: branch.to_owned(),
            is_private,
            archived: false,
            parent: String::new(),
            branches: BTreeMap::new(),
            collaborators: Vec::new(),
            pages: false,
            pages_branch: String::new(),
            pages_path: "/".to_owned(),
            pages_cname: String::new(),
        };
        if !files.is_empty() {
            let mut flat = BTreeMap::new();
            for (path, content) in files {
                let sha = blob_sha(content);
                self.blobs.insert(sha.clone(), content.to_vec());
                flat.insert(
                    (*path).to_owned(),
                    Entry {
                        mode: "100644".to_owned(),
                        sha,
                    },
                );
            }
            let tree = self.write_tree(&flat);
            let commit = self.make_commit(&tree, &[], "Initial commit");
            r.branches.insert(branch.to_owned(), commit);
        }
        self.repos.insert(full_name(owner, name), r);
    }

    fn push(
        &mut self,
        name: &str,
        branch: &str,
        changes: &BTreeMap<String, Option<Vec<u8>>>,
        text: &str,
        modes: &BTreeMap<String, String>,
    ) -> String {
        let Some(r) = self.repos.get(name) else {
            return String::new();
        };
        // A new branch starts from the default branch's head (as one made on GitHub).
        let parent = r
            .branches
            .get(branch)
            .or_else(|| r.branches.get(&r.default_branch))
            .cloned()
            .unwrap_or_default();
        let mut flat = if parent.is_empty() {
            BTreeMap::new()
        } else {
            self.flatten(&self.tree_of(&parent))
        };
        for (path, content) in changes {
            let Some(content) = content else {
                flat.remove(path);
                continue;
            };
            let sha = blob_sha(content);
            self.blobs.insert(sha.clone(), content.clone());
            let mode = modes.get(path).cloned().unwrap_or_else(|| {
                flat.get(path)
                    .map_or_else(|| "100644".to_owned(), |e| e.mode.clone())
            });
            flat.insert(path.clone(), Entry { mode, sha });
        }
        for (path, mode) in modes {
            if let Some(entry) = flat.get_mut(path) {
                entry.mode = mode.clone();
            }
        }
        let tree = self.write_tree(&flat);
        let parents = if parent.is_empty() {
            Vec::new()
        } else {
            vec![parent]
        };
        let commit = self.make_commit(&tree, &parents, text);
        if let Some(r) = self.repos.get_mut(name) {
            r.branches.insert(branch.to_owned(), commit.clone());
        }
        commit
    }

    fn files(&self, name: &str, branch: &str) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        let Some(r) = self.repos.get(name) else {
            return out;
        };
        let Some(commit) = r.branches.get(branch) else {
            return out;
        };
        for (path, entry) in self.flatten(&self.tree_of(commit)) {
            out.insert(
                path,
                self.blobs.get(&entry.sha).cloned().unwrap_or_default(),
            );
        }
        out
    }

    fn can_push(&self, r: &Repo, authorized: bool) -> bool {
        authorized
            && !r.archived
            && (r.owner == self.login || r.collaborators.contains(&self.login))
    }

    fn repo_json(&self, r: &Repo, authorized: bool) -> Vec<u8> {
        let mut members = vec![
            ("name", Value::from(r.name.as_str())),
            ("full_name", full_name(&r.owner, &r.name).into()),
            ("owner", obj(vec![("login", r.owner.as_str().into())])),
            ("default_branch", r.default_branch.as_str().into()),
            ("private", r.is_private.into()),
            ("fork", (!r.parent.is_empty()).into()),
            ("archived", r.archived.into()),
            (
                "html_url",
                format!("https://github.com/{}", full_name(&r.owner, &r.name)).into(),
            ),
        ];
        if authorized {
            let push = self.can_push(r, authorized);
            members.push((
                "permissions",
                obj(vec![
                    ("admin", push.into()),
                    ("push", push.into()),
                    ("pull", true.into()),
                ]),
            ));
        }
        text_of(&obj(members)).into_bytes()
    }

    fn pull_json(&self, pr: &PullRequest) -> Vec<u8> {
        let (head_owner, head_ref) = match pr.head.find(':') {
            None => (
                pr.repo.split('/').next().unwrap_or("").to_owned(),
                pr.head.clone(),
            ),
            Some(colon) => (pr.head[..colon].to_owned(), pr.head[colon + 1..].to_owned()),
        };
        text_of(&obj(vec![
            ("number", pr.number.into()),
            (
                "html_url",
                format!("https://github.com/{}/pull/{}", pr.repo, pr.number).into(),
            ),
            ("title", pr.title.as_str().into()),
            ("body", pr.body.as_str().into()),
            ("state", pr.state.as_str().into()),
            ("merged", pr.merged.into()),
            (
                "head",
                obj(vec![
                    ("ref", head_ref.into()),
                    (
                        "repo",
                        obj(vec![("owner", obj(vec![("login", head_owner.into())]))]),
                    ),
                ]),
            ),
            ("base", obj(vec![("ref", pr.base.as_str().into())])),
        ]))
        .into_bytes()
    }

    fn answer(&mut self, request: &HttpRequest, logged: &Logged) -> HttpResult {
        if logged.host == "raw.githubusercontent.com" {
            return Ok(self.raw(logged));
        }
        if logged.host != "api.github.com" {
            return Err(HttpError::Network("Host not found".to_owned()));
        }
        let auth = request_header(request, "Authorization");
        if !auth.is_empty() && !logged.authorized {
            return Ok(message(401, "Bad credentials"));
        }
        if !logged.authorized {
            self.anonymous += 1;
            if self.anonymous_limit >= 0 && self.anonymous > self.anonymous_limit {
                let mut limited = message(403, "API rate limit exceeded for 192.0.2.1.");
                set_header(&mut limited, "x-ratelimit-limit", "60");
                set_header(&mut limited, "x-ratelimit-remaining", "0");
                set_header(&mut limited, "x-ratelimit-reset", "1793955600");
                return Ok(limited);
            }
        }
        let mut response = self.api(request, logged);
        set_header(
            &mut response,
            "x-ratelimit-limit",
            if logged.authorized { "5000" } else { "60" },
        );
        set_header(
            &mut response,
            "x-ratelimit-remaining",
            &if logged.authorized {
                "4999".to_owned()
            } else {
                (60 - self.anonymous).max(0).to_string()
            },
        );
        set_header(&mut response, "x-ratelimit-reset", "1793955600");
        Ok(response)
    }

    fn raw(&self, logged: &Logged) -> HttpResponse {
        // /owner/name/<commit>/<path>
        let parts: Vec<&str> = logged.path[1..].split('/').collect();
        if parts.len() < 4 {
            return message(404, "404: Not Found");
        }
        let name = format!("{}/{}", parts[0], parts[1]);
        let Some(r) = self.repos.get(&name).filter(|r| !r.is_private) else {
            return message(404, "404: Not Found");
        };
        let mut commit = parts[2].to_owned();
        if !self.commits.contains_key(&commit) {
            commit = r.branches.get(&commit).cloned().unwrap_or_default();
        }
        let path = parts[3..].join("/");
        let flat = self.flatten(&self.tree_of(&commit));
        let Some(entry) = flat.get(&path) else {
            return message(404, "404: Not Found");
        };
        let body = self
            .corrupt
            .get(&path)
            .cloned()
            .or_else(|| self.blobs.get(&entry.sha).cloned())
            .unwrap_or_default();
        HttpResponse {
            status: 200,
            headers: vec![
                Header::new("content-type", "text/plain; charset=utf-8"),
                Header::new("access-control-allow-origin", "*"),
            ],
            body,
        }
    }

    #[allow(clippy::cognitive_complexity)]
    fn api(&mut self, request: &HttpRequest, logged: &Logged) -> HttpResponse {
        let method = request.method.as_str();
        let parts: Vec<String> = logged.path[1..].split('/').map(str::to_owned).collect();
        if logged.path == "/user" {
            if !logged.authorized {
                return message(401, "Requires authentication");
            }
            let mut response = json_answer(
                200,
                &obj(vec![
                    ("login", self.login.as_str().into()),
                    ("name", "Jan Kowalski".into()),
                ]),
            );
            if let Some(scopes) = &self.scopes {
                set_header(&mut response, "x-oauth-scopes", scopes);
            }
            return response;
        }
        if parts.len() < 3 || parts[0] != "repos" {
            return message(404, "Not Found");
        }
        let name = format!("{}/{}", parts[1], parts[2]);
        if !self.repos.contains_key(&name) {
            return message(404, "Not Found");
        }
        if let Some(wait) = self.fork_waits.get_mut(&name) {
            if *wait > 0 {
                *wait -= 1;
                return message(404, "Not Found");
            }
        }
        let r = self.repos[&name].clone();
        if r.is_private
            && !(logged.authorized
                && (r.owner == self.login || r.collaborators.contains(&self.login)))
        {
            return message(404, "Not Found");
        }
        let rest: Vec<String> = parts[3..].to_vec();
        let tail = rest.join("/");
        let body = parse(&request.body).unwrap_or(Value::Undefined);
        let may_push = self.can_push(&r, logged.authorized);
        let denied = || message(403, "Resource not accessible by personal access token");

        if rest.is_empty() && method == "GET" {
            return HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: self.repo_json(&r, logged.authorized),
            };
        }
        if v(&rest, 0) == "branches" && method == "GET" {
            let branch = rest[1..].join("/");
            let Some(commit) = r.branches.get(&branch) else {
                return message(404, "Branch not found");
            };
            let etag = format!("W/\"{commit}\"");
            if request_header(request, "If-None-Match") == etag {
                return HttpResponse {
                    status: 304,
                    headers: vec![Header::new("etag", &etag)],
                    body: Vec::new(),
                };
            }
            let mut response = json_answer(
                200,
                &obj(vec![
                    ("name", branch.as_str().into()),
                    (
                        "commit",
                        obj(vec![
                            ("sha", commit.as_str().into()),
                            (
                                "commit",
                                obj(vec![(
                                    "tree",
                                    obj(vec![("sha", self.tree_of(commit).into())]),
                                )]),
                            ),
                        ]),
                    ),
                ]),
            );
            set_header(&mut response, "etag", &etag);
            return response;
        }
        if tail.starts_with("git/matching-refs/heads") && method == "GET" {
            if r.branches.is_empty() {
                return message(409, "Git Repository is empty.");
            }
            let after = &tail["git/matching-refs/heads".len()..];
            let prefix = after.strip_prefix('/').unwrap_or("");
            let mut refs = Vec::new();
            for (key, value) in &r.branches {
                if prefix.is_empty() || key.starts_with(prefix) {
                    refs.push(obj(vec![
                        ("ref", format!("refs/heads/{key}").into()),
                        ("object", obj(vec![("sha", value.as_str().into())])),
                    ]));
                }
            }
            return json_answer(200, &arr(refs));
        }
        if v(&rest, 0) == "git" && v(&rest, 1) == "trees" && method == "GET" {
            if r.branches.is_empty() {
                return message(409, "Git Repository is empty.");
            }
            let sha = v(&rest, 2);
            if !self.trees.contains_key(&sha) {
                return message(404, "Not Found");
            }
            let mut entries = Vec::new();
            if logged.query.contains("recursive=1") {
                // Folders too, as GitHub lists them.
                let mut folders: HashSet<String> = HashSet::new();
                for (key, value) in self.flatten(&sha) {
                    let mut folder = key
                        .rsplit_once('/')
                        .map(|(a, _)| a.to_owned())
                        .unwrap_or_default();
                    while !folder.is_empty() && !folders.contains(&folder) {
                        folders.insert(folder.clone());
                        entries.push(obj(vec![
                            ("path", folder.as_str().into()),
                            ("mode", "040000".into()),
                            ("type", "tree".into()),
                            ("sha", "0000".into()),
                        ]));
                        folder = folder
                            .rsplit_once('/')
                            .map(|(a, _)| a.to_owned())
                            .unwrap_or_default();
                    }
                    let submodule = value.mode == "160000";
                    let mut members = vec![
                        ("path", Value::from(key.as_str())),
                        ("mode", value.mode.as_str().into()),
                        ("type", if submodule { "commit" } else { "blob" }.into()),
                        ("sha", value.sha.as_str().into()),
                    ];
                    if !submodule {
                        let size = self.blobs.get(&value.sha).map_or(0, Vec::len);
                        members.push(("size", (size as i64).into()));
                    }
                    entries.push(obj(members));
                }
            } else {
                for (key, value) in &self.trees[&sha] {
                    let folder = value.mode == "040000";
                    entries.push(obj(vec![
                        ("path", key.as_str().into()),
                        ("mode", value.mode.as_str().into()),
                        ("type", if folder { "tree" } else { "blob" }.into()),
                        ("sha", value.sha.as_str().into()),
                    ]));
                }
            }
            return json_answer(
                200,
                &obj(vec![
                    ("sha", sha.into()),
                    ("tree", arr(entries)),
                    ("truncated", false.into()),
                ]),
            );
        }
        if v(&rest, 0) == "contents" && method == "GET" {
            if r.branches.is_empty() {
                return message(404, "This repository is empty.");
            }
            let git_ref = logged
                .query
                .split_once("ref=")
                .map(|(_, after)| after.split('&').next().unwrap_or("").to_owned())
                .unwrap_or_default();
            let commit = if self.commits.contains_key(&git_ref) {
                git_ref.clone()
            } else {
                let branch = if git_ref.is_empty() {
                    &r.default_branch
                } else {
                    &git_ref
                };
                r.branches.get(branch).cloned().unwrap_or_default()
            };
            let path = rest[1..].join("/");
            let mut tree = self.tree_of(&commit);
            for segment in path.split('/').filter(|s| !s.is_empty()) {
                let entry = self
                    .trees
                    .get(&tree)
                    .and_then(|t| t.get(segment))
                    .cloned()
                    .unwrap_or(Entry {
                        mode: String::new(),
                        sha: String::new(),
                    });
                if entry.mode != "040000" {
                    return message(404, "Not Found");
                }
                tree = entry.sha;
            }
            let mut entries = Vec::new();
            if let Some(listing) = self.trees.get(&tree) {
                for (key, value) in listing {
                    let folder = value.mode == "040000";
                    let size = if folder {
                        0
                    } else {
                        self.blobs.get(&value.sha).map_or(0, Vec::len)
                    };
                    entries.push(obj(vec![
                        ("name", key.as_str().into()),
                        (
                            "path",
                            if path.is_empty() {
                                key.clone()
                            } else {
                                format!("{path}/{key}")
                            }
                            .into(),
                        ),
                        ("sha", value.sha.as_str().into()),
                        ("size", (size as i64).into()),
                        ("type", if folder { "dir" } else { "file" }.into()),
                    ]));
                }
            }
            return json_answer(200, &arr(entries));
        }
        if v(&rest, 0) == "contents" && method == "PUT" {
            if !may_push {
                return denied();
            }
            let path = rest[1..].join("/");
            let content = base64::decode_lenient(body.get("content").to_qstring().as_bytes());
            let branch = body
                .get("branch")
                .as_str()
                .map_or_else(|| r.default_branch.clone(), str::to_owned);
            if !r.branches.is_empty() && !r.branches.contains_key(&branch) {
                return message(404, &format!("Branch {branch} not found"));
            }
            let mut changes = BTreeMap::new();
            changes.insert(path, Some(content));
            let commit = self.push(
                &name,
                &branch,
                &changes,
                &body.get("message").to_qstring(),
                &BTreeMap::new(),
            );
            return json_answer(
                201,
                &obj(vec![("commit", obj(vec![("sha", commit.into())]))]),
            );
        }
        if v(&rest, 0) == "git" && v(&rest, 1) == "blobs" {
            if method == "GET" {
                let sha = v(&rest, 2);
                let Some(blob) = self.blobs.get(&sha) else {
                    return message(404, "Not Found");
                };
                return HttpResponse {
                    status: 200,
                    headers: vec![Header::new(
                        "content-type",
                        "application/vnd.github.raw+json",
                    )],
                    body: self
                        .corrupt
                        .get(&sha)
                        .cloned()
                        .unwrap_or_else(|| blob.clone()),
                };
            }
            if method == "POST" {
                if r.branches.is_empty() {
                    return message(409, "Git Repository is empty.");
                }
                if !may_push {
                    return denied();
                }
                let content = if body.get("encoding").to_qstring() == "base64" {
                    base64::decode_lenient(body.get("content").to_qstring().as_bytes())
                } else {
                    body.get("content").to_qstring().into_bytes()
                };
                let sha = blob_sha(&content);
                self.blobs.insert(sha.clone(), content);
                return json_answer(201, &obj(vec![("sha", sha.into())]));
            }
        }
        if tail == "git/trees" && method == "POST" {
            if r.branches.is_empty() {
                return message(409, "Git Repository is empty.");
            }
            if !may_push {
                return denied();
            }
            let base = body.get("base_tree").to_qstring();
            if !base.is_empty() && !self.trees.contains_key(&base) {
                return message(422, "base_tree is not a valid tree");
            }
            let mut flat = if base.is_empty() {
                BTreeMap::new()
            } else {
                self.flatten(&base)
            };
            for entry in body.get("tree").items() {
                let path = entry.get("path").to_qstring();
                let mode = entry.get("mode").to_qstring();
                if entry.as_object().is_some_and(|o| o.contains_key("content")) {
                    let content = entry.get("content").to_qstring().into_bytes();
                    let sha = blob_sha(&content);
                    self.blobs.insert(sha.clone(), content);
                    flat.insert(path, Entry { mode, sha });
                } else if entry.get("sha").is_null() {
                    if !flat.contains_key(&path) {
                        return message(422, "GitRPC::BadObjectState");
                    }
                    flat.remove(&path);
                } else {
                    let sha = entry.get("sha").to_qstring();
                    if !self.blobs.contains_key(&sha) {
                        return message(422, &format!("tree.sha {sha} is not a valid blob"));
                    }
                    flat.insert(path, Entry { mode, sha });
                }
            }
            let sha = self.write_tree(&flat);
            return json_answer(201, &obj(vec![("sha", sha.into())]));
        }
        if tail == "commits" && method == "GET" {
            return self.commits_touching(&r, logged);
        }
        if v(&rest, 0) == "git" && v(&rest, 1) == "commits" && rest.len() == 3 && method == "GET" {
            let sha = v(&rest, 2);
            let Some(commit) = self.commits.get(&sha) else {
                return message(404, "Not Found");
            };
            return json_answer(
                200,
                &obj(vec![
                    ("sha", sha.as_str().into()),
                    ("tree", obj(vec![("sha", commit.tree.as_str().into())])),
                    ("message", commit.message.as_str().into()),
                ]),
            );
        }
        if tail == "git/commits" && method == "POST" {
            if !may_push {
                return denied();
            }
            let tree = body.get("tree").to_qstring();
            if !self.trees.contains_key(&tree) {
                return message(422, "Tree SHA does not exist");
            }
            let mut parents = Vec::new();
            for parent in body.get("parents").items() {
                let parent = parent.to_qstring();
                if !self.commits.contains_key(&parent) {
                    return message(422, "Parent SHA does not exist or is not a commit object");
                }
                parents.push(parent);
            }
            let sha = self.make_commit(&tree, &parents, &body.get("message").to_qstring());
            return json_answer(201, &obj(vec![("sha", sha.into())]));
        }
        if v(&rest, 0) == "git"
            && v(&rest, 1) == "refs"
            && v(&rest, 2) == "heads"
            && method == "PATCH"
        {
            if !may_push {
                return denied();
            }
            let branch = rest[3..].join("/");
            let Some(current) = r.branches.get(&branch) else {
                return message(422, "Reference does not exist");
            };
            let sha = body.get("sha").to_qstring();
            if !self.commits.contains_key(&sha) {
                return message(422, "Object does not exist");
            }
            if !body.get("force").to_bool() && !self.is_ancestor(current, &sha) {
                return message(422, "Update is not a fast forward");
            }
            if let Some(repo) = self.repos.get_mut(&name) {
                repo.branches.insert(branch.clone(), sha.clone());
            }
            return json_answer(
                200,
                &obj(vec![
                    ("ref", format!("refs/heads/{branch}").into()),
                    ("object", obj(vec![("sha", sha.into())])),
                ]),
            );
        }
        if tail == "git/refs" && method == "POST" {
            if !may_push {
                return denied();
            }
            let reference = body.get("ref").to_qstring();
            let sha = body.get("sha").to_qstring();
            let Some(branch) = reference.strip_prefix("refs/heads/") else {
                return message(422, "Reference name is not valid");
            };
            if r.branches.contains_key(branch) {
                return message(422, "Reference already exists");
            }
            if !self.commits.contains_key(&sha) {
                return message(422, "Object does not exist");
            }
            if let Some(repo) = self.repos.get_mut(&name) {
                repo.branches.insert(branch.to_owned(), sha.clone());
            }
            return json_answer(
                201,
                &obj(vec![
                    ("ref", reference.as_str().into()),
                    ("object", obj(vec![("sha", sha.into())])),
                ]),
            );
        }
        if tail == "pages" {
            let site = |r: &Repo| {
                let host = format!("{}.github.io", r.owner.to_lowercase());
                let url = if !r.pages_cname.is_empty() {
                    format!("https://{}/", r.pages_cname)
                } else if r.name.to_lowercase() == host {
                    format!("https://{host}/")
                } else {
                    format!("https://{host}/{}/", r.name)
                };
                obj(vec![
                    (
                        "url",
                        format!("https://api.github.com/repos/{}/{}/pages", r.owner, r.name).into(),
                    ),
                    ("status", "built".into()),
                    ("html_url", url.into()),
                    (
                        "cname",
                        if r.pages_cname.is_empty() {
                            Value::Null
                        } else {
                            r.pages_cname.as_str().into()
                        },
                    ),
                    (
                        "source",
                        obj(vec![
                            ("branch", r.pages_branch.as_str().into()),
                            ("path", r.pages_path.as_str().into()),
                        ]),
                    ),
                ])
            };
            if method == "GET" {
                return if r.pages {
                    json_answer(200, &site(&r))
                } else {
                    message(404, "Not Found")
                };
            }
            if method == "POST" || method == "PUT" {
                if !may_push {
                    return denied();
                }
                if method == "POST" && r.pages {
                    return message(409, "GitHub Pages is already enabled.");
                }
                if method == "PUT" && !r.pages {
                    return message(404, "Not Found");
                }
                let source = body.get("source");
                let branch = source.get("branch").to_qstring();
                let path = source
                    .get("path")
                    .as_str()
                    .map_or_else(|| "/".to_owned(), str::to_owned);
                if !r.branches.contains_key(&branch) {
                    return message(
                        422,
                        &format!(
                            "The {branch} branch must exist before GitHub Pages can be built."
                        ),
                    );
                }
                if path != "/" && path != "/docs" {
                    return message(
                        422,
                        "Invalid property /source/path: must be one of \"/\", \"/docs\"",
                    );
                }
                if let Some(repo) = self.repos.get_mut(&name) {
                    repo.pages = true;
                    repo.pages_branch = branch;
                    repo.pages_path = path;
                }
                if method == "PUT" {
                    return HttpResponse {
                        status: 204,
                        ..HttpResponse::default()
                    };
                }
                return json_answer(201, &site(&self.repos[&name]));
            }
        }
        if tail == "forks" && method == "POST" {
            if !logged.authorized {
                return message(401, "Requires authentication");
            }
            let fork_name = full_name(&self.login, &r.name);
            if !self.repos.contains_key(&fork_name) {
                let mut fork = Repo {
                    owner: self.login.clone(),
                    name: r.name.clone(),
                    default_branch: r.default_branch.clone(),
                    parent: name.clone(),
                    branches: BTreeMap::new(),
                    collaborators: Vec::new(),
                    ..r.clone()
                };
                fork.is_private = false;
                fork.archived = false;
                fork.pages = false;
                fork.pages_branch = String::new();
                fork.pages_path = "/".to_owned();
                fork.pages_cname = String::new();
                if let Some(head) = r.branches.get(&r.default_branch) {
                    fork.branches.insert(r.default_branch.clone(), head.clone());
                }
                self.repos.insert(fork_name.clone(), fork);
                self.fork_waits.insert(fork_name.clone(), self.fork_delay);
            }
            return HttpResponse {
                status: 202,
                headers: Vec::new(),
                body: self.repo_json(&self.repos[&fork_name], true),
            };
        }
        if tail == "pulls" && method == "POST" {
            if !logged.authorized {
                return message(401, "Requires authentication");
            }
            let head = body.get("head").to_qstring();
            let base = body.get("base").to_qstring();
            for pr in &self.pull_requests {
                if pr.repo == name && pr.head == head && pr.state == "open" {
                    return message(
                        422,
                        &format!("Validation Failed: A pull request already exists for {head}."),
                    );
                }
            }
            let (head_repo, head_branch) = match head.find(':') {
                None => (name.clone(), head.clone()),
                Some(colon) => (
                    format!("{}/{}", &head[..colon], r.name),
                    head[colon + 1..].to_owned(),
                ),
            };
            if !self
                .repos
                .get(&head_repo)
                .is_some_and(|h| h.branches.contains_key(&head_branch))
            {
                return message(422, "Validation Failed: head invalid");
            }
            if !r.branches.contains_key(&base) {
                return message(422, "Validation Failed: base invalid");
            }
            let pr = PullRequest {
                number: self.pull_requests.len() as i32 + 1,
                repo: name.clone(),
                title: body.get("title").to_qstring(),
                body: body.get("body").to_qstring(),
                head,
                base,
                state: "open".to_owned(),
                merged: false,
            };
            self.pull_requests.push(pr.clone());
            return HttpResponse {
                status: 201,
                headers: Vec::new(),
                body: self.pull_json(&pr),
            };
        }
        if v(&rest, 0) == "pulls" && rest.len() == 2 && method == "GET" {
            let number = v(&rest, 1).parse::<i32>().unwrap_or(0);
            for pr in &self.pull_requests {
                if pr.repo == name && pr.number == number {
                    return HttpResponse {
                        status: 200,
                        headers: Vec::new(),
                        body: self.pull_json(pr),
                    };
                }
            }
            return message(404, "Not Found");
        }
        message(404, "Not Found")
    }
}

impl Default for FakeGitHub {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeGitHub {
    pub fn new() -> Self {
        FakeGitHub {
            st: Rc::new(RefCell::new(Gh {
                token: "ghp_TestTokenŹdźbło1234567890abcdefghij".to_owned(),
                login: "jan".to_owned(),
                scopes: Some("repo".to_owned()),
                repos: HashMap::new(),
                blobs: HashMap::new(),
                trees: HashMap::new(),
                commits: HashMap::new(),
                fork_waits: HashMap::new(),
                commit_counter: 0,
                anonymous: 0,
                pull_requests: Vec::new(),
                anonymous_limit: -1,
                fork_delay: 0,
                corrupt: HashMap::new(),
                stall_next: false,
                hook: None,
                requests: Vec::new(),
            })),
        }
    }

    // ---- accounts -------------------------------------------------------------------------

    /// The token the fake accepts and whose user it is.
    pub fn token(&self) -> String {
        self.st.borrow().token.clone()
    }

    pub fn login(&self) -> String {
        self.st.borrow().login.clone()
    }

    pub fn set_scopes(&self, scopes: Option<&str>) {
        self.st.borrow_mut().scopes = scopes.map(str::to_owned);
    }

    // ---- repositories ---------------------------------------------------------------------

    /// A repository with one commit holding `files` (none: an empty repository without
    /// branches).
    pub fn create_repo(&self, owner: &str, name: &str, files: &[(&str, &[u8])]) {
        self.st
            .borrow_mut()
            .create_repo(owner, name, files, "main", false);
    }

    pub fn create_repo_on(
        &self,
        owner: &str,
        name: &str,
        files: &[(&str, &[u8])],
        branch: &str,
        is_private: bool,
    ) {
        self.st
            .borrow_mut()
            .create_repo(owner, name, files, branch, is_private);
    }

    /// Changes a repository (`github.repo(name)->owner = …`).
    pub fn with_repo<T>(&self, full: &str, change: impl FnOnce(&mut Repo) -> T) -> Option<T> {
        self.st.borrow_mut().repos.get_mut(full).map(change)
    }

    pub fn repo(&self, full: &str) -> Option<Repo> {
        self.st.borrow().repos.get(full).cloned()
    }

    /// Someone else's push: a commit on `branch` (a new one starts from the default branch)
    /// changing `changes` (`None` removes a file; `modes` sets a file's mode); returns its id.
    pub fn push(&self, full: &str, branch: &str, changes: &[(&str, Option<&[u8]>)]) -> String {
        self.push_with(full, branch, changes, "A change on GitHub", &[])
    }

    pub fn push_with(
        &self,
        full: &str,
        branch: &str,
        changes: &[(&str, Option<&[u8]>)],
        message: &str,
        modes: &[(&str, &str)],
    ) -> String {
        let changes: BTreeMap<String, Option<Vec<u8>>> = changes
            .iter()
            .map(|(path, content)| ((*path).to_owned(), content.map(<[u8]>::to_vec)))
            .collect();
        let modes: BTreeMap<String, String> = modes
            .iter()
            .map(|(path, mode)| ((*path).to_owned(), (*mode).to_owned()))
            .collect();
        self.st
            .borrow_mut()
            .push(full, branch, &changes, message, &modes)
    }

    /// A file of a branch's newest commit (`None`: none).
    pub fn file(&self, full: &str, branch: &str, path: &str) -> Option<Vec<u8>> {
        self.st.borrow().files(full, branch).remove(path)
    }

    /// Every file of a branch (path → content).
    pub fn files(&self, full: &str, branch: &str) -> BTreeMap<String, Vec<u8>> {
        self.st.borrow().files(full, branch)
    }

    pub fn mode_of(&self, full: &str, branch: &str, path: &str) -> String {
        let st = self.st.borrow();
        let Some(r) = st.repos.get(full) else {
            return String::new();
        };
        let commit = r.branches.get(branch).cloned().unwrap_or_default();
        st.flatten(&st.tree_of(&commit))
            .get(path)
            .map(|e| e.mode.clone())
            .unwrap_or_default()
    }

    pub fn head(&self, full: &str, branch: &str) -> String {
        self.st
            .borrow()
            .repos
            .get(full)
            .and_then(|r| r.branches.get(branch).cloned())
            .unwrap_or_default()
    }

    /// A commit's message and parents.
    pub fn message_of(&self, commit: &str) -> String {
        self.st
            .borrow()
            .commits
            .get(commit)
            .map(|c| c.message.clone())
            .unwrap_or_default()
    }

    pub fn parents_of(&self, commit: &str) -> Vec<String> {
        self.st
            .borrow()
            .commits
            .get(commit)
            .map(|c| c.parents.clone())
            .unwrap_or_default()
    }

    /// Merge a pull request into its base branch (its head's newest tree becomes the base's).
    pub fn merge(&self, number: i32) {
        let mut st = self.st.borrow_mut();
        let Some(at) = st.pull_requests.iter().position(|p| p.number == number) else {
            return;
        };
        let pr = st.pull_requests[at].clone();
        let (head_repo, head_branch) = match pr.head.find(':') {
            None => (pr.repo.clone(), pr.head.clone()),
            Some(colon) => (
                format!(
                    "{}/{}",
                    &pr.head[..colon],
                    pr.repo.split_once('/').map_or("", |(_, n)| n)
                ),
                pr.head[colon + 1..].to_owned(),
            ),
        };
        let (Some(head_r), Some(base_r)) = (st.repos.get(&head_repo), st.repos.get(&pr.repo))
        else {
            return;
        };
        let head_commit = head_r
            .branches
            .get(&head_branch)
            .cloned()
            .unwrap_or_default();
        let base_commit = base_r.branches.get(&pr.base).cloned().unwrap_or_default();
        let tree = st.tree_of(&head_commit);
        let merged = st.make_commit(
            &tree,
            &[base_commit, head_commit],
            &format!("Merge pull request #{number}"),
        );
        if let Some(base) = st.repos.get_mut(&pr.repo) {
            base.branches.insert(pr.base.clone(), merged);
        }
        st.pull_requests[at].state = "closed".to_owned();
        st.pull_requests[at].merged = true;
    }

    pub fn close(&self, number: i32) {
        for pr in &mut self.st.borrow_mut().pull_requests {
            if pr.number == number {
                pr.state = "closed".to_owned();
            }
        }
    }

    pub fn pull_requests(&self) -> Vec<PullRequest> {
        self.st.borrow().pull_requests.clone()
    }

    // ---- behaviour ------------------------------------------------------------------------

    /// Requests without a token answer 403 "API rate limit exceeded" once this many were made
    /// (-1: no limit). raw.githubusercontent.com is never limited.
    pub fn set_anonymous_limit(&self, limit: i32) {
        self.st.borrow_mut().anonymous_limit = limit;
    }

    /// A new fork answers 404 to this many requests before it is ready.
    pub fn set_fork_delay(&self, requests: i32) {
        self.st.borrow_mut().fork_delay = requests;
    }

    /// raw.githubusercontent.com and the blobs endpoint answer these bytes instead (path or blob
    /// id → bytes).
    pub fn corrupt(&self, key: &str, bytes: &[u8]) {
        self.st
            .borrow_mut()
            .corrupt
            .insert(key.to_owned(), bytes.to_vec());
    }

    pub fn clear_corrupt(&self) {
        self.st.borrow_mut().corrupt.clear();
    }

    /// The next request is logged and never answered (a stalled connection).
    pub fn stall_next(&self) {
        self.st.borrow_mut().stall_next = true;
    }

    pub fn set_hook(&self, hook: Option<Hook>) {
        self.st.borrow_mut().hook = hook;
    }

    // ---- what happened --------------------------------------------------------------------

    pub fn requests(&self) -> Vec<Logged> {
        self.st.borrow().requests.clone()
    }

    pub fn count(&self, method: &str, path_part: &str, host: &str) -> usize {
        self.st
            .borrow()
            .requests
            .iter()
            .filter(|r| {
                (method.is_empty() || r.method == method)
                    && (path_part.is_empty() || r.path.contains(path_part))
                    && (host.is_empty() || r.host == host)
            })
            .count()
    }

    pub fn clear_log(&self) {
        self.st.borrow_mut().requests.clear();
    }

    // ---- the network ----------------------------------------------------------------------

    /// The answer to `request`; `None`: never (a stalled connection).
    pub fn handle(&self, request: &HttpRequest) -> Option<HttpResult> {
        let url = Url::new(&request.url);
        let query = request
            .url
            .split_once('?')
            .map(|(_, q)| q.split('#').next().unwrap_or("").to_owned())
            .unwrap_or_default();
        let logged = {
            let st = self.st.borrow();
            Logged {
                method: request.method.clone(),
                host: url.host(),
                path: percent_decoded(&url.path_fully_encoded()),
                query: percent_decoded(&query),
                authorized: request_header(request, "Authorization")
                    == format!("Bearer {}", st.token),
                body: request.body.clone(),
            }
        };
        {
            let mut st = self.st.borrow_mut();
            if st.stall_next {
                st.stall_next = false;
                st.requests.push(logged);
                return None; // never answered
            }
        }
        let hook = self.st.borrow().hook.clone();
        if let Some(hook) = hook {
            if let Some(hooked) = hook(request, &logged) {
                self.st.borrow_mut().requests.push(logged);
                return Some(Ok(hooked));
            }
        }
        let mut st = self.st.borrow_mut();
        let response = st.answer(request, &logged);
        st.requests.push(logged);
        Some(response)
    }

    /// `method` of `path` (after https://api.github.com/) asked of GitHub with its token, as the
    /// other hosts' fakes ask it.
    pub fn ask(&self, method: &str, path: &str, body: &[u8], accept: &str) -> HttpResponse {
        let mut request = HttpRequest::new(method, format!("https://api.github.com/{path}"));
        request.body = body.to_vec();
        request.headers.push(Header::new(
            "Authorization",
            format!("Bearer {}", self.token()),
        ));
        if !accept.is_empty() {
            request.headers.push(Header::new("Accept", accept));
        }
        match self.handle(&request) {
            Some(Ok(response)) => response,
            _ => HttpResponse {
                status: 502,
                ..HttpResponse::default()
            },
        }
    }
}
