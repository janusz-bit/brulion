//! The C++ tests' `FakeWebDavServer` (fakewebdavserver.h): an in-memory WebDAV server of the
//! Nextcloud flavour that is an [`HttpTransport`], so the WebDAV client is tested over HTTP
//! requests as the C++ tests do. PROPFIND (Depth 0/1; "infinity" is refused as Nextcloud does),
//! GET, PUT (If-Match / If-None-Match, 409 when the parent is missing), DELETE (If-Match), MKCOL
//! (405 if it exists, 409 if the parent is missing), MOVE (Destination, Overwrite; moved files
//! keep their ETags like on Nextcloud) and Basic auth. Every file and folder has an oc:fileid
//! (kept on overwrite and move). Hooks inject failures, stalls and concurrent changes; every
//! request is logged.
//!
//! Differences from the C++ one: answers arrive when the loop runs a number of turns (the
//! latency of a method is in turns, `set_latency`) and a request with a time limit gets a Timeout
//! answer when the method's *virtual* latency in ms (`set_virtual_ms`) exceeds it or a hook
//! never answers — the transport's own time limit, which the host enforces in the app.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use brulion_qurl::{ParsingMode, Url, from_percent_encoding};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse, timeout_text};
use brulion_sync::remote::{Callback, Post};
use brulion_sync::{basic_auth, http_date};

use super::TestRuntime as EventLoop;

#[derive(Clone)]
pub struct FakeOptions {
    /// DAV root of the user.
    pub root: String,
    pub origin: String,
    pub username: String,
    pub password: String,
    /// Namespace prefix: "d" (Nextcloud), "D" (Apache), "" (default ns).
    pub prefix: String,
    /// Hrefs as full URLs instead of absolute paths.
    pub full_url_hrefs: bool,
    /// Send ETag headers on PUT responses.
    pub put_etag: bool,
    /// No ETags at all (getetag, ETag headers).
    pub no_etags: bool,
    /// False: MOVE answers 405.
    pub supports_move: bool,
    /// False: moved files get new ETags.
    pub move_keeps_etags: bool,
    /// List oc:fileid (Nextcloud, ownCloud).
    pub file_ids: bool,
    /// !file_ids: answer oc:fileid with 404 (a generic server).
    pub file_ids_unknown: bool,
    /// Keep a file's earlier contents as Nextcloud's files_versions does (with file_ids).
    pub versions: bool,
    /// Clock (ms); default 2026-10-14 08:00:00 UTC.
    pub now: Option<Rc<dyn Fn() -> i64>>,
    /// streams(): uploads come as a body reader (read here in pieces), a 2xx answer goes to the
    /// body sink in pieces.
    pub streams: bool,
    /// Bytes per piece handed to a sink / read from a reader.
    pub stream_piece: usize,
}

impl Default for FakeOptions {
    fn default() -> Self {
        Self {
            root: "/remote.php/dav/files/jan".to_owned(),
            origin: "https://chmura.example.pl".to_owned(),
            username: "jan".to_owned(),
            password: "hasło-źdźbło".to_owned(),
            prefix: "d".to_owned(),
            full_url_hrefs: false,
            put_etag: true,
            no_etags: false,
            supports_move: true,
            move_keeps_etags: true,
            file_ids: false,
            file_ids_unknown: false,
            versions: false,
            now: None,
            streams: false,
            stream_piece: 64 * 1024,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub is_dir: bool,
    pub data: Vec<u8>,
    pub mtime: i64,
    pub etag: String,
    pub file_id: String,
    pub author: String,
}

#[derive(Debug, Clone)]
struct Version {
    id: String,
    data: Vec<u8>,
    mtime: i64,
    author: String,
}

#[derive(Debug, Clone)]
pub struct LoggedRequest {
    pub method: String,
    /// Decoded absolute server path, no trailing slash.
    pub path: String,
    pub headers: Vec<(String, String)>,
}

impl LoggedRequest {
    pub fn header(&self, name: &str) -> String {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
}

/// A hook may return a response to replace the normal handling ([`no_response`]: never answer).
pub type Hook = Rc<dyn Fn(&TransportRequest, &str) -> Option<TransportResponse>>;

pub fn response(status: i32, body: &[u8], headers: &[(&str, &str)]) -> TransportResponse {
    TransportResponse::with_headers(status, body, headers)
}

/// A response for hooks meaning "never answer" (a stalled connection).
pub fn no_response() -> TransportResponse {
    TransportResponse {
        status: -1,
        ..TransportResponse::default()
    }
}

pub fn status(code: i32) -> TransportResponse {
    TransportResponse::with_status(code, b"")
}

fn encode_href(path: &str) -> String {
    path.split('/')
        .map(|part| {
            if part.is_empty() {
                String::new()
            } else {
                brulion_qt::to_percent_encoding(part.as_bytes(), b"", b"")
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn decode_path(url: &str) -> String {
    let url = Url::parse(url, ParsingMode::Tolerant);
    let encoded = url.path_fully_encoded();
    let mut path = encoded
        .split('/')
        .map(from_percent_encoding)
        .collect::<Vec<_>>()
        .join("/");
    while path.len() > 1 && path.ends_with('/') {
        path.pop();
    }
    if path.is_empty() {
        "/".to_owned()
    } else {
        path
    }
}

fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

fn unquote(etag: &str) -> String {
    let mut s = etag.trim();
    if let Some(rest) = s.strip_prefix("W/") {
        s = rest;
    }
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = &s[1..s.len() - 1];
    }
    s.to_owned()
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn quoted(etag: &str) -> String {
    format!("\"{etag}\"")
}

/// Requests in flight by method and the highest numbers so far.
#[derive(Default)]
struct Counts {
    in_flight: HashMap<String, i32>,
    peak: HashMap<String, i32>,
}

#[derive(Default)]
struct State {
    nodes: BTreeMap<String, Node>,
    versions: HashMap<String, Vec<Version>>,
    log: Vec<LoggedRequest>,
    latency: HashMap<String, u32>,
    virtual_ms: HashMap<String, i64>,
    largest_payload: usize,
    drop_suffix: Option<String>,
    drop_after: i64,
    etag_counter: u32,
    file_id_counter: u32,
}

pub struct FakeWebDavServer {
    pub options: FakeOptions,
    st: RefCell<State>,
    hooks: RefCell<Vec<Hook>>,
    post: Post,
    counts: Rc<RefCell<Counts>>,
}

impl std::fmt::Debug for FakeWebDavServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakeWebDavServer")
    }
}

impl FakeWebDavServer {
    pub fn new(event_loop: &Rc<EventLoop>) -> Rc<Self> {
        Self::with_options(event_loop, FakeOptions::default())
    }

    pub fn with_options(event_loop: &Rc<EventLoop>, options: FakeOptions) -> Rc<Self> {
        let server = Rc::new(Self {
            options,
            st: RefCell::new(State {
                drop_after: -1,
                ..State::default()
            }),
            hooks: RefCell::new(Vec::new()),
            post: event_loop.post(),
            counts: Rc::new(RefCell::new(Counts::default())),
        });
        // The user's root and its ancestors exist.
        server.mkdirs_abs(&server.options.root.clone());
        server
    }

    pub fn as_transport(self: &Rc<Self>) -> Rc<dyn HttpTransport> {
        Rc::clone(self) as Rc<dyn HttpTransport>
    }

    pub fn add_hook(&self, hook: Hook) {
        self.hooks.borrow_mut().push(hook);
    }

    pub fn set_hooks(&self, hooks: Vec<Hook>) {
        *self.hooks.borrow_mut() = hooks;
    }

    pub fn clear_hooks(&self) {
        self.hooks.borrow_mut().clear();
    }

    fn now(&self) -> i64 {
        match &self.options.now {
            Some(now) => now(),
            None => 1_791_964_800_000, // 2026-10-14 08:00:00 UTC
        }
    }

    /// URL of a folder below the user root (for the client's base URL).
    pub fn url(&self, folder: &str) -> String {
        let mut out = format!("{}{}", self.options.origin, self.options.root);
        if !folder.is_empty() {
            out.push('/');
            out.push_str(&encode_href(folder));
        }
        out
    }

    /// Absolute decoded server path of a path relative to the user root.
    pub fn abs(&self, rel: &str) -> String {
        if rel.is_empty() {
            self.options.root.clone()
        } else {
            format!("{}/{rel}", self.options.root)
        }
    }

    /// Answers to `method` come after this many turns of the event loop.
    pub fn set_latency(&self, method: &str, turns: u32) {
        self.st
            .borrow_mut()
            .latency
            .insert(method.to_owned(), turns);
    }

    /// `method`'s requests take this long in a time limit's eyes (virtual ms): over it, they time
    /// out.
    pub fn set_virtual_ms(&self, method: &str, ms: i64) {
        self.st
            .borrow_mut()
            .virtual_ms
            .insert(method.to_owned(), ms);
    }

    /// Highest number of requests of `method` in flight at once.
    pub fn peak_in_flight(&self, method: &str) -> i32 {
        self.counts.borrow().peak.get(method).copied().unwrap_or(0)
    }

    /// The largest body that crossed the transport whole, either way: with streams(), what a
    /// client held in memory at once for a transfer.
    pub fn largest_payload(&self) -> usize {
        self.st.borrow().largest_payload
    }

    /// Streamed GETs whose path ends with `suffix` break off after `bytes` were handed over, as
    /// a dropped connection does; a negative `bytes` stops none.
    pub fn drop_streamed_gets(&self, suffix: &str, bytes: i64) {
        let mut st = self.st.borrow_mut();
        st.drop_suffix = Some(suffix.to_owned());
        st.drop_after = bytes;
    }

    pub fn requests(&self, method: &str) -> Vec<LoggedRequest> {
        self.st
            .borrow()
            .log
            .iter()
            .filter(|r| method.is_empty() || r.method == method)
            .cloned()
            .collect()
    }

    pub fn clear_log(&self) {
        self.st.borrow_mut().log.clear();
    }

    pub fn log_size(&self) -> usize {
        self.st.borrow().log.len()
    }

    // --- direct access (as another client would)

    fn next_etag(&self) -> String {
        let mut st = self.st.borrow_mut();
        st.etag_counter += 1;
        format!("e{:06x}", st.etag_counter)
    }

    fn next_file_id(&self) -> String {
        let mut st = self.st.borrow_mut();
        st.file_id_counter += 1;
        format!("{:08}ocfake", st.file_id_counter)
    }

    fn dir_node(&self) -> Node {
        Node {
            is_dir: true,
            data: Vec::new(),
            mtime: self.now(),
            etag: self.next_etag(),
            file_id: self.next_file_id(),
            author: String::new(),
        }
    }

    fn mkdirs_abs(&self, abs_path: &str) {
        let mut current = String::new();
        for segment in abs_path.split('/').filter(|s| !s.is_empty()) {
            current.push('/');
            current.push_str(segment);
            if !self.st.borrow().nodes.contains_key(&current) {
                let node = self.dir_node();
                self.st.borrow_mut().nodes.insert(current.clone(), node);
            }
        }
    }

    pub fn mkdir(&self, rel: &str) {
        self.mkdirs_abs(&self.abs(rel));
    }

    pub fn put_file(&self, rel: &str, content: &[u8]) {
        let p = self.abs(rel);
        self.mkdirs_abs(parent_of(&p));
        let existing = self.st.borrow().nodes.get(&p).cloned();
        let id = match existing {
            Some(n) if !n.is_dir => n.file_id,
            _ => self.next_file_id(),
        };
        let node = Node {
            is_dir: false,
            data: content.to_vec(),
            mtime: self.now(),
            etag: self.next_etag(),
            file_id: id,
            author: self.options.username.clone(),
        };
        self.st.borrow_mut().nodes.insert(p, node);
    }

    /// … written by `author` (the earlier content becomes a version, `options.versions`).
    pub fn put_file_by(&self, rel: &str, content: &[u8], author: &str) {
        let p = self.abs(rel);
        let existing = self.st.borrow().nodes.get(&p).cloned();
        if let Some(node) = existing.filter(|n| !n.is_dir) {
            self.keep_version(&node);
        }
        self.put_file(rel, content);
        if let Some(node) = self.st.borrow_mut().nodes.get_mut(&p) {
            node.author = author.to_owned();
        }
    }

    pub fn put_text(&self, rel: &str, text: &str) {
        self.put_file(rel, text.as_bytes());
    }

    fn keep_version(&self, node: &Node) {
        if self.options.versions {
            self.st
                .borrow_mut()
                .versions
                .entry(node.file_id.clone())
                .or_default()
                .push(Version {
                    id: (node.mtime / 1000).to_string(),
                    data: node.data.clone(),
                    mtime: node.mtime,
                    author: node.author.clone(),
                });
        }
    }

    /// Remove a file or folder directly on the server.
    pub fn remove(&self, rel: &str) {
        let p = self.abs(rel);
        let prefix = format!("{p}/");
        self.st
            .borrow_mut()
            .nodes
            .retain(|k, _| !(*k == p || k.starts_with(&prefix)));
    }

    fn move_nodes(&self, from_abs: &str, to_abs: &str) {
        let prefix = format!("{from_abs}/");
        let mut moved: Vec<(String, Node)> = Vec::new();
        {
            let mut st = self.st.borrow_mut();
            if let Some(node) = st.nodes.remove(from_abs) {
                moved.push((to_abs.to_owned(), node));
            }
            let keys: Vec<String> = st
                .nodes
                .range(prefix.clone()..)
                .take_while(|(k, _)| k.starts_with(&prefix))
                .map(|(k, _)| k.clone())
                .collect();
            for key in keys {
                if let Some(node) = st.nodes.remove(&key) {
                    moved.push((format!("{to_abs}{}", &key[from_abs.len()..]), node));
                }
            }
        }
        for (key, mut node) in moved {
            if !self.options.move_keeps_etags {
                node.etag = self.next_etag();
            }
            self.st.borrow_mut().nodes.insert(key, node);
        }
    }

    /// Move a file or folder directly on the server (as another client's MOVE would; ETags kept
    /// unless `move_keeps_etags` is off). False when the source is missing or the target taken.
    pub fn move_node(&self, from_rel: &str, to_rel: &str) -> bool {
        let from = self.abs(from_rel);
        let to = self.abs(to_rel);
        {
            let st = self.st.borrow();
            if !st.nodes.contains_key(&from) || st.nodes.contains_key(&to) {
                return false;
            }
        }
        self.mkdirs_abs(parent_of(&to));
        self.move_nodes(&from, &to);
        true
    }

    pub fn bytes(&self, rel: &str) -> Option<Vec<u8>> {
        self.st
            .borrow()
            .nodes
            .get(&self.abs(rel))
            .filter(|n| !n.is_dir)
            .map(|n| n.data.clone())
    }

    pub fn text(&self, rel: &str) -> Option<String> {
        self.bytes(rel)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    pub fn etag(&self, rel: &str) -> String {
        self.st
            .borrow()
            .nodes
            .get(&self.abs(rel))
            .map(|n| n.etag.clone())
            .unwrap_or_default()
    }

    pub fn file_id(&self, rel: &str) -> String {
        self.st
            .borrow()
            .nodes
            .get(&self.abs(rel))
            .map(|n| n.file_id.clone())
            .unwrap_or_default()
    }

    pub fn is_dir(&self, rel: &str) -> bool {
        self.st
            .borrow()
            .nodes
            .get(&self.abs(rel))
            .is_some_and(|n| n.is_dir)
    }

    /// New ETag without a content change (Nextcloud does that sometimes).
    pub fn touch_etag(&self, rel: &str) {
        let etag = self.next_etag();
        if let Some(node) = self.st.borrow_mut().nodes.get_mut(&self.abs(rel)) {
            node.etag = etag;
        }
    }

    /// Give a file this very ETag (servers whose ETags repeat).
    pub fn set_etag(&self, rel: &str, etag: &str) {
        if let Some(node) = self.st.borrow_mut().nodes.get_mut(&self.abs(rel)) {
            node.etag = etag.to_owned();
        }
    }

    /// Files below `folder` (relative to the user root): path → text.
    pub fn files(&self, folder: &str) -> BTreeMap<String, String> {
        let base = format!("{}/", self.abs(folder));
        self.st
            .borrow()
            .nodes
            .iter()
            .filter(|(k, n)| !n.is_dir && k.starts_with(&base))
            .map(|(k, n)| {
                (
                    k[base.len()..].to_owned(),
                    String::from_utf8_lossy(&n.data).into_owned(),
                )
            })
            .collect()
    }

    // --- the protocol

    fn handle(&self, request: &TransportRequest, path: &str) -> TransportResponse {
        if request.header("authorization")
            != basic_auth(&self.options.username, &self.options.password)
        {
            return response(401, b"Unauthorized", &[]);
        }
        if self.options.versions && path.starts_with("/remote.php/dav/versions/") {
            return self.versions_answer(request, path);
        }
        if !path.starts_with(&self.options.root) {
            return status(404);
        }
        match request.method.as_str() {
            "PROPFIND" => self.propfind(request, path),
            "GET" => self.get(path),
            "PUT" => self.put(request, path),
            "DELETE" => self.del(request, path),
            "MKCOL" => self.mkcol(path),
            "MOVE" => self.move_answer(request, path),
            _ => status(405),
        }
    }

    fn propfind(&self, request: &TransportRequest, path: &str) -> TransportResponse {
        let depth = if request.has_header("depth") {
            request.header("depth")
        } else {
            "infinity".to_owned()
        };
        if depth == "infinity" {
            return response(403, b"Depth infinity not allowed", &[]);
        }
        let st = self.st.borrow();
        let Some(found) = st.nodes.get(path) else {
            return status(404);
        };
        let mut items: Vec<(String, Node)> = vec![(path.to_owned(), found.clone())];
        if depth == "1" && found.is_dir {
            for (key, node) in &st.nodes {
                if key != path && parent_of(key) == path {
                    items.push((key.clone(), node.clone()));
                }
            }
        }
        let prefix = &self.options.prefix;
        let p = if prefix.is_empty() {
            String::new()
        } else {
            format!("{prefix}:")
        };
        let ns = if prefix.is_empty() {
            "xmlns=\"DAV:\"".to_owned()
        } else {
            format!("xmlns:{prefix}=\"DAV:\"")
        };
        let mut body = String::new();
        for (key, node) in &items {
            let href_path = format!("{}{}", encode_href(key), if node.is_dir { "/" } else { "" });
            let href = if self.options.full_url_hrefs {
                format!("{}{href_path}", self.options.origin)
            } else {
                href_path
            };
            let modified = http_date(node.mtime);
            let etag = if self.options.no_etags {
                String::new()
            } else {
                format!("<{p}getetag>&quot;{}&quot;</{p}getetag>", node.etag)
            };
            let last_modified = format!("<{p}getlastmodified>{modified}</{p}getlastmodified>");
            let mut missing = String::new();
            let mut file_id = String::new();
            if self.options.file_ids {
                file_id = format!("<oc:fileid>{}</oc:fileid>", node.file_id);
            } else if self.options.file_ids_unknown {
                missing.push_str(&format!(
                    "<{p}propstat><{p}prop><oc:fileid/></{p}prop><{p}status>HTTP/1.1 404 Not Found</{p}status></{p}propstat>"
                ));
            }
            let mut props;
            if node.is_dir {
                props = format!(
                    "{last_modified}<{p}resourcetype><{p}collection/></{p}resourcetype>{etag}"
                );
                missing.push_str(&format!(
                    "<{p}propstat><{p}prop><{p}getcontentlength/></{p}prop><{p}status>HTTP/1.1 404 Not Found</{p}status></{p}propstat>"
                ));
            } else {
                props = format!(
                    "{last_modified}<{p}getcontentlength>{}</{p}getcontentlength><{p}resourcetype/>{etag}",
                    node.data.len()
                );
            }
            props.push_str(&file_id);
            body.push_str(&format!(
                "<{p}response><{p}href>{}</{p}href><{p}propstat><{p}prop>{props}</{p}prop><{p}status>HTTP/1.1 200 OK</{p}status></{p}propstat>{missing}</{p}response>",
                escape_xml(&href)
            ));
        }
        let xml = format!(
            "<?xml version=\"1.0\"?>\n<{p}multistatus {ns} xmlns:s=\"http://sabredav.org/ns\" xmlns:oc=\"http://owncloud.org/ns\">{body}</{p}multistatus>"
        );
        response(
            207,
            xml.as_bytes(),
            &[("content-type", "application/xml; charset=utf-8")],
        )
    }

    fn get(&self, path: &str) -> TransportResponse {
        let st = self.st.borrow();
        let Some(node) = st.nodes.get(path) else {
            return status(404);
        };
        if node.is_dir {
            return status(405);
        }
        let length = node.data.len().to_string();
        let mut headers = vec![("content-length", length.as_str())];
        let etag = quoted(&node.etag);
        if !self.options.no_etags {
            headers.push(("etag", etag.as_str()));
        }
        response(200, &node.data, &headers)
    }

    fn put(&self, request: &TransportRequest, path: &str) -> TransportResponse {
        let (exists, node) = {
            let st = self.st.borrow();
            let node = st.nodes.get(path).cloned();
            let parent_ok = st
                .nodes
                .get(parent_of(path))
                .is_some_and(|parent| parent.is_dir);
            if !parent_ok {
                return response(409, b"Parent missing", &[]);
            }
            (node.is_some(), node)
        };
        if node.as_ref().is_some_and(|n| n.is_dir) {
            return status(405);
        }
        if request.has_header("if-match")
            && node
                .as_ref()
                .is_none_or(|n| unquote(&request.header("if-match")) != n.etag)
        {
            return status(412);
        }
        if request.header("if-none-match") == "*" && exists {
            return status(412);
        }
        let etag = self.next_etag();
        let code = if exists { 204 } else { 201 };
        // Nextcloud keeps the id on overwrite.
        let id = match &node {
            Some(n) => n.file_id.clone(),
            None => self.next_file_id(),
        };
        if let Some(n) = &node {
            self.keep_version(n);
        }
        let now = self.now();
        self.st.borrow_mut().nodes.insert(
            path.to_owned(),
            Node {
                is_dir: false,
                data: request.body.clone(),
                mtime: now,
                etag: etag.clone(),
                file_id: id,
                author: self.options.username.clone(),
            },
        );
        if self.options.put_etag && !self.options.no_etags {
            let q = quoted(&etag);
            return response(code, b"", &[("etag", &q), ("oc-etag", &q)]);
        }
        status(code)
    }

    fn del(&self, request: &TransportRequest, path: &str) -> TransportResponse {
        let node = self.st.borrow().nodes.get(path).cloned();
        let Some(node) = node else {
            return status(404);
        };
        if request.has_header("if-match") && unquote(&request.header("if-match")) != node.etag {
            return status(412);
        }
        let prefix = format!("{path}/");
        self.st
            .borrow_mut()
            .nodes
            .retain(|k, _| !(k == path || k.starts_with(&prefix)));
        status(204)
    }

    fn mkcol(&self, path: &str) -> TransportResponse {
        {
            let st = self.st.borrow();
            if st.nodes.contains_key(path) {
                return response(405, b"Already exists", &[]);
            }
            if !st.nodes.get(parent_of(path)).is_some_and(|n| n.is_dir) {
                return response(409, b"Parent missing", &[]);
            }
        }
        let node = self.dir_node();
        self.st.borrow_mut().nodes.insert(path.to_owned(), node);
        status(201)
    }

    fn move_answer(&self, request: &TransportRequest, path: &str) -> TransportResponse {
        if !self.options.supports_move {
            return response(405, b"MOVE not allowed", &[]);
        }
        let destination = request.header("destination");
        if destination.is_empty() {
            return response(400, b"Destination missing", &[]);
        }
        let target = decode_path(&destination);
        if !target.starts_with(&format!("{}/", self.options.root)) {
            return response(502, b"Destination on another server", &[]);
        }
        {
            let st = self.st.borrow();
            if !st.nodes.contains_key(path) || path == self.options.root {
                return status(404);
            }
            if target == path || target.starts_with(&format!("{path}/")) {
                return response(403, b"Cannot move into itself", &[]);
            }
            if !st.nodes.get(parent_of(&target)).is_some_and(|n| n.is_dir) {
                return response(409, b"Parent missing", &[]);
            }
        }
        let overwrite = request.header("overwrite") != "F";
        let exists = self.st.borrow().nodes.contains_key(&target);
        if exists && !overwrite {
            return response(412, b"Destination exists", &[]);
        }
        if exists {
            let prefix = format!("{target}/");
            self.st
                .borrow_mut()
                .nodes
                .retain(|k, _| !(*k == target || k.starts_with(&prefix)));
        }
        self.move_nodes(path, &target);
        status(if exists { 204 } else { 201 })
    }

    fn versions_answer(&self, request: &TransportRequest, path: &str) -> TransportResponse {
        // /remote.php/dav/versions/<user>/versions/<fileid>[/<version>]
        let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() < 6 || parts[3] != self.options.username || parts[4] != "versions" {
            return status(404);
        }
        let st = self.st.borrow();
        let list = st.versions.get(parts[5]).cloned().unwrap_or_default();
        if !st.nodes.values().any(|n| n.file_id == parts[5]) {
            return status(404);
        }
        if request.method == "GET" && parts.len() == 7 {
            return match list.iter().find(|v| v.id == parts[6]) {
                Some(v) => response(200, &v.data, &[]),
                None => status(404),
            };
        }
        if request.method != "PROPFIND" {
            return status(405);
        }
        let mut body = String::from(
            "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\" xmlns:nc=\"http://nextcloud.org/ns\">",
        );
        body.push_str(&format!(
            "<d:response><d:href>{path}/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
        ));
        for v in &list {
            body.push_str(&format!(
                "<d:response><d:href>{path}/{}</d:href><d:propstat><d:prop><d:resourcetype/><d:getlastmodified>{}</d:getlastmodified><d:getcontentlength>{}</d:getcontentlength><nc:version-author>{}</nc:version-author></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>",
                v.id,
                http_date(v.mtime),
                v.data.len(),
                v.author
            ));
        }
        body.push_str("</d:multistatus>");
        response(207, body.as_bytes(), &[])
    }
}

impl HttpTransport for FakeWebDavServer {
    fn streams(&self) -> bool {
        self.options.streams
    }

    fn send(&self, mut request: TransportRequest, done: Callback<TransportResponse>) {
        if let Some(mut reader) = request.body_reader.take() {
            assert!(
                self.options.streams,
                "A body reader for a transport that does not stream"
            );
            // Read in pieces as a network transport sends it (the server keeps all, as servers
            // do); a reader that fails ends the request before the server saw it.
            let mut body = Vec::new();
            let mut piece = vec![0u8; self.options.stream_piece];
            loop {
                match std::io::Read::read(&mut reader.reader, &mut piece) {
                    Ok(0) => break,
                    Ok(n) => body.extend_from_slice(&piece[..n]),
                    Err(e) => {
                        let failed = TransportResponse {
                            network_error: e.to_string(),
                            ..TransportResponse::default()
                        };
                        (self.post)(Box::new(move || done(failed)));
                        return;
                    }
                }
            }
            request.body = body;
        } else {
            let mut st = self.st.borrow_mut();
            st.largest_payload = st.largest_payload.max(request.body.len());
        }
        let path = decode_path(&request.url);
        self.st.borrow_mut().log.push(LoggedRequest {
            method: request.method.clone(),
            path: path.clone(),
            headers: request.headers.clone(),
        });
        let hooks: Vec<Hook> = self.hooks.borrow().clone(); // hooks may add hooks
        let mut answer = None;
        for hook in &hooks {
            answer = hook(&request, &path);
            if answer.is_some() {
                break;
            }
        }
        let answer = answer.unwrap_or_else(|| self.handle(&request, &path));
        let method = request.method.clone();
        let stalled = answer.status == -1;
        let virtual_ms = self
            .st
            .borrow()
            .virtual_ms
            .get(&method)
            .copied()
            .unwrap_or(0);
        let timed_out =
            request.timeout_ms > 0 && (stalled || virtual_ms > i64::from(request.timeout_ms));
        if stalled && !timed_out {
            return; // never answers
        }
        let (turns, stream_out, drop_after) = {
            {
                let mut counts = self.counts.borrow_mut();
                let count = counts.in_flight.entry(method.clone()).or_insert(0);
                *count += 1;
                let count = *count;
                let peak = counts.peak.entry(method.clone()).or_insert(0);
                *peak = (*peak).max(count);
            }
            let mut st = self.st.borrow_mut();
            let stream_out = self.options.streams
                && request.body_sink.is_some()
                && (200..300).contains(&answer.status);
            let drop_after = if stream_out
                && st
                    .drop_suffix
                    .as_ref()
                    .is_some_and(|suffix| path.ends_with(suffix.as_str()))
            {
                st.drop_after
            } else {
                -1
            };
            if !stream_out {
                st.largest_payload = st.largest_payload.max(answer.body.len());
            }
            (
                st.latency.get(&method).copied().unwrap_or(0),
                stream_out,
                drop_after,
            )
        };
        let sink = request.body_sink.take();
        let piece = self.options.stream_piece;
        let timeout_response = TransportResponse {
            timed_out: true,
            network_error: timeout_text(&request.method, &request.url, request.timeout_ms),
            ..TransportResponse::default()
        };
        let post = Rc::clone(&self.post);
        schedule(
            post,
            turns,
            Delivery {
                method,
                answer,
                timed_out,
                timeout_response,
                stream_out,
                drop_after,
                sink,
                piece,
                counts: Rc::clone(&self.counts),
                done: Some(done),
            },
        );
    }
}

struct Delivery {
    method: String,
    answer: TransportResponse,
    timed_out: bool,
    timeout_response: TransportResponse,
    stream_out: bool,
    drop_after: i64,
    sink: Option<brulion_sync::http::PieceFn>,
    piece: usize,
    counts: Rc<RefCell<Counts>>,
    done: Option<Callback<TransportResponse>>,
}

fn schedule(post: Post, turns: u32, delivery: Delivery) {
    let again = Rc::clone(&post);
    post(Box::new(move || {
        if turns > 0 {
            schedule(again, turns - 1, delivery);
            return;
        }
        delivery.run();
    }));
}

impl Delivery {
    fn run(mut self) {
        if let Some(count) = self.counts.borrow_mut().in_flight.get_mut(&self.method) {
            *count -= 1;
        }
        let done = self.done.take().expect("delivered once");
        if self.timed_out {
            done(self.timeout_response);
            return;
        }
        if self.stream_out {
            let body = std::mem::take(&mut self.answer.body);
            let end = if self.drop_after >= 0 {
                (self.drop_after as usize).min(body.len())
            } else {
                body.len()
            };
            let sink = self.sink.as_ref().expect("a sink");
            let mut at = 0;
            while at < end {
                let stop = (at + self.piece).min(end);
                if !sink(&body[at..stop]) {
                    done(TransportResponse {
                        network_error: "Operation canceled".to_owned(),
                        ..TransportResponse::default()
                    });
                    return;
                }
                at = stop;
            }
            if end < body.len() {
                done(TransportResponse {
                    network_error: "Connection closed".to_owned(),
                    ..TransportResponse::default()
                });
                return;
            }
        }
        done(self.answer);
    }
}
