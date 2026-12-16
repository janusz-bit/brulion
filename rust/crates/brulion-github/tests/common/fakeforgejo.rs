//! A Forgejo server for the github module's tests: the REST API (/api/v1) ForgejoClient uses,
//! answered by translating each request to FakeGitHub's on the same object store — repositories,
//! branches (their commit's id), commits (their tree), recursive trees, the contents API, blobs
//! (as base64), a file's commits, raw files — and ChangeFiles (POST …/contents) as GitHub's blobs,
//! tree, commit and branch move, refusing (422) a file whose blob is no longer the one named
//! (`sha`).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use brulion_github::blob_sha;
use brulion_host::{HttpRequest, HttpResponse, HttpResult};
use brulion_qt::base64;
use brulion_qtjson::{Value, parse};
use brulion_qurl::Url;

use super::fakegithub::{
    FakeGitHub, arr, json_answer, obj, object_of, query_item, query_item_raw, query_of,
};

const RAW: &str = "application/vnd.github.raw+json";

#[derive(Clone)]
pub struct FakeForgejo {
    github: FakeGitHub,
    /// Requests translated so far (method and the API path after /api/v1/).
    pub log: Rc<RefCell<Vec<String>>>,
    /// Entries of a recursive tree per page (Forgejo's `[api] DEFAULT_GIT_TREES_PER_PAGE`, at
    /// most what `per_page` asks for): its pages are `page=1..`, each but the last `truncated`;
    /// 0 lists the whole tree at once.
    pub tree_page_size: Rc<Cell<usize>>,
}

impl std::fmt::Debug for FakeForgejo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeForgejo").finish_non_exhaustive()
    }
}

fn not_found() -> HttpResponse {
    json_answer(404, &obj(vec![("message", "Not Found".into())]))
}

impl FakeForgejo {
    pub fn new(github: &FakeGitHub) -> Self {
        FakeForgejo {
            github: github.clone(),
            log: Rc::new(RefCell::new(Vec::new())),
            tree_page_size: Rc::new(Cell::new(0)),
        }
    }

    pub fn log(&self) -> Vec<String> {
        self.log.borrow().clone()
    }

    pub fn handle(&self, request: &HttpRequest) -> HttpResult {
        Ok(self.answer(request))
    }

    fn answer(&self, request: &HttpRequest) -> HttpResponse {
        let url = Url::new(&request.url);
        let full = url.path_fully_encoded();
        let path = match full.find("/api/v1/") {
            Some(at) => full[at + 8..].to_owned(),
            None => full.clone(),
        };
        let query = query_of(&request.url);
        self.log
            .borrow_mut()
            .push(format!("{} {path}", request.method));
        // (A token there: "token <it>"; none — reads of public repositories only, as on GitHub.)
        let parts: Vec<&str> = path.split('/').collect();
        let g = &self.github;
        if path == "user" {
            return g.ask("GET", "user", b"", "");
        }
        if path == "version" {
            return json_answer(200, &obj(vec![("version", "11.0.1+gitea-1.22.0".into())]));
        }
        if parts.len() < 3 || parts[0] != "repos" {
            return not_found();
        }
        let repo = format!("{}/{}", parts[1], parts[2]);
        let rest = parts[3..].join("/");
        let base = format!("repos/{repo}");
        if rest.is_empty() {
            let empty = g.repo(&repo).is_some_and(|r| r.branches.is_empty());
            let r = g.ask("GET", &base, b"", "");
            if r.status != 200 {
                return r;
            }
            let Value::Object(mut o) = object_of(&r) else {
                return r;
            };
            o.insert("empty", empty);
            return json_answer(200, &Value::Object(o));
        }
        if rest.starts_with("branches/") {
            let r = g.ask("GET", &format!("{base}/{rest}"), b"", "");
            if r.status != 200 {
                return r;
            }
            let b = object_of(&r);
            return json_answer(
                200,
                &obj(vec![
                    ("name", b.get("name").clone()),
                    (
                        "commit",
                        obj(vec![("id", b.get("commit").get("sha").clone())]),
                    ),
                ]),
            );
        }
        if rest == "branches" {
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
        if rest.starts_with("git/commits/") {
            let r = g.ask("GET", &format!("{base}/{rest}"), b"", "");
            if r.status != 200 {
                return r;
            }
            let c = object_of(&r);
            return json_answer(
                200,
                &obj(vec![
                    ("sha", c.get("sha").clone()),
                    ("commit", obj(vec![("tree", c.get("tree").clone())])),
                ]),
            );
        }
        if rest.starts_with("git/trees/") {
            let recursive = query_item(&query, "recursive") == "true";
            let r = g.ask(
                "GET",
                &format!(
                    "{base}/{rest}{}",
                    if recursive { "?recursive=1" } else { "" }
                ),
                b"",
                "",
            );
            let size = self.tree_page_size.get();
            if !recursive || size == 0 || r.status != 200 {
                return r;
            }
            return paged_tree(&object_of(&r), &query, size);
        }
        if rest.starts_with("git/blobs/") {
            let r = g.ask("GET", &format!("{base}/{rest}"), b"", RAW);
            if r.status != 200 {
                return r;
            }
            return json_answer(
                200,
                &obj(vec![
                    ("encoding", "base64".into()),
                    ("content", base64::encode(&r.body).into()),
                ]),
            );
        }
        if rest == "commits" {
            return g.ask(
                "GET",
                &format!(
                    "{base}/commits?sha={}&path={}&per_page={}",
                    query_item_raw(&query, "sha"),
                    query_item_raw(&query, "path"),
                    query_item(&query, "limit")
                ),
                b"",
                "",
            );
        }
        if let Some(file) = rest.strip_prefix("raw/") {
            let r = g.ask(
                "GET",
                &format!(
                    "{base}/contents/{file}?ref={}",
                    query_item_raw(&query, "ref")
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
        if rest == "contents" && request.method == "POST" {
            return self.change_files(&base, &parse(&request.body).unwrap_or(Value::Undefined));
        }
        if rest.starts_with("contents") && request.method == "GET" {
            return g.ask(
                "GET",
                &format!("{base}/{rest}?ref={}", query_item_raw(&query, "ref")),
                b"",
                "",
            );
        }
        if rest.starts_with("contents/") && request.method == "POST" {
            let input = parse(&request.body).unwrap_or(Value::Undefined);
            let mut members = vec![
                ("message", input.get("message").clone()),
                ("content", input.get("content").clone()),
            ];
            if input.as_object().is_some_and(|o| o.contains_key("branch")) {
                members.push(("branch", input.get("branch").clone()));
            }
            let body = super::fakegithub::text_of(&obj(members));
            let r = g.ask("PUT", &format!("{base}/{rest}"), body.as_bytes(), "");
            let status = if r.status == 200 || r.status == 201 {
                201
            } else {
                r.status
            };
            return json_answer(
                status,
                &obj(vec![(
                    "commit",
                    obj(vec![(
                        "sha",
                        object_of(&r).get("commit").get("sha").clone(),
                    )]),
                )]),
            );
        }
        not_found()
    }

    fn change_files(&self, repo: &str, body: &Value) -> HttpResponse {
        let g = &self.github;
        let branch = body.get("branch").to_qstring();
        let name = repo.strip_prefix("repos/").unwrap_or(repo).to_owned();
        let head = g.head(&name, &branch);
        let files = body.get("files").items();
        // Each named blob must be the file's now (else 422, as Forgejo answers a stale sha).
        for f in files {
            let now = g.file(&name, &branch, &f.get("path").to_qstring());
            let operation = f.get("operation").to_qstring();
            if operation == "create" && now.is_some() {
                return json_answer(
                    422,
                    &obj(vec![("message", "repository file already exists".into())]),
                );
            }
            if operation != "create" {
                let stale = match &now {
                    None => true,
                    Some(bytes) => blob_sha(bytes) != f.get("sha").to_qstring(),
                };
                if stale {
                    return json_answer(422, &obj(vec![("message", "sha does not match".into())]));
                }
            }
        }
        // One commit of them on the branch (FakeGitHub's own push: the same store).
        let mut contents: Vec<(String, Option<Vec<u8>>)> = Vec::new();
        for f in files {
            let content = if f.get("operation").to_qstring() == "delete" {
                None
            } else {
                Some(base64::decode_lenient(
                    f.get("content").to_qstring().as_bytes(),
                ))
            };
            contents.push((f.get("path").to_qstring(), content));
        }
        let changes: BTreeMap<String, Option<Vec<u8>>> = contents.into_iter().collect();
        if g.head(&name, &branch) != head {
            return json_answer(409, &obj(vec![("message", "the branch moved".into())]));
        }
        let borrowed: Vec<(&str, Option<&[u8]>)> = changes
            .iter()
            .map(|(path, content)| (path.as_str(), content.as_deref()))
            .collect();
        let commit = g.push_with(
            &name,
            &branch,
            &borrowed,
            &body.get("message").to_qstring(),
            &[],
        );
        json_answer(
            201,
            &obj(vec![("commit", obj(vec![("sha", commit.into())]))]),
        )
    }
}

/// One page of a recursive tree as Forgejo answers it: `page` (from 1) of `size` entries at most
/// (`per_page` may ask for fewer), `truncated` while pages follow it.
fn paged_tree(tree: &Value, query: &str, size: usize) -> HttpResponse {
    let asked = query_item(query, "per_page")
        .parse::<usize>()
        .unwrap_or(size);
    let size = if asked == 0 { size } else { asked.min(size) };
    let page = query_item(query, "page")
        .parse::<usize>()
        .unwrap_or(1)
        .max(1);
    let entries = tree.get("tree").items();
    let start = ((page - 1) * size).min(entries.len());
    let end = (start + size).min(entries.len());
    json_answer(
        200,
        &obj(vec![
            ("sha", tree.get("sha").clone()),
            ("tree", arr(entries[start..end].to_vec())),
            ("truncated", (end < entries.len()).into()),
            ("page", (page as i64).into()),
            ("total_count", (entries.len() as i64).into()),
        ]),
    )
}

/// The items of an answer's array body.
pub fn object_list(response: &HttpResponse) -> Vec<Value> {
    parse(&response.body)
        .map(|v| v.items().to_vec())
        .unwrap_or_default()
}
