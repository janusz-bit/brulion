//! A GitLab server for the github module's tests: the REST API (/api/v4) GitLabClient uses,
//! answered by translating each request to FakeGitHub's on the same object store — the user, a
//! project (by its url-encoded path), branches, the repository's tree by commit and path (paged,
//! `page_size` entries a page, the next page's number in X-Next-Page), raw blobs and files, a
//! file's commits — and commits of actions (POST …/repository/commits), refusing (400) a file
//! created that is there or updated or deleted that is not.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use brulion_github::is_sha;
use brulion_host::{HttpRequest, HttpResponse, HttpResult};
use brulion_qt::{base64, percent_decoded, to_percent_encoding};
use brulion_qtjson::{Value, parse};
use brulion_qurl::Url;

use super::fakeforgejo::object_list;
use super::fakegithub::{
    FakeGitHub, arr, json_answer, obj, object_of, query_item, query_item_raw, query_of, set_header,
};

const RAW: &str = "application/vnd.github.raw+json";

#[derive(Clone)]
pub struct FakeGitLab {
    github: FakeGitHub,
    /// Requests translated so far (method and the API path after /api/v4/, decoded).
    pub log: Rc<RefCell<Vec<String>>>,
    /// The PRIVATE-TOKEN header of the last request ("" none).
    pub token: Rc<RefCell<String>>,
    /// Entries a page of a tree's listing (GitLab's per_page, capped at it).
    pub page_size: Rc<Cell<i32>>,
}

impl std::fmt::Debug for FakeGitLab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeGitLab").finish_non_exhaustive()
    }
}

fn not_found() -> HttpResponse {
    json_answer(404, &obj(vec![("message", "404 Not Found".into())]))
}

fn encoded_keeping_slash(text: &str) -> String {
    to_percent_encoding(text.as_bytes(), b"/", b"")
}

impl FakeGitLab {
    pub fn new(github: &FakeGitHub) -> Self {
        FakeGitLab {
            github: github.clone(),
            log: Rc::new(RefCell::new(Vec::new())),
            token: Rc::new(RefCell::new(String::new())),
            page_size: Rc::new(Cell::new(2)),
        }
    }

    pub fn log(&self) -> Vec<String> {
        self.log.borrow().clone()
    }

    pub fn token(&self) -> String {
        self.token.borrow().clone()
    }

    pub fn handle(&self, request: &HttpRequest) -> HttpResult {
        Ok(self.answer(request))
    }

    fn answer(&self, request: &HttpRequest) -> HttpResponse {
        let url = Url::new(&request.url);
        let full = url.path_fully_encoded();
        let path = match full.find("/api/v4/") {
            Some(at) => full[at + 8..].to_owned(),
            None => full.clone(),
        };
        self.log
            .borrow_mut()
            .push(format!("{} {}", request.method, percent_decoded(&path)));
        self.token.borrow_mut().clear();
        for header in &request.headers {
            if header.name == "PRIVATE-TOKEN" {
                *self.token.borrow_mut() = header.value.clone();
            }
        }
        if path == "user" {
            let r = self.github.ask("GET", "user", b"", "");
            if r.status != 200 {
                return r;
            }
            let u = object_of(&r);
            return json_answer(
                200,
                &obj(vec![
                    ("username", u.get("login").clone()),
                    ("name", u.get("name").clone()),
                ]),
            );
        }
        if path == "version" {
            // (wants a token, as on most servers)
            return if self.token.borrow().is_empty() {
                json_answer(401, &obj(vec![("message", "401 Unauthorized".into())]))
            } else {
                json_answer(200, &obj(vec![("version", "17.6.0".into())]))
            };
        }
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() < 2 || parts[0] != "projects" {
            return not_found();
        }
        self.project(&percent_decoded(parts[1]), &parts[2..].join("/"), request)
    }

    fn commit_of(&self, repo: &str, git_ref: &str) -> String {
        if is_sha(git_ref) {
            git_ref.to_owned()
        } else {
            self.github.head(repo, git_ref)
        }
    }

    fn project(&self, repo: &str, rest: &str, request: &HttpRequest) -> HttpResponse {
        let g = &self.github;
        let base = format!("repos/{repo}");
        let query = query_of(&request.url);
        if rest.is_empty() {
            let empty = g.repo(repo).is_some_and(|r| r.branches.is_empty());
            let r = g.ask("GET", &base, b"", "");
            if r.status != 200 {
                return r;
            }
            let p = object_of(&r);
            let push = p.get("permissions").get("push").to_bool();
            return json_answer(
                200,
                &obj(vec![
                    ("path_with_namespace", p.get("full_name").clone()),
                    ("default_branch", p.get("default_branch").clone()),
                    (
                        "visibility",
                        if p.get("private").to_bool() {
                            "private"
                        } else {
                            "public"
                        }
                        .into(),
                    ),
                    ("archived", p.get("archived").clone()),
                    ("empty_repo", empty.into()),
                    (
                        "web_url",
                        format!("https://gitlab.com/{}", p.get("full_name").to_qstring()).into(),
                    ),
                    (
                        "permissions",
                        obj(vec![(
                            "project_access",
                            obj(vec![("access_level", (if push { 30 } else { 10 }).into())]),
                        )]),
                    ),
                ]),
            );
        }
        if let Some(branch) = rest.strip_prefix("repository/branches/") {
            let branch = percent_decoded(branch);
            let head = g.head(repo, &branch);
            if head.is_empty() {
                return not_found();
            }
            return json_answer(
                200,
                &obj(vec![
                    ("name", branch.as_str().into()),
                    ("commit", obj(vec![("id", head.into())])),
                ]),
            );
        }
        if rest == "repository/branches" {
            let r = g.ask("GET", &format!("{base}/git/matching-refs/heads"), b"", "");
            let list: Vec<Value> = object_list(&r)
                .iter()
                .map(|v| {
                    let name = v.get("ref").to_qstring();
                    obj(vec![("name", name.get(11..).unwrap_or("").into())])
                })
                .collect();
            return json_answer(r.status, &arr(list));
        }
        if rest == "repository/tree" {
            return self.tree_listing(repo, &query);
        }
        if rest.starts_with("repository/blobs/") && rest.ends_with("/raw") {
            let sha = &rest[17..rest.len() - 4];
            return g.ask("GET", &format!("{base}/git/blobs/{sha}"), b"", RAW);
        }
        if rest.starts_with("repository/files/") && rest.ends_with("/raw") {
            let file = percent_decoded(&rest[17..rest.len() - 4]);
            let commit = self.commit_of(repo, &query_item(&query, "ref"));
            let r = g.ask(
                "GET",
                &format!(
                    "{base}/contents/{}?ref={commit}",
                    encoded_keeping_slash(&file)
                ),
                b"",
                "",
            );
            if r.status != 200 {
                return r;
            }
            let sha = object_of(&r).get("sha").to_qstring();
            return g.ask("GET", &format!("{base}/git/blobs/{sha}"), b"", RAW);
        }
        if rest == "repository/commits" && request.method == "GET" {
            let r = g.ask(
                "GET",
                &format!(
                    "{base}/commits?sha={}&path={}&per_page={}",
                    query_item_raw(&query, "ref_name"),
                    query_item_raw(&query, "path"),
                    query_item(&query, "per_page")
                ),
                b"",
                "",
            );
            if r.status != 200 {
                return r;
            }
            let list: Vec<Value> = object_list(&r)
                .iter()
                .map(|v| {
                    let c = v.get("commit");
                    let author = c.get("author");
                    let message = c.get("message").to_qstring();
                    obj(vec![
                        ("id", v.get("sha").clone()),
                        ("title", message.split('\n').next().unwrap_or("").into()),
                        ("message", c.get("message").clone()),
                        ("author_name", author.get("name").clone()),
                        ("authored_date", author.get("date").clone()),
                    ])
                })
                .collect();
            return json_answer(200, &arr(list));
        }
        if rest == "repository/commits" && request.method == "POST" {
            return self.commit_actions(repo, &parse(&request.body).unwrap_or(Value::Undefined));
        }
        if let Some(file) = rest.strip_prefix("repository/files/") {
            if request.method == "POST" {
                return self.put_file(
                    repo,
                    &percent_decoded(file),
                    &parse(&request.body).unwrap_or(Value::Undefined),
                );
            }
        }
        not_found()
    }

    fn tree_listing(&self, repo: &str, query: &str) -> HttpResponse {
        let g = &self.github;
        let commit = self.commit_of(repo, &query_item(query, "ref"));
        let folder = query_item(query, "path");
        let recursive = query_item(query, "recursive") == "true";
        let per_page = self.page_size.get().min(
            query_item(query, "per_page")
                .parse::<i32>()
                .unwrap_or(0)
                .max(1),
        ) as usize;
        let page = query_item(query, "page").parse::<i32>().unwrap_or(0).max(1) as usize;
        let base = format!("repos/{repo}");
        // A page of the entries (GitLab's id: Git's own, of folders too).
        let answer = |all: Vec<Value>| {
            let from = (page - 1) * per_page;
            let to = all.len().min(page * per_page);
            let slice: Vec<Value> = if from < to {
                all[from..to].to_vec()
            } else {
                Vec::new()
            };
            let mut r = json_answer(200, &arr(slice));
            if page * per_page < all.len() {
                set_header(&mut r, "x-next-page", &(page + 1).to_string());
            }
            r
        };
        if !recursive {
            // (One folder: GitHub's listing of its contents, which names its folders' trees.)
            let place = if folder.is_empty() {
                String::new()
            } else {
                format!("/{}", encoded_keeping_slash(&folder))
            };
            let r = g.ask(
                "GET",
                &format!("{base}/contents{place}?ref={commit}"),
                b"",
                "",
            );
            if r.status != 200 {
                return not_found();
            }
            let all: Vec<Value> = object_list(&r)
                .iter()
                .map(|e| {
                    let dir = e.get("type").to_qstring() == "dir";
                    obj(vec![
                        ("id", e.get("sha").clone()),
                        ("name", e.get("name").clone()),
                        ("type", if dir { "tree" } else { "blob" }.into()),
                        ("path", e.get("path").clone()),
                        ("mode", if dir { "040000" } else { "100644" }.into()),
                    ])
                })
                .collect();
            return answer(all);
        }
        let c = g.ask("GET", &format!("{base}/git/commits/{commit}"), b"", "");
        if c.status != 200 {
            return not_found();
        }
        let tree = object_of(&c).get("tree").get("sha").to_qstring();
        let t = g.ask(
            "GET",
            &format!("{base}/git/trees/{tree}?recursive=1"),
            b"",
            "",
        );
        let prefix = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        let mut all = Vec::new();
        for e in object_of(&t).get("tree").items() {
            let path = e.get("path").to_qstring();
            if !path.starts_with(&prefix) {
                continue;
            }
            all.push(obj(vec![
                ("id", e.get("sha").clone()),
                ("name", path.rsplit('/').next().unwrap_or("").into()),
                ("type", e.get("type").clone()),
                ("path", path.as_str().into()),
                ("mode", e.get("mode").clone()),
            ]));
        }
        if all.is_empty() && !folder.is_empty() {
            return not_found();
        }
        answer(all)
    }

    fn commit_actions(&self, repo: &str, body: &Value) -> HttpResponse {
        let g = &self.github;
        let branch = body.get("branch").to_qstring();
        let mut changes: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
        for a in body.get("actions").items() {
            let path = a.get("file_path").to_qstring();
            let action = a.get("action").to_qstring();
            let there = g.file(repo, &branch, &path).is_some();
            if action == "create" && there {
                return json_answer(
                    400,
                    &obj(vec![(
                        "message",
                        "A file with this name already exists".into(),
                    )]),
                );
            }
            if action != "create" && !there {
                return json_answer(
                    400,
                    &obj(vec![(
                        "message",
                        "A file with this name doesn't exist".into(),
                    )]),
                );
            }
            // (Content is text unless `encoding` is base64.)
            let content = a.get("content").to_qstring();
            let bytes = if a.get("encoding").to_qstring() == "base64" {
                base64::decode_lenient(content.as_bytes())
            } else {
                content.into_bytes()
            };
            changes.insert(
                path,
                if action == "delete" {
                    None
                } else {
                    Some(bytes)
                },
            );
        }
        let borrowed: Vec<(&str, Option<&[u8]>)> = changes
            .iter()
            .map(|(path, content)| (path.as_str(), content.as_deref()))
            .collect();
        let commit = g.push_with(
            repo,
            &branch,
            &borrowed,
            &body.get("commit_message").to_qstring(),
            &[],
        );
        json_answer(201, &obj(vec![("id", commit.into())]))
    }

    fn put_file(&self, repo: &str, path: &str, body: &Value) -> HttpResponse {
        let g = &self.github;
        let branch = body.get("branch").to_qstring();
        if g.file(repo, &branch, path).is_some() {
            return json_answer(
                400,
                &obj(vec![(
                    "message",
                    "A file with this name already exists".into(),
                )]),
            );
        }
        let content = base64::decode_lenient(body.get("content").to_qstring().as_bytes());
        g.push_with(
            repo,
            &branch,
            &[(path, Some(content.as_slice()))],
            &body.get("commit_message").to_qstring(),
            &[],
        );
        json_answer(
            201,
            &obj(vec![
                ("file_path", path.into()),
                ("branch", branch.as_str().into()),
            ]),
        )
    }
}
