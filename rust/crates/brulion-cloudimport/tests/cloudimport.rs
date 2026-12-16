//! Port of `tests/core/cloudimport/tst_cloudimport.cpp` (all 8 test functions and every `_data()`
//! row) plus unit tests of `ApiClient`, host checks, `Retry-After` dates, redaction, budgets,
//! paging guards and error paths over an in-memory fake HTTP transport and virtual clock/timer
//! loop (no network, no real sleeps).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use brulion_cloudimport::{
    AirtableBase, AirtableDownload, AirtableTable, ApiClient, ApiLimits, ApiRequest, CloudHost,
    Download, FileBudget, OneNoteDownload, OneNoteNotebook, TodoistDownload, UrlFilesDownload,
    attachment_input_path, is_https_domain, is_https_host, retry_delay_seconds,
};
use brulion_io::files::FileEntry;
use brulion_log::redact;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::{Url, UrlQuery};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::{Callback, Task};

#[derive(Clone)]
struct Answer {
    status: i32,
    body: Vec<u8>,
    headers: Vec<(String, String)>,
    timed_out: bool,
    too_large: bool,
}

impl Answer {
    fn status(status: i32, body: &[u8]) -> Self {
        Self {
            status,
            body: body.to_vec(),
            headers: Vec::new(),
            timed_out: false,
            too_large: false,
        }
    }

    fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }
}

struct RecordedRequest {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl RecordedRequest {
    fn parsed_url(&self) -> Url {
        Url::new(&self.url)
    }

    fn authorization(&self) -> String {
        self.headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("Authorization"))
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    }
}

struct ScheduledTask {
    due_ms: i64,
    seq: usize,
    task: Task,
}

struct FakeInner {
    answers: HashMap<String, VecDeque<Answer>>,
    requests: Vec<RecordedRequest>,
    tasks: Vec<ScheduledTask>,
    delays: Vec<u64>,
    now_ms: i64,
    seq: usize,
}

#[derive(Clone)]
struct FakeServer {
    inner: Rc<RefCell<FakeInner>>,
}

impl FakeServer {
    fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(FakeInner {
                answers: HashMap::new(),
                requests: Vec::new(),
                tasks: Vec::new(),
                delays: Vec::new(),
                now_ms: 1_792_567_650_000,
                seq: 0,
            })),
        }
    }

    fn host(&self) -> CloudHost {
        let post_inner = self.inner.clone();
        let clock_inner = self.inner.clone();
        CloudHost {
            transport: Rc::new(self.clone()),
            post_after: Rc::new(move |delay_ms, task| {
                let mut st = post_inner.borrow_mut();
                st.delays.push(delay_ms);
                let seq = st.seq;
                st.seq += 1;
                let due_ms = st.now_ms.saturating_add(delay_ms as i64);
                st.tasks.push(ScheduledTask { due_ms, seq, task });
            }),
            now_ms: Rc::new(move || clock_inner.borrow().now_ms),
        }
    }

    fn set_now_ms(&self, now_ms: i64) {
        self.inner.borrow_mut().now_ms = now_ms;
    }

    fn push(&self, key: &str, answer: Answer) {
        self.inner
            .borrow_mut()
            .answers
            .entry(key.to_owned())
            .or_default()
            .push_back(answer);
    }

    fn prepend(&self, key: &str, answer: Answer) {
        self.inner
            .borrow_mut()
            .answers
            .entry(key.to_owned())
            .or_default()
            .push_front(answer);
    }

    fn json(&self, key: &str, body: &str, status: i32) {
        assert!(
            parse(body.as_bytes()).is_ok(),
            "test fixture JSON must parse: {body}"
        );
        self.push(key, Answer::status(status, body.as_bytes()));
    }

    fn json_obj(&self, key: &str, obj: &Object, status: i32) {
        let bytes = to_json(&Value::Object(obj.clone()), JsonFormat::Compact).into_bytes();
        self.push(key, Answer::status(status, &bytes));
    }

    fn bytes(&self, key: &str, data: &[u8], content_type: &str) {
        self.push(
            key,
            Answer::status(200, data).with_header("content-type", content_type),
        );
    }

    fn drain(&self) {
        for _ in 0..10_000 {
            let next = {
                let mut st = self.inner.borrow_mut();
                let best = st
                    .tasks
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, item)| (item.due_ms, item.seq))
                    .map(|(i, _)| i);
                let Some(idx) = best else {
                    return;
                };
                let item = st.tasks.swap_remove(idx);
                if item.due_ms > st.now_ms {
                    st.now_ms = item.due_ms;
                }
                item.task
            };
            next();
        }
        panic!("FakeServer::drain did not settle within 10000 steps");
    }

    fn requests(&self) -> std::cell::Ref<'_, [RecordedRequest]> {
        std::cell::Ref::map(self.inner.borrow(), |st| st.requests.as_slice())
    }

    fn clear_requests(&self) {
        self.inner.borrow_mut().requests.clear();
    }

    fn delays(&self) -> Vec<u64> {
        self.inner.borrow().delays.clone()
    }
}

impl HttpTransport for FakeServer {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let key = request
            .url
            .strip_prefix("https://")
            .or_else(|| request.url.strip_prefix("http://"))
            .unwrap_or(&request.url)
            .to_owned();
        let mut st = self.inner.borrow_mut();
        st.requests.push(RecordedRequest {
            method: request.method,
            url: request.url,
            headers: request.headers,
            body: request.body,
        });
        let response = match st.answers.get_mut(&key) {
            Some(queue) if !queue.is_empty() => {
                let answer = if queue.len() > 1 {
                    queue.pop_front().expect("non-empty")
                } else {
                    queue.front().expect("non-empty").clone()
                };
                let mut r = TransportResponse {
                    status: answer.status,
                    body: answer.body,
                    timed_out: answer.timed_out,
                    too_large: answer.too_large,
                    ..TransportResponse::default()
                };
                for (name, value) in answer.headers {
                    r.headers.insert(name.to_ascii_lowercase(), value);
                }
                r
            }
            _ => TransportResponse::with_status(404, br#"{"error":{"code":"itemNotFound"}}"#),
        };
        let seq = st.seq;
        st.seq += 1;
        let due_ms = st.now_ms;
        st.tasks.push(ScheduledTask {
            due_ms,
            seq,
            task: Box::new(move || done(response)),
        });
    }
}

#[derive(Default)]
struct Outcome {
    finished: Option<(Vec<FileEntry>, Vec<String>)>,
    failed: Option<(String, String)>,
    progress: Vec<(usize, usize, String)>,
}

fn attach(download: &Download) -> Rc<RefCell<Outcome>> {
    let out = Rc::new(RefCell::new(Outcome::default()));
    {
        let o = out.clone();
        download.on_progress(move |done, total, what| {
            o.borrow_mut().progress.push((done, total, what.to_owned()));
        });
    }
    {
        let o = out.clone();
        download.on_finished(move |files, warnings| {
            let mut st = o.borrow_mut();
            assert!(st.finished.is_none(), "finished emitted more than once");
            assert!(st.failed.is_none(), "finished emitted after failed");
            st.finished = Some((files.to_vec(), warnings.to_vec()));
        });
    }
    {
        let o = out.clone();
        download.on_failed(move |code, message| {
            let mut st = o.borrow_mut();
            assert!(st.failed.is_none(), "failed emitted more than once");
            assert!(st.finished.is_none(), "failed emitted after finished");
            st.failed = Some((code.to_owned(), message.to_owned()));
        });
    }
    out
}

fn file_by_path<'a>(files: &'a [FileEntry], path: &str) -> &'a FileEntry {
    files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("missing file {path:?} in {:?}", file_paths(files)))
}

fn file_paths(files: &[FileEntry]) -> Vec<&str> {
    files.iter().map(|f| f.path.as_str()).collect()
}

fn parse_json_obj(bytes: &[u8]) -> Object {
    match parse(bytes).expect("valid JSON") {
        Value::Object(o) => o,
        other => panic!("expected JSON object, got {other:?}"),
    }
}

const GRAPH: &str = "graph.microsoft.com/v1.0";

fn onenote_page_json(id: &str, title: &str, level: i32, order: i32) -> Value {
    let mut client_url = Object::new();
    client_url.insert(
        "href",
        format!(
            "onenote:https://x/Spotkania.one#{title}&section-id={{a}}&page-id={{{id}0000-1111-2222-3333-444444444444}}&end"
        ),
    );
    let mut links = Object::new();
    links.insert("oneNoteClientUrl", client_url);
    let mut p = Object::new();
    p.insert("id", id);
    p.insert("title", title);
    p.insert("level", level);
    p.insert("order", order);
    p.insert("createdDateTime", "2026-11-02T08:15:00Z");
    p.insert("lastModifiedDateTime", "2026-11-03T08:15:00Z");
    p.insert("links", links);
    Value::Object(p)
}

fn add_onenote(s: &FakeServer) {
    s.json(
        &format!("{GRAPH}/me/onenote/notebooks?%24select=id,displayName&%24orderby=displayName"),
        r#"{"value":[{"id":"nb1","displayName":"Praca"},{"id":"nb2","displayName":"Dom"}]}"#,
        200,
    );
    s.json(
        &format!("{GRAPH}/me/onenote/notebooks/nb1/sections?%24select=id,displayName"),
        r#"{"value":[{"id":"s1","displayName":"Spotkania"}]}"#,
        200,
    );
    s.json(
        &format!("{GRAPH}/me/onenote/notebooks/nb1/sectionGroups?%24select=id,displayName"),
        r#"{"value":[{"id":"g1","displayName":"Projekty"}]}"#,
        200,
    );
    s.json(
        &format!("{GRAPH}/me/onenote/sectionGroups/g1/sections?%24select=id,displayName"),
        r#"{"value":[{"id":"s2","displayName":"Żagle"}]}"#,
        200,
    );
    s.json(
        &format!("{GRAPH}/me/onenote/sectionGroups/g1/sectionGroups?%24select=id,displayName"),
        r#"{"value":[]}"#,
        200,
    );
    s.json(
        &format!("{GRAPH}/me/onenote/notebooks/nb2/sections?%24select=id,displayName"),
        r#"{"value":[]}"#,
        200,
    );
    s.json(
        &format!("{GRAPH}/me/onenote/notebooks/nb2/sectionGroups?%24select=id,displayName"),
        r#"{"value":[]}"#,
        200,
    );

    let pages_query = "/pages?%24select=id,title,createdDateTime,lastModifiedDateTime,level,order,links&pagelevel=true&%24top=100";
    let mut s1_page1 = Object::new();
    s1_page1.insert("value", vec![onenote_page_json("aaaa", "Zarząd", 0, 0)]);
    s1_page1.insert(
        "@odata.nextLink",
        "https://graph.microsoft.com/v1.0/me/onenote/sections/s1/pages?skip=1",
    );
    s.json_obj(
        &format!("{GRAPH}/me/onenote/sections/s1{pages_query}"),
        &s1_page1,
        200,
    );

    let mut s1_page2 = Object::new();
    s1_page2.insert("value", vec![onenote_page_json("bbbb", "Notatki ąę", 1, 1)]);
    s.json_obj(
        &format!("{GRAPH}/me/onenote/sections/s1/pages?skip=1"),
        &s1_page2,
        200,
    );

    let mut s2_pages = Object::new();
    s2_pages.insert("value", vec![onenote_page_json("cccc", "Regaty", 0, 0)]);
    s.json_obj(
        &format!("{GRAPH}/me/onenote/sections/s2{pages_query}"),
        &s2_pages,
        200,
    );

    let res = "https://graph.microsoft.com/v1.0/users('u')/onenote/resources/";
    let html_aaaa = format!(
        r#"<html><body><div><p data-tag="to-do">Budżet</p><p>Zob. <a href="onenote:https://x/Spotkania.one#Notatki&amp;page-id={{bbbb0000-1111-2222-3333-444444444444}}&amp;end">notatki</a></p><img src="{res}r1/$value" data-src-type="image/png" data-fullres-src="{res}r2/$value" data-fullres-src-type="image/png" alt="OCR" /><object data-attachment="Umowa.pdf" type="application/pdf" data="{res}r3/$value" /><img src="https://evil.example.com/x.png" /></div></body></html>"#
    );
    s.bytes(
        &format!("{GRAPH}/me/onenote/pages/aaaa/content"),
        html_aaaa.as_bytes(),
        "text/html",
    );
    s.bytes(
        &format!("{GRAPH}/me/onenote/pages/bbbb/content"),
        "<html><body><p>Ważne</p></body></html>".as_bytes(),
        "text/html",
    );
    s.bytes(
        &format!("{GRAPH}/me/onenote/pages/cccc/content"),
        "<html><body><p>Start o 10</p></body></html>".as_bytes(),
        "text/html",
    );
    s.bytes(
        "graph.microsoft.com/v1.0/users('u')/onenote/resources/r2/$value",
        b"PNG-FULL",
        "image/png",
    );
    s.bytes(
        "graph.microsoft.com/v1.0/users('u')/onenote/resources/r3/$value",
        b"%PDF",
        "application/pdf",
    );
}

// ---- tst_cloudimport.cpp: the 8 C++ test functions ---------------------------------------------

#[test]
fn onenote() {
    let s = FakeServer::new();
    add_onenote(&s);
    let d = OneNoteDownload::new(s.host());
    d.client().set_time_unit_ms(1);

    let listed = Rc::new(RefCell::new(Vec::<OneNoteNotebook>::new()));
    {
        let l = listed.clone();
        d.on_notebooks_listed(move |nbs| *l.borrow_mut() = nbs.to_vec());
    }
    d.list_notebooks("tok-123");
    s.drain();
    assert_eq!(
        *listed.borrow(),
        vec![
            OneNoteNotebook {
                id: "nb1".to_owned(),
                name: "Praca".to_owned(),
            },
            OneNoteNotebook {
                id: "nb2".to_owned(),
                name: "Dom".to_owned(),
            },
        ]
    );
    assert!(!d.active());

    let out = attach(&d);
    d.start("tok-123", &["nb1".to_owned()]);
    s.drain();

    let (files, warnings) = out
        .borrow()
        .finished
        .clone()
        .expect("OneNote download should finish");
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    assert!(!files.is_empty());

    // Only Graph was asked, always with the token; the other host's picture was not fetched.
    for req in s.requests().iter() {
        assert_eq!(req.parsed_url().host(), "graph.microsoft.com");
        assert_eq!(req.authorization(), "Bearer tok-123");
    }
    // The small picture is not downloaded when there is a full-resolution one.
    assert!(
        s.requests()
            .iter()
            .all(|r| !r.parsed_url().path_decoded().contains("/r1/"))
    );

    // Manifest first, then the 3 pages and 2 resources.
    assert_eq!(files[0].path, "OneNote/onenote.json");
    let manifest = parse_json_obj(&files[0].data);
    assert_eq!(manifest.value("brulion").to_qstring(), "onenote-export");
    assert_eq!(manifest.value("version").to_int(), 1);

    let notebooks = manifest
        .value("notebooks")
        .as_array()
        .expect("notebooks array");
    assert_eq!(notebooks.len(), 1);
    let nb1 = notebooks[0].as_object().expect("nb1 object");
    assert_eq!(nb1.value("id").to_qstring(), "nb1");
    assert_eq!(nb1.value("name").to_qstring(), "Praca");

    let sections = nb1.value("sections").as_array().expect("sections");
    assert_eq!(sections.len(), 1);
    let s1 = sections[0].as_object().expect("s1");
    assert_eq!(s1.value("name").to_qstring(), "Spotkania");
    let s1_pages = s1.value("pages").as_array().expect("s1 pages");
    assert_eq!(s1_pages.len(), 2);
    let p0 = s1_pages[0].as_object().expect("p0");
    assert_eq!(p0.value("title").to_qstring(), "Zarząd");
    assert_eq!(p0.value("level").to_int(), 0);
    assert_eq!(p0.value("order").to_int(), 0);
    assert_eq!(p0.value("file").to_qstring(), "pages/0.html");
    assert_eq!(
        p0.value("guid").to_qstring(),
        "aaaa0000-1111-2222-3333-444444444444"
    );
    let p1 = s1_pages[1].as_object().expect("p1");
    assert_eq!(p1.value("title").to_qstring(), "Notatki ąę");
    assert_eq!(p1.value("level").to_int(), 1);
    assert_eq!(p1.value("order").to_int(), 1);
    assert_eq!(p1.value("file").to_qstring(), "pages/1.html");
    assert_eq!(
        p1.value("guid").to_qstring(),
        "bbbb0000-1111-2222-3333-444444444444"
    );

    let groups = nb1.value("groups").as_array().expect("groups");
    assert_eq!(groups.len(), 1);
    let g1 = groups[0].as_object().expect("g1");
    assert_eq!(g1.value("name").to_qstring(), "Projekty");
    let g1_sections = g1.value("sections").as_array().expect("g1 sections");
    assert_eq!(g1_sections.len(), 1);
    let s2 = g1_sections[0].as_object().expect("s2");
    assert_eq!(s2.value("name").to_qstring(), "Żagle");
    let s2_pages = s2.value("pages").as_array().expect("s2 pages");
    assert_eq!(s2_pages.len(), 1);
    let p2 = s2_pages[0].as_object().expect("p2");
    assert_eq!(p2.value("title").to_qstring(), "Regaty");
    assert_eq!(p2.value("file").to_qstring(), "pages/2.html");

    let resources = manifest.value("resources").as_object().expect("resources");
    let r2_url = "https://graph.microsoft.com/v1.0/users('u')/onenote/resources/r2/$value";
    let r3_url = "https://graph.microsoft.com/v1.0/users('u')/onenote/resources/r3/$value";
    assert_eq!(resources.len(), 2);
    let r2 = resources.value(r2_url).as_object().expect("r2");
    assert_eq!(r2.value("type").to_qstring(), "image/png");
    assert_eq!(r2.value("file").to_qstring(), "resources/1.png");
    let r3 = resources.value(r3_url).as_object().expect("r3");
    assert_eq!(r3.value("type").to_qstring(), "application/pdf");
    assert_eq!(r3.value("name").to_qstring(), "Umowa.pdf");
    assert_eq!(r3.value("file").to_qstring(), "resources/2.pdf");

    assert_eq!(
        file_by_path(&files, "OneNote/resources/1.png").data,
        b"PNG-FULL"
    );
    assert_eq!(
        file_by_path(&files, "OneNote/resources/2.pdf").data,
        b"%PDF"
    );
    assert!(
        std::str::from_utf8(&file_by_path(&files, "OneNote/pages/0.html").data)
            .unwrap()
            .contains("Budżet")
    );
    assert!(
        std::str::from_utf8(&file_by_path(&files, "OneNote/pages/1.html").data)
            .unwrap()
            .contains("Ważne")
    );
    assert!(
        std::str::from_utf8(&file_by_path(&files, "OneNote/pages/2.html").data)
            .unwrap()
            .contains("Start o 10")
    );
    assert_eq!(
        out.borrow().progress,
        vec![
            (0, 1, "Praca".to_owned()),
            (0, 3, "Zarząd".to_owned()),
            (1, 3, "Notatki ąę".to_owned()),
            (2, 3, "Regaty".to_owned()),
        ]
    );
}

#[test]
fn onenote_failures() {
    let rows = [
        (401, "unauthorized"),
        (403, "forbidden"),
        (500, "server"),
        (429, "throttled"),
    ];
    for (status, expected_code) in rows {
        let s = FakeServer::new();
        s.json(
            &format!(
                "{GRAPH}/me/onenote/notebooks?%24select=id,displayName&%24orderby=displayName"
            ),
            r#"{"error":{"code":"x"}}"#,
            status,
        );
        let d = OneNoteDownload::new(s.host());
        d.client().set_time_unit_ms(1);
        let out = attach(&d);
        d.start("secret-token-onenote-fail", &[]);
        s.drain();
        assert!(out.borrow().finished.is_none());
        let (code, message) = out
            .borrow()
            .failed
            .clone()
            .expect("expected failure for status");
        assert_eq!(code, expected_code, "status {status}");
        assert!(!message.contains("secret-token-onenote-fail"));
    }
}

#[test]
fn retry_after() {
    let s = FakeServer::new();
    add_onenote(&s);
    let key =
        format!("{GRAPH}/me/onenote/notebooks?%24select=id,displayName&%24orderby=displayName");
    s.prepend(
        &key,
        Answer::status(429, b"{}").with_header("retry-after", "2"),
    );

    let d = OneNoteDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start("t", &["nb2".to_owned()]);
    s.drain();

    assert!(out.borrow().failed.is_none());
    // nb2 ("Dom") has no sections: the download ends with only the manifest.
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert!(warnings.is_empty());
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "OneNote/onenote.json");
    let notebook_reqs = s
        .requests()
        .iter()
        .filter(|r| r.parsed_url().path_decoded().ends_with("/notebooks"))
        .count();
    assert_eq!(notebook_reqs, 2);
    assert_eq!(s.delays(), vec![2]);
}

#[test]
fn cancel() {
    let s = FakeServer::new();
    add_onenote(&s);
    let d = OneNoteDownload::new(s.host());
    let out = attach(&d);
    d.start("cancel-probe-token-8821", &[]);
    assert!(d.active());
    assert_eq!(redact("leaked cancel-probe-token-8821"), "leaked ***");
    d.cancel();
    assert!(!d.active());
    assert_eq!(
        redact("leaked cancel-probe-token-8821"),
        "leaked cancel-probe-token-8821"
    );
    s.drain();
    assert!(out.borrow().finished.is_none());
    assert!(out.borrow().failed.is_none());
}

#[test]
fn todoist() {
    let s = FakeServer::new();
    let sync = r#"{
        "sync_token": "tok",
        "full_sync": true,
        "user": {"email": "jan@example.com"},
        "projects": [{"id": "p1", "name": "Zakupy"}],
        "items": [{"id": "i1", "project_id": "p1", "content": "Mleko", "priority": 3}],
        "notes": [
            {
                "id": "n1",
                "item_id": "i1",
                "content": "lista",
                "file_attachment": {
                    "file_name": "lista.txt",
                    "file_url": "https://files.todoist.com/a/lista.txt"
                }
            },
            {
                "id": "n2",
                "item_id": "i1",
                "content": "obce",
                "file_attachment": {
                    "file_name": "x.png",
                    "file_url": "https://dropbox.example.com/x.png"
                }
            }
        ]
    }"#;
    s.json("api.todoist.com/api/v1/sync", sync, 200);
    s.bytes(
        "files.todoist.com/a/lista.txt",
        b"mleko\nchleb",
        "application/octet-stream",
    );

    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start(" 0123abc ");
    s.drain();

    assert!(out.borrow().failed.is_none());
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert_eq!(files.len(), 2);

    {
        let reqs = s.requests();
        assert_eq!(reqs[0].method, "POST");
        let body = std::str::from_utf8(&reqs[0].body).expect("utf-8 form");
        let form = UrlQuery::from_query(body);
        assert_eq!(form.query_item_value("sync_token"), "*");
        assert_eq!(
            form.query_item_value_decoded("resource_types"),
            r#"["projects","items","sections","labels","notes","project_notes","reminders","user"]"#
        );
        assert_eq!(reqs[0].authorization(), "Bearer 0123abc");
        assert!(
            reqs.iter()
                .all(|r| !r.parsed_url().host().contains("dropbox"))
        );
    }

    assert_eq!(files[0].path, "todoist.json");
    let json_text = std::str::from_utf8(&files[0].data).expect("utf-8 json");
    assert!(!json_text.contains("jan@example.com"));
    let exported = parse_json_obj(&files[0].data);
    assert_eq!(exported.value("brulion").to_qstring(), "todoist-export");
    assert!(exported.value("user").is_undefined());
    assert!(exported.value("sync_token").is_undefined());

    let want_path = attachment_input_path("https://files.todoist.com/a/lista.txt", "lista.txt");
    assert_eq!(want_path, "_attachments/d4147e8ae136c104/lista.txt");
    assert_eq!(file_by_path(&files, &want_path).data, b"mleko\nchleb");
    assert!(warnings.join("\n").contains("outside Todoist"));
}

#[test]
fn todoist_bad_token() {
    let s = FakeServer::new();
    s.push(
        "api.todoist.com/api/v1/sync",
        Answer::status(401, b"Unauthorized"),
    );
    let d = TodoistDownload::new(s.host());
    let out = attach(&d);
    d.start("bad");
    s.drain();
    assert!(out.borrow().finished.is_none());
    let (code, _) = out.borrow().failed.clone().expect("expected 401 failure");
    assert_eq!(code, "unauthorized");
}

const TODOIST_ARCHIVED: &str = "api.todoist.com/api/v1/projects/archived?limit=200";
/// The two windows of the completed tasks for an account that joined on 2026-06-01 10:00 UTC,
/// at the fake clock's 2026-10-21T07:27:30Z (12 weeks each, newest first, `until` exclusive).
const TODOIST_DONE_NEW: &str = "api.todoist.com/api/v1/tasks/completed/by_completion_date?since=2026-07-29T07:27:31Z&until=2026-10-21T07:27:31Z&limit=200";
const TODOIST_DONE_OLD: &str = "api.todoist.com/api/v1/tasks/completed/by_completion_date?since=2026-06-01T10:00:00Z&until=2026-07-29T07:27:31Z&limit=200";

fn todoist_sync_joined(s: &FakeServer, items: &str) {
    s.json(
        "api.todoist.com/api/v1/sync",
        &format!(
            r#"{{
                "sync_token": "tok",
                "user": {{"email": "jan@example.com", "joined_at": "2026-06-01T10:00:00.000000Z"}},
                "projects": [{{"id": "p1", "name": "Zakupy"}}],
                "items": {items}
            }}"#
        ),
        200,
    );
}

fn exported_items(files: &[FileEntry]) -> Vec<Object> {
    let exported = parse_json_obj(&file_by_path(files, "todoist.json").data);
    exported
        .value("items")
        .as_array()
        .expect("items")
        .iter()
        .map(|v| v.as_object().cloned().expect("item object"))
        .collect()
}

#[test]
fn todoist_completed_tasks_paged_archived_projects_and_polish_text() {
    let s = FakeServer::new();
    todoist_sync_joined(
        &s,
        r#"[{"id": "a1", "project_id": "p1", "content": "Podlać kwiaty", "checked": false}]"#,
    );
    s.json(
        TODOIST_ARCHIVED,
        r#"{"results": [{"id": "p9", "name": "Remont łazienki", "is_archived": true}, {"id": "p1", "name": "Zakupy"}], "next_cursor": "arch.2"}"#,
        200,
    );
    s.json(
        &format!("{TODOIST_ARCHIVED}&cursor=arch.2"),
        r#"{"results": [{"id": "p8", "name": "Stary ogród"}], "next_cursor": null}"#,
        200,
    );
    s.json(
        TODOIST_DONE_NEW,
        r#"{"items": [
            {"id": "c1", "project_id": "p1", "content": "Kupić źdźbła i żółć — ąćęłńóśźż", "completed_at": "2026-10-20T08:15:00.000000Z"},
            {"id": "a1", "project_id": "p1", "content": "Podlać kwiaty", "completed_at": "2026-10-19T07:00:00Z"}
        ], "next_cursor": "done.2"}"#,
        200,
    );
    s.json(
        &format!("{TODOIST_DONE_NEW}&cursor=done.2"),
        r#"{"items": [{"id": "c2", "project_id": "p9", "parent_id": null, "content": "Położyć płytki", "completed_at": "2026-08-02T18:45:00Z"}]}"#,
        200,
    );
    s.json(
        TODOIST_DONE_OLD,
        r#"{"items": [{"id": "c3", "project_id": "p8", "content": "Ściąć gałęzie", "completed_at": "2026-06-03T09:00:00Z", "checked": false}], "next_cursor": null}"#,
        200,
    );

    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start("tok-123");
    s.drain();

    assert!(out.borrow().failed.is_none());
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(file_paths(&files), ["todoist.json"]);

    // Requests: sync, two pages of archived projects, two pages of the new window, the old one;
    // the token on every one.
    {
        let reqs = s.requests();
        let urls: Vec<String> = reqs.iter().map(|r| r.url.clone()).collect();
        assert_eq!(
            urls,
            [
                "https://api.todoist.com/api/v1/sync".to_owned(),
                format!("https://{TODOIST_ARCHIVED}"),
                format!("https://{TODOIST_ARCHIVED}&cursor=arch.2"),
                format!("https://{TODOIST_DONE_NEW}"),
                format!("https://{TODOIST_DONE_NEW}&cursor=done.2"),
                format!("https://{TODOIST_DONE_OLD}"),
            ]
        );
        assert!(reqs.iter().all(|r| r.authorization() == "Bearer tok-123"));
    }

    let json_text = std::str::from_utf8(&files[0].data).expect("utf-8 json");
    assert!(!json_text.contains("jan@example.com"));
    assert!(!json_text.contains("joined_at"));
    let exported = parse_json_obj(&files[0].data);
    assert_eq!(exported.value("brulion").to_qstring(), "todoist-export");
    let project_names: Vec<String> = exported
        .value("projects")
        .as_array()
        .expect("projects")
        .iter()
        .map(|p| p.get("name").to_qstring())
        .collect();
    assert_eq!(project_names, ["Zakupy", "Remont łazienki", "Stary ogród"]);

    let items = exported_items(&files);
    let summary: Vec<(String, bool, String)> = items
        .iter()
        .map(|i| {
            (
                i.value("content").to_qstring(),
                i.value("checked").to_bool(),
                i.value("completed_at").to_qstring(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("Podlać kwiaty".to_owned(), false, String::new()),
            (
                "Kupić źdźbła i żółć — ąćęłńóśźż".to_owned(),
                true,
                "2026-10-20T08:15:00.000000Z".to_owned()
            ),
            (
                "Położyć płytki".to_owned(),
                true,
                "2026-08-02T18:45:00Z".to_owned()
            ),
            (
                "Ściąć gałęzie".to_owned(),
                true,
                "2026-06-03T09:00:00Z".to_owned()
            ),
        ]
    );
    // The progress names the windows.
    let progress = out.borrow().progress.clone();
    assert_eq!(progress[0], (0, 1, "Todoist".to_owned()));
    assert!(
        progress.iter().any(|(done, total, what)| *done == 1
            && *total == 2
            && what.contains("completed tasks"))
    );
}

#[test]
fn todoist_completed_endpoint_failures_are_warnings() {
    // The first window fails (HTTP 500), the archived projects are forbidden: the active tasks
    // are imported all the same.
    let s = FakeServer::new();
    todoist_sync_joined(
        &s,
        r#"[{"id": "a1", "project_id": "p1", "content": "Żurek"}]"#,
    );
    s.push(TODOIST_ARCHIVED, Answer::status(403, b"Forbidden"));
    s.push(TODOIST_DONE_NEW, Answer::status(500, b"boom"));
    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start("tok");
    s.drain();
    assert!(out.borrow().failed.is_none());
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    let items = exported_items(&files);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].value("content").to_qstring(), "Żurek");
    let all = warnings.join("\n");
    assert!(
        all.contains("archived projects could not be downloaded"),
        "{all}"
    );
    assert!(
        all.contains("completed tasks could not be downloaded: only the active tasks"),
        "{all}"
    );
    assert!(
        !s.requests()
            .iter()
            .any(|r| r.url.contains("since=2026-06-01")),
        "no window after a failure"
    );

    // The second window answers what is no JSON: the first window's tasks stay.
    let s = FakeServer::new();
    todoist_sync_joined(&s, "[]");
    s.json(TODOIST_ARCHIVED, r#"{"results": []}"#, 200);
    s.json(
        TODOIST_DONE_NEW,
        r#"{"items": [{"id": "c1", "project_id": "p1", "content": "Zapłacić rachunki", "completed_at": "2026-09-01T12:00:00Z"}]}"#,
        200,
    );
    s.push(
        TODOIST_DONE_OLD,
        Answer::status(200, b"<html>nie JSON</html>"),
    );
    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start("tok");
    s.drain();
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    let items = exported_items(&files);
    assert_eq!(items.len(), 1);
    assert!(items[0].value("checked").to_bool());
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("older completed tasks could not be downloaded"));

    // A token the completed endpoint refuses (401) is no failure of the whole import either.
    let s = FakeServer::new();
    todoist_sync_joined(
        &s,
        r#"[{"id": "a1", "project_id": "p1", "content": "Kawa"}]"#,
    );
    s.json(TODOIST_ARCHIVED, r#"{"results": []}"#, 200);
    s.push(TODOIST_DONE_NEW, Answer::status(401, b"Unauthorized"));
    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start("tok");
    s.drain();
    assert!(out.borrow().failed.is_none());
    let (files, _) = out.borrow().finished.clone().expect("should finish");
    assert_eq!(exported_items(&files).len(), 1);
}

#[test]
fn todoist_completed_tasks_stay_within_the_budget() {
    let s = FakeServer::new();
    todoist_sync_joined(&s, "[]");
    s.json(TODOIST_ARCHIVED, r#"{"results": []}"#, 200);
    let long = "ż".repeat(300);
    s.json(
        TODOIST_DONE_NEW,
        &format!(
            r#"{{"items": [
                {{"id": "c1", "project_id": "p1", "content": "Pierwsze {long}", "completed_at": "2026-10-01T10:00:00Z"}},
                {{"id": "c2", "project_id": "p1", "content": "Drugie {long}", "completed_at": "2026-09-01T10:00:00Z"}}
            ], "next_cursor": "done.2"}}"#
        ),
        200,
    );
    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    // Room for the Sync answer and one long task, not two.
    d.set_budget(FileBudget {
        max_file_bytes: 1100,
        max_total_bytes: 10_000,
        max_files: 10,
    });
    let out = attach(&d);
    d.start("tok");
    s.drain();
    assert!(out.borrow().failed.is_none());
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert!(files[0].data.len() <= 1100, "{}", files[0].data.len());
    let items = exported_items(&files);
    assert_eq!(items.len(), 1);
    assert!(
        items[0]
            .value("content")
            .to_qstring()
            .starts_with("Pierwsze")
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("too large"), "{warnings:?}");
    // No page after the budget ran out.
    assert!(!s.requests().iter().any(|r| r.url.contains("cursor=done.2")));
    assert!(
        !s.requests()
            .iter()
            .any(|r| r.url.contains("since=2026-06-01"))
    );
}

/// The comments of completed task `task` (first page).
fn todoist_comments(task: &str) -> String {
    format!("api.todoist.com/api/v1/comments?task_id={task}&limit=200")
}

/// The Sync answer of `todoist_sync_joined` with its own `notes`.
fn todoist_sync_with_notes(s: &FakeServer, items: &str, notes: &str) {
    s.json(
        "api.todoist.com/api/v1/sync",
        &format!(
            r#"{{
                "sync_token": "tok",
                "user": {{"email": "jan@example.com", "joined_at": "2026-06-01T10:00:00.000000Z"}},
                "projects": [{{"id": "p1", "name": "Zakupy"}}],
                "items": {items},
                "notes": {notes}
            }}"#
        ),
        200,
    );
}

fn exported_notes(files: &[FileEntry]) -> Vec<(String, String, String)> {
    let exported = parse_json_obj(&file_by_path(files, "todoist.json").data);
    exported
        .value("notes")
        .as_array()
        .expect("notes")
        .iter()
        .map(|n| {
            (
                n.get("id").to_qstring(),
                n.get("item_id").to_qstring(),
                n.get("content").to_qstring(),
            )
        })
        .collect()
}

#[test]
fn todoist_completed_task_comments_paged_polish_and_deduplicated() {
    let s = FakeServer::new();
    // `c3`'s comment already came with the Sync API: no request for it.
    todoist_sync_with_notes(
        &s,
        r#"[{"id": "a1", "project_id": "p1", "content": "Podlać kwiaty"}]"#,
        r#"[
            {"id": "n1", "item_id": "a1", "content": "Aktywny komentarz"},
            {"id": "n5", "item_id": "c3", "content": "Już z Sync API"}
        ]"#,
    );
    s.json(TODOIST_ARCHIVED, r#"{"results": []}"#, 200);
    s.json(
        TODOIST_DONE_NEW,
        r#"{"items": [
            {"id": "c1", "project_id": "p1", "content": "Kupić chleb", "completed_at": "2026-10-20T08:15:00Z", "note_count": 3},
            {"id": "c2", "project_id": "p1", "content": "Bez komentarzy", "completed_at": "2026-10-19T08:15:00Z", "note_count": 0},
            {"id": "c3", "project_id": "p1", "content": "Z komentarzem z Sync", "completed_at": "2026-10-18T08:15:00Z", "note_count": 1}
        ]}"#,
        200,
    );
    s.json(
        TODOIST_DONE_OLD,
        r#"{"items": [{"id": "c4", "project_id": "p1", "content": "Stare", "completed_at": "2026-06-03T09:00:00Z", "note_count": 1}]}"#,
        200,
    );
    s.json(
        &todoist_comments("c1"),
        r#"{"results": [
            {"id": "k1", "item_id": "c1", "content": "Pierwszy — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ", "posted_at": "2026-10-20T09:00:00Z"},
            {"id": "n1", "item_id": "a1", "content": "Aktywny komentarz"}
        ], "next_cursor": "kom.2"}"#,
        200,
    );
    // The second page repeats its cursor: the listing ends there.
    s.json(
        &format!("{}&cursor=kom.2", todoist_comments("c1")),
        r#"{"results": [
            {"id": "k2", "content": "Zdjęcie żółwia", "posted_at": "2026-10-20T10:00:00Z",
             "file_attachment": {"file_name": "żółw.png", "file_url": "https://files.todoist.com/k/zolw.png"}},
            {"id": "k3", "item_id": "c1", "content": "usunięty", "is_deleted": true}
        ], "next_cursor": "kom.2"}"#,
        200,
    );
    s.json(
        &todoist_comments("c4"),
        r#"{"results": [{"id": "k4", "item_id": "c4", "content": "Gałęzie ścięte"}], "next_cursor": null}"#,
        200,
    );
    s.bytes("files.todoist.com/k/zolw.png", b"PNG", "image/png");

    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start("tok-123");
    s.drain();

    assert!(out.borrow().failed.is_none());
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert!(warnings.is_empty(), "{warnings:?}");
    {
        let reqs = s.requests();
        let urls: Vec<String> = reqs.iter().map(|r| r.url.clone()).collect();
        assert_eq!(
            urls,
            [
                "https://api.todoist.com/api/v1/sync".to_owned(),
                format!("https://{TODOIST_ARCHIVED}"),
                format!("https://{TODOIST_DONE_NEW}"),
                format!("https://{TODOIST_DONE_OLD}"),
                format!("https://{}", todoist_comments("c1")),
                format!("https://{}&cursor=kom.2", todoist_comments("c1")),
                format!("https://{}", todoist_comments("c4")),
                "https://files.todoist.com/k/zolw.png".to_owned(),
            ]
        );
        assert!(reqs.iter().all(|r| r.authorization() == "Bearer tok-123"));
    }
    assert_eq!(
        exported_notes(&files),
        [
            (
                "n1".to_owned(),
                "a1".to_owned(),
                "Aktywny komentarz".to_owned()
            ),
            (
                "n5".to_owned(),
                "c3".to_owned(),
                "Już z Sync API".to_owned()
            ),
            (
                "k1".to_owned(),
                "c1".to_owned(),
                "Pierwszy — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ".to_owned()
            ),
            (
                "k2".to_owned(),
                "c1".to_owned(),
                "Zdjęcie żółwia".to_owned()
            ),
            (
                "k4".to_owned(),
                "c4".to_owned(),
                "Gałęzie ścięte".to_owned()
            ),
        ]
    );
    let png = attachment_input_path("https://files.todoist.com/k/zolw.png", "żółw.png");
    assert_eq!(file_by_path(&files, &png).data, b"PNG");
    assert_eq!(exported_items(&files).len(), 5);
}

#[test]
fn todoist_completed_task_comment_failures_are_warnings() {
    let done = r#"{"items": [
        {"id": "c1", "project_id": "p1", "content": "Umyć okna", "completed_at": "2026-10-20T08:15:00Z", "note_count": 2},
        {"id": "c2", "project_id": "p1", "content": "Wynieść śmieci", "completed_at": "2026-10-19T08:15:00Z", "note_count": 1}
    ]}"#;
    // The second page fails (HTTP 500): the first page's comment stays, no later task is asked.
    let s = FakeServer::new();
    todoist_sync_joined(&s, "[]");
    s.json(TODOIST_ARCHIVED, r#"{"results": []}"#, 200);
    s.json(TODOIST_DONE_NEW, done, 200);
    s.json(TODOIST_DONE_OLD, r#"{"items": []}"#, 200);
    s.json(
        &todoist_comments("c1"),
        r#"{"results": [{"id": "k1", "item_id": "c1", "content": "Szyby lśnią — ąćęłńóśźż"}], "next_cursor": "kom.2"}"#,
        200,
    );
    s.push(
        &format!("{}&cursor=kom.2", todoist_comments("c1")),
        Answer::status(500, b"boom"),
    );
    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start("tok");
    s.drain();
    assert!(out.borrow().failed.is_none());
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert_eq!(exported_items(&files).len(), 2);
    assert_eq!(
        exported_notes(&files),
        [(
            "k1".to_owned(),
            "c1".to_owned(),
            "Szyby lśnią — ąćęłńóśźż".to_owned()
        )]
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains("comments of completed tasks could not be downloaded"),
        "{warnings:?}"
    );
    assert!(
        !s.requests().iter().any(|r| r.url.contains("task_id=c2")),
        "no task after a failure"
    );

    // An answer that is no JSON, and one without `results`: warnings, the tasks stay.
    for body in [
        &b"<html>nie JSON</html>"[..],
        br#"{"results": "nie lista"}"#,
    ] {
        let s = FakeServer::new();
        todoist_sync_joined(&s, "[]");
        s.json(TODOIST_ARCHIVED, r#"{"results": []}"#, 200);
        s.json(TODOIST_DONE_NEW, done, 200);
        s.json(TODOIST_DONE_OLD, r#"{"items": []}"#, 200);
        s.push(&todoist_comments("c1"), Answer::status(200, body));
        let d = TodoistDownload::new(s.host());
        d.client().set_time_unit_ms(1);
        let out = attach(&d);
        d.start("tok");
        s.drain();
        assert!(out.borrow().failed.is_none());
        let (files, warnings) = out.borrow().finished.clone().expect("should finish");
        assert_eq!(exported_items(&files).len(), 2);
        assert!(
            parse_json_obj(&file_by_path(&files, "todoist.json").data)
                .value("notes")
                .as_array()
                .is_none_or(|a| a.is_empty())
        );
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("comments of completed tasks"));
    }
}

#[test]
fn todoist_completed_task_comments_stay_within_the_budget() {
    let s = FakeServer::new();
    todoist_sync_joined(&s, "[]");
    s.json(TODOIST_ARCHIVED, r#"{"results": []}"#, 200);
    s.json(
        TODOIST_DONE_NEW,
        r#"{"items": [
            {"id": "c1", "project_id": "p1", "content": "Umyć okna", "completed_at": "2026-10-20T08:15:00Z", "note_count": 2},
            {"id": "c2", "project_id": "p1", "content": "Kupić mąkę", "completed_at": "2026-10-19T08:15:00Z", "note_count": 1}
        ]}"#,
        200,
    );
    s.json(TODOIST_DONE_OLD, r#"{"items": []}"#, 200);
    let long = "ż".repeat(400);
    s.json(
        &todoist_comments("c1"),
        &format!(
            r#"{{"results": [
                {{"id": "k1", "item_id": "c1", "content": "Krótki"}},
                {{"id": "k2", "item_id": "c1", "content": "Długi {long}"}}
            ], "next_cursor": "kom.2"}}"#
        ),
        200,
    );
    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    // Room for the Sync answer, both tasks and the short comment, not the long one.
    d.set_budget(FileBudget {
        max_file_bytes: 700,
        max_total_bytes: 10_000,
        max_files: 10,
    });
    let out = attach(&d);
    d.start("tok");
    s.drain();
    assert!(out.borrow().failed.is_none());
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert!(files[0].data.len() <= 700, "{}", files[0].data.len());
    assert_eq!(exported_items(&files).len(), 2);
    assert_eq!(
        exported_notes(&files),
        [("k1".to_owned(), "c1".to_owned(), "Krótki".to_owned())]
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("too large"), "{warnings:?}");
    assert!(warnings[0].contains("comments"), "{warnings:?}");
    // No page or task after the budget ran out.
    assert!(!s.requests().iter().any(|r| r.url.contains("cursor=kom.2")));
    assert!(!s.requests().iter().any(|r| r.url.contains("task_id=c2")));
}

#[test]
fn airtable() {
    let s = FakeServer::new();
    s.json(
        "api.airtable.com/v0/meta/bases",
        r#"{"bases":[{"id":"appA","name":"Biuro"}],"offset":"o1"}"#,
        200,
    );
    s.json(
        "api.airtable.com/v0/meta/bases?offset=o1",
        r#"{"bases":[{"id":"appB","name":"Dom"}]}"#,
        200,
    );
    let tables = r#"{
        "tables": [{
            "id": "tblK",
            "name": "Kontakty",
            "primaryFieldId": "f1",
            "fields": [
                {"id": "f1", "name": "Nazwisko", "type": "singleLineText"},
                {"id": "f2", "name": "Zdjęcie", "type": "multipleAttachments"}
            ]
        }]
    }"#;
    s.json("api.airtable.com/v0/meta/bases/appA/tables", tables, 200);
    s.json(
        "api.airtable.com/v0/appA/tblK?pageSize=100",
        r#"{
            "records": [{
                "id": "r1",
                "fields": {
                    "Nazwisko": "Kowalska",
                    "Zdjęcie": [{"url": "https://v5.airtableusercontent.com/a/b/c", "filename": "portret.jpg"}]
                }
            }],
            "offset": "itr2"
        }"#,
        200,
    );
    s.json(
        "api.airtable.com/v0/appA/tblK?pageSize=100&offset=itr2",
        r#"{"records":[{"id":"r2","fields":{"Nazwisko":"Nowak","Zdjęcie":[]}}]}"#,
        200,
    );
    s.bytes(
        "v5.airtableusercontent.com/a/b/c",
        b"JPEG",
        "application/octet-stream",
    );

    let d = AirtableDownload::new(s.host());
    d.client().set_time_unit_ms(1);

    let bases = Rc::new(RefCell::new(Vec::<AirtableBase>::new()));
    {
        let b = bases.clone();
        d.on_bases_listed(move |list| *b.borrow_mut() = list.to_vec());
    }
    d.list_bases("patX.secret");
    s.drain();
    assert_eq!(
        *bases.borrow(),
        vec![
            AirtableBase {
                id: "appA".to_owned(),
                name: "Biuro".to_owned(),
            },
            AirtableBase {
                id: "appB".to_owned(),
                name: "Dom".to_owned(),
            },
        ]
    );

    let listed_tables = Rc::new(RefCell::new((String::new(), Vec::<AirtableTable>::new())));
    {
        let lt = listed_tables.clone();
        d.on_tables_listed(move |base, list| *lt.borrow_mut() = (base.to_owned(), list.to_vec()));
    }
    d.list_tables("patX.secret", "appA");
    s.drain();
    assert_eq!(listed_tables.borrow().0, "appA");
    assert_eq!(
        listed_tables.borrow().1,
        vec![AirtableTable {
            id: "tblK".to_owned(),
            name: "Kontakty".to_owned(),
            fields: 2,
        }]
    );

    s.clear_requests();
    let out = attach(&d);
    d.start("patX.secret", "appA", "Biuro", &[]);
    s.drain();

    assert!(out.borrow().failed.is_none());
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    assert_eq!(files.len(), 2);

    // The token goes to the API, never to the attachments' host.
    for req in s.requests().iter() {
        assert_eq!(
            req.authorization().is_empty(),
            req.parsed_url().host() != "api.airtable.com"
        );
    }

    assert_eq!(files[0].path, "airtable.json");
    let bundle = parse_json_obj(&files[0].data);
    assert_eq!(bundle.value("brulion").to_qstring(), "airtable-export");
    assert_eq!(bundle.value("version").to_int(), 1);
    let b0 = bundle.value("bases").as_array().expect("bases")[0]
        .as_object()
        .expect("base 0");
    assert_eq!(b0.value("id").to_qstring(), "appA");
    assert_eq!(b0.value("name").to_qstring(), "Biuro");
    let t0 = b0.value("tables").as_array().expect("tables")[0]
        .as_object()
        .expect("table 0");
    assert_eq!(t0.value("name").to_qstring(), "Kontakty");
    assert_eq!(t0.value("primaryFieldId").to_qstring(), "f1");
    let recs = t0.value("records").as_array().expect("records");
    assert_eq!(recs.len(), 2);
    assert_eq!(
        recs[0].get("fields").get("Nazwisko").to_qstring(),
        "Kowalska"
    );
    assert_eq!(recs[1].get("fields").get("Nazwisko").to_qstring(), "Nowak");

    let att_path = attachment_input_path("https://v5.airtableusercontent.com/a/b/c", "portret.jpg");
    assert_eq!(att_path, "_attachments/234f7f95708ab30c/portret.jpg");
    assert_eq!(file_by_path(&files, &att_path).data, b"JPEG");
}

#[test]
fn url_files() {
    let s = FakeServer::new();
    s.bytes("dl.example.com/a.png", b"PNG", "application/octet-stream");
    s.bytes(
        "dl.example.com/big.bin",
        &[b'x'; 2048],
        "application/octet-stream",
    );

    let d = UrlFilesDownload::new(s.host());
    d.set_budget(FileBudget {
        max_file_bytes: 1024,
        ..FileBudget::default()
    });
    let out = attach(&d);
    d.start(&[
        (
            "https://dl.example.com/a.png".to_owned(),
            "a.png".to_owned(),
        ),
        (
            "http://dl.example.com/a.png".to_owned(),
            "plain.png".to_owned(),
        ),
        (
            "https://dl.example.com/big.bin".to_owned(),
            "big.bin".to_owned(),
        ),
        (
            "https://dl.example.com/missing.png".to_owned(),
            "missing.png".to_owned(),
        ),
    ]);
    s.drain();

    assert!(out.borrow().failed.is_none());
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert_eq!(files.len(), 1);
    assert_eq!(
        files[0].path,
        attachment_input_path("https://dl.example.com/a.png", "a.png")
    );
    assert_eq!(files[0].path, "_attachments/4efac6a3551335b8/a.png");
    assert_eq!(warnings.len(), 3, "warnings: {warnings:?}");
    for req in s.requests().iter() {
        assert!(req.authorization().is_empty());
    }
    assert_eq!(
        out.borrow().progress,
        vec![
            (0, 4, "a.png".to_owned()),
            (1, 4, "plain.png".to_owned()),
            (2, 4, "big.bin".to_owned()),
            (3, 4, "missing.png".to_owned()),
        ]
    );
}

// ---- Additional unit and edge tests ------------------------------------------------------------

#[test]
fn host_checks() {
    assert!(is_https_host(
        &Url::new("https://graph.microsoft.com/v1.0/me"),
        "graph.microsoft.com"
    ));
    assert!(is_https_host(
        &Url::new("https://GRAPH.Microsoft.COM:443/v1.0/me"),
        "graph.microsoft.com"
    ));
    assert!(!is_https_host(
        &Url::new("http://graph.microsoft.com/v1.0/me"),
        "graph.microsoft.com"
    ));
    assert!(!is_https_host(
        &Url::new("https://user@graph.microsoft.com/v1.0/me"),
        "graph.microsoft.com"
    ));
    assert!(!is_https_host(
        &Url::new("https://graph.microsoft.com:8443/v1.0/me"),
        "graph.microsoft.com"
    ));
    assert!(!is_https_host(
        &Url::new("https://sub.graph.microsoft.com/v1.0/me"),
        "graph.microsoft.com"
    ));

    assert!(is_https_domain(
        &Url::new("https://todoist.com/api"),
        "todoist.com"
    ));
    assert!(is_https_domain(
        &Url::new("https://files.todoist.com/a/b"),
        "todoist.com"
    ));
    assert!(is_https_domain(
        &Url::new("https://FILES.TODOIST.COM:443/a"),
        "todoist.com"
    ));
    assert!(!is_https_domain(
        &Url::new("https://eviltodoist.com/a"),
        "todoist.com"
    ));
    assert!(!is_https_domain(
        &Url::new("http://files.todoist.com/a"),
        "todoist.com"
    ));
    assert!(!is_https_domain(
        &Url::new("https://u:p@files.todoist.com/a"),
        "todoist.com"
    ));
    assert!(!is_https_domain(
        &Url::new("https://files.todoist.com:444/a"),
        "todoist.com"
    ));
}

#[test]
fn retry_delay_and_http_date() {
    let target_ms = 1_792_567_680_000_i64; // Wed, 21 Oct 2026 07:28:00 GMT
    assert_eq!(retry_delay_seconds("5", 0, 60, target_ms), 5);
    assert_eq!(retry_delay_seconds(" 120 ", 0, 60, target_ms), 60);
    assert_eq!(retry_delay_seconds("0", 0, 60, target_ms), 1);
    // Negative or garbage falls back to 2^attempt (1, 2, 4, 8 ...), clamped to max_seconds.
    assert_eq!(retry_delay_seconds("-5", 0, 60, target_ms), 1);
    assert_eq!(retry_delay_seconds("", 2, 60, target_ms), 4);
    assert_eq!(retry_delay_seconds("nonsense", 3, 60, target_ms), 8);
    assert_eq!(retry_delay_seconds("ab", 4, 10, target_ms), 10);
    // Valid HTTP date: 30s in the future -> 30s; past date -> clamped to 1s; >1h -> clamped to max.
    assert_eq!(
        retry_delay_seconds("Wed, 21 Oct 2026 07:28:00 GMT", 0, 60, target_ms - 30_000),
        30
    );
    assert_eq!(
        retry_delay_seconds("Wed, 21 Oct 2026 07:28:00 GMT", 0, 60, target_ms + 30_000),
        1
    );
    assert_eq!(
        retry_delay_seconds(
            "Wed, 21 Oct 2026 07:28:00 GMT",
            0,
            60,
            target_ms - 7_200_000
        ),
        60
    );
    // Invalid date (Feb 30) falls back to exponential backoff.
    assert_eq!(
        retry_delay_seconds("Mon, 30 Feb 2026 07:28:00 GMT", 2, 60, target_ms),
        4
    );
    // Leap day accepted.
    assert_eq!(
        retry_delay_seconds("Tue, 29 Feb 2028 00:00:10 GMT", 0, 60, 1_835_395_200_000),
        10
    );
}

#[test]
fn apiclient_refused_retries_and_no_retry_on_timeout_or_too_large() {
    let s = FakeServer::new();
    s.set_now_ms(1_792_567_650_000);
    let client = ApiClient::new(s.host());
    client.set_hosts(
        Rc::new(|u| is_https_host(u, "api.example.com")),
        Rc::new(|u| is_https_host(u, "api.example.com")),
    );
    client.set_limits(ApiLimits {
        max_retries: 2,
        max_retry_after_seconds: 60,
        timeout_ms: 5000,
        max_body_bytes: 1024,
    });
    client.set_time_unit_ms(10);

    // Refused URL answers synchronously with status 0 and "refused".
    let refused = Rc::new(RefCell::new(None));
    {
        let r = refused.clone();
        client.send(
            ApiRequest::get(Url::new("https://other.example.com/x")),
            Box::new(move |resp| *r.borrow_mut() = Some(resp)),
        );
    }
    let resp = refused.borrow().clone().expect("refused answers at once");
    assert_eq!(resp.status, 0);
    assert_eq!(resp.network_error, "refused");
    assert!(s.requests().is_empty());

    // Dropped connection (status 0, !timed_out, !too_large) then 503 with HTTP date then 200.
    s.push("api.example.com/flaky", Answer::status(0, b""));
    s.push(
        "api.example.com/flaky",
        Answer::status(503, b"").with_header("Retry-After", "Wed, 21 Oct 2026 07:28:00 GMT"),
    );
    s.push("api.example.com/flaky", Answer::status(200, b"ok"));
    let got = Rc::new(RefCell::new(None));
    {
        let g = got.clone();
        client.send(
            ApiRequest::get(Url::new("https://api.example.com/flaky")),
            Box::new(move |resp| *g.borrow_mut() = Some(resp)),
        );
    }
    s.drain();
    assert_eq!(got.borrow().as_ref().expect("response").status, 200);
    assert_eq!(s.requests().len(), 3);
    // First retry: 1s * 10ms = 10ms. Second retry: (1792567680000 - 1792567650010)/1000 = 29s * 10ms = 290ms.
    assert_eq!(s.delays(), vec![10, 290]);

    // Timeout and too_large are NOT retried.
    s.clear_requests();
    s.push(
        "api.example.com/timeout",
        Answer {
            timed_out: true,
            ..Answer::status(0, b"")
        },
    );
    let timed = Rc::new(RefCell::new(None));
    {
        let t = timed.clone();
        client.send(
            ApiRequest::get(Url::new("https://api.example.com/timeout")),
            Box::new(move |resp| *t.borrow_mut() = Some(resp)),
        );
    }
    s.drain();
    assert!(timed.borrow().as_ref().expect("timed out").timed_out);
    assert_eq!(s.requests().len(), 1);

    s.clear_requests();
    s.push(
        "api.example.com/huge",
        Answer {
            too_large: true,
            ..Answer::status(0, b"")
        },
    );
    let huge = Rc::new(RefCell::new(None));
    {
        let h = huge.clone();
        client.send(
            ApiRequest::get(Url::new("https://api.example.com/huge")),
            Box::new(move |resp| *h.borrow_mut() = Some(resp)),
        );
    }
    s.drain();
    assert!(huge.borrow().as_ref().expect("too large").too_large);
    assert_eq!(s.requests().len(), 1);
}

#[test]
fn attachment_paths_pin_sha1_and_basename() {
    assert_eq!(
        attachment_input_path("  https://example.pl/zażółć  ", "folder/żółw.pdf "),
        "_attachments/a94c57048f122a7b/żółw.pdf"
    );
    assert_eq!(
        attachment_input_path("https://dl.example.com/a.png", "   "),
        "_attachments/4efac6a3551335b8/attachment"
    );
}

#[test]
fn onenote_edges_nextlink_host_guard_and_partial_errors() {
    let s = FakeServer::new();
    // Notebooks paged with a hostile @odata.nextLink -> warns and never asks evil host.
    s.json(
        &format!("{GRAPH}/me/onenote/notebooks?%24select=id,displayName&%24orderby=displayName"),
        r#"{
            "value": [{"id": "nb1", "displayName": "Notatnik"}],
            "@odata.nextLink": "https://evil.example.com/steal"
        }"#,
        200,
    );
    s.json(
        &format!("{GRAPH}/me/onenote/notebooks/nb1/sections?%24select=id,displayName"),
        r#"{"value":[{"id":"s1","displayName":"S"}]}"#,
        200,
    );
    s.json(
        &format!("{GRAPH}/me/onenote/notebooks/nb1/sectionGroups?%24select=id,displayName"),
        r#"{"value":[]}"#,
        200,
    );
    let pages_query = "/pages?%24select=id,title,createdDateTime,lastModifiedDateTime,level,order,links&pagelevel=true&%24top=100";
    s.json(
        &format!("{GRAPH}/me/onenote/sections/s1{pages_query}"),
        r#"{"value":[{"id":"p1","title":"Zła"},{"id":"p2","title":"Dobra"}]}"#,
        200,
    );
    // p1 returns 500 -> warns and continues to p2; p2 has a resource whose type comes from
    // content-type header (image/jpeg -> .jpg) and a missing 404 resource -> warns and continues.
    s.push(
        &format!("{GRAPH}/me/onenote/pages/p1/content"),
        Answer::status(500, b"boom"),
    );
    let html_p2 = r#"<html><body>
        <img src="https://graph.microsoft.com/v1.0/r/ok?a=1&amp;b=2" />
        <img src="https://graph.microsoft.com/v1.0/r/missing" data-src-type="image/png" />
    </body></html>"#;
    s.bytes(
        &format!("{GRAPH}/me/onenote/pages/p2/content"),
        html_p2.as_bytes(),
        "text/html",
    );
    s.bytes(
        "graph.microsoft.com/v1.0/r/ok?a=1&b=2",
        b"JPGDATA",
        "image/jpeg; charset=binary",
    );

    let d = OneNoteDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start("tok", &[]);
    s.drain();

    assert!(out.borrow().failed.is_none());
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert!(
        s.requests()
            .iter()
            .all(|r| r.parsed_url().host() == "graph.microsoft.com")
    );
    assert!(warnings.iter().any(|w| w.contains("Not everything")));
    assert!(warnings.iter().any(|w| w.contains("Some pages")));
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("Some pictures or files"))
    );
    assert_eq!(
        file_by_path(&files, "OneNote/resources/1.jpg").data,
        b"JPGDATA"
    );
}

#[test]
fn onenote_empty_notebooks_fails_not_found() {
    let s = FakeServer::new();
    s.json(
        &format!("{GRAPH}/me/onenote/notebooks?%24select=id,displayName&%24orderby=displayName"),
        r#"{"value":[]}"#,
        200,
    );
    let d = OneNoteDownload::new(s.host());
    let out = attach(&d);
    d.start("tok", &[]);
    s.drain();
    let (code, msg) = out.borrow().failed.clone().expect("not-found");
    assert_eq!(code, "not-found");
    assert!(msg.contains("No OneNote notebook"));
}

#[test]
fn todoist_empty_token_and_project_notes() {
    let s = FakeServer::new();
    let d = TodoistDownload::new(s.host());
    let out = attach(&d);
    d.start("   ");
    assert!(s.requests().is_empty());
    let (code, msg) = out.borrow().failed.clone().expect("empty token fails");
    assert_eq!(code, "unauthorized");
    assert!(msg.contains("Enter the Todoist API token"));

    // project_notes attachment downloaded; failed comment file yields a warning.
    s.json(
        "api.todoist.com/api/v1/sync",
        r#"{
            "items": [],
            "project_notes": [
                {"file_attachment": {"file_name": "plan.md", "file_url": "https://files.todoist.com/p/plan.md"}},
                {"file_attachment": {"file_name": "gone.md", "file_url": "https://files.todoist.com/p/gone.md"}}
            ]
        }"#,
        200,
    );
    s.bytes("files.todoist.com/p/plan.md", b"# Plan", "text/markdown");

    let out2 = attach(&d);
    d.start("tok");
    s.drain();
    let (files, warnings) = out2.borrow().finished.clone().expect("should finish");
    assert_eq!(files.len(), 2);
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("Some files of comments"))
    );
}

#[test]
fn airtable_errors_spacing_and_attachment_sanitizing() {
    let s = FakeServer::new();
    s.json(
        "api.airtable.com/v0/meta/bases",
        r#"{"error":{"type":"AUTHENTICATION_REQUIRED"}}"#,
        400,
    );
    let d = AirtableDownload::new(s.host());
    d.client().set_time_unit_ms(1000);
    let out = attach(&d);
    d.list_bases("tok");
    s.drain();
    assert_eq!(s.delays(), vec![220]);
    assert_eq!(
        out.borrow().failed.as_ref().expect("failed").0,
        "unauthorized"
    );

    let s2 = FakeServer::new();
    s2.json(
        "api.airtable.com/v0/meta/bases/appX/tables",
        r#"{"error":{"type":"INVALID_PERMISSIONS_OR_MODEL_NOT_FOUND"}}"#,
        404,
    );
    let d2 = AirtableDownload::new(s2.host());
    d2.client().set_time_unit_ms(1);
    let out2 = attach(&d2);
    d2.start("tok", "appX", "Base", &[]);
    s2.drain();
    assert_eq!(
        out2.borrow().failed.as_ref().expect("failed").0,
        "forbidden"
    );

    // Parentheses removed from filename, dl.airtable.com allowed without token, evil host skipped.
    let s3 = FakeServer::new();
    s3.json(
        "api.airtable.com/v0/meta/bases/app1/tables",
        r#"{"tables":[{"id":"t1","name":"T","fields":[{"name":"Files","type":"multipleAttachments"}]}]}"#,
        200,
    );
    s3.json(
        "api.airtable.com/v0/app1/t1?pageSize=100",
        r#"{"records":[{"id":"r1","fields":{"Files":[
            {"url":"https://dl.airtable.com/x/1","filename":"  a (1).png  "},
            {"url":"https://evil.example.com/y","filename":"bad.png"}
        ]}}]}"#,
        200,
    );
    s3.bytes("dl.airtable.com/x/1", b"IMG", "image/png");
    let d3 = AirtableDownload::new(s3.host());
    d3.client().set_time_unit_ms(1);
    let out3 = attach(&d3);
    d3.start("tok", "app1", "B", &["t1".to_owned()]);
    s3.drain();
    let (files, warnings) = out3.borrow().finished.clone().expect("should finish");
    assert!(warnings.is_empty());
    let expected = attachment_input_path("https://dl.airtable.com/x/1", "a 1.png");
    assert_eq!(file_by_path(&files, &expected).data, b"IMG");
    assert!(
        s3.requests()
            .iter()
            .all(|r| r.parsed_url().host() != "evil.example.com")
    );
}

#[test]
fn url_files_total_budget_and_cancel_from_progress() {
    let s = FakeServer::new();
    s.bytes("dl.example.com/1.bin", &[1; 60], "application/octet-stream");
    s.bytes("dl.example.com/2.bin", &[2; 60], "application/octet-stream");
    let d = UrlFilesDownload::new(s.host());
    d.set_budget(FileBudget {
        max_file_bytes: 100,
        max_total_bytes: 100,
        max_files: 10,
    });
    let out = attach(&d);
    d.start(&[
        (
            "https://dl.example.com/1.bin".to_owned(),
            "1.bin".to_owned(),
        ),
        (
            "https://dl.example.com/2.bin".to_owned(),
            "2.bin".to_owned(),
        ),
    ]);
    s.drain();
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert_eq!(files.len(), 1);
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("together they are too large"))
    );

    // Cancelling inside on_progress stops further requests and emits neither finished nor failed.
    let s2 = FakeServer::new();
    s2.bytes("dl.example.com/1.bin", b"a", "application/octet-stream");
    let d2 = UrlFilesDownload::new(s2.host());
    let out2 = attach(&d2);
    let stopper = Download::clone(&d2);
    d2.on_progress(move |_, _, _| stopper.cancel());
    d2.start(&[(
        "https://dl.example.com/1.bin".to_owned(),
        "1.bin".to_owned(),
    )]);
    s2.drain();
    assert!(s2.requests().is_empty());
    assert!(out2.borrow().finished.is_none());
    assert!(out2.borrow().failed.is_none());
}

// ---------------------------------------------------------------------------------------------
// Page guards of Todoist's listings: each listing has its own, and a cut one warns.

const ARCHIVED_CUT: &str =
    "Todoist's archived projects could not be downloaded: their completed tasks were left out.";
const COMPLETED_CUT: &str =
    "Todoist's older completed tasks were left out: together they are too large to import at once.";
const COMMENTS_CUT: &str = "Some of Todoist's comments of completed tasks were left out: together they are too large to import at once.";

/// The URLs the fake server was asked, in order.
fn asked(s: &FakeServer) -> Vec<String> {
    s.requests().iter().map(|r| r.url.clone()).collect()
}

#[test]
fn todoist_listings_have_their_own_page_budget_and_a_cut_one_warns() {
    let s = FakeServer::new();
    todoist_sync_joined(&s, "[]");
    // The archived projects never end: the cap (2 pages) cuts them, with a warning.
    s.json(
        TODOIST_ARCHIVED,
        r#"{"results": [{"id": "p9", "name": "Remont łazienki"}], "next_cursor": "arch.2"}"#,
        200,
    );
    s.json(
        &format!("{TODOIST_ARCHIVED}&cursor=arch.2"),
        r#"{"results": [{"id": "p8", "name": "Stary ogród"}], "next_cursor": "arch.3"}"#,
        200,
    );
    s.json(
        &format!("{TODOIST_ARCHIVED}&cursor=arch.3"),
        r#"{"results": [{"id": "p7", "name": "Nigdy nie pobrany"}]}"#,
        200,
    );
    // The newest window has two pages: both are fetched, the first listing's cut does not reach
    // this one.
    s.json(
        TODOIST_DONE_NEW,
        r#"{"items": [{"id": "c1", "project_id": "p9", "content": "Zażółć gęślą jaźń — ąćęłńóśźż", "completed_at": "2026-10-20T08:15:00Z", "note_count": 2}], "next_cursor": "done.2"}"#,
        200,
    );
    s.json(
        &format!("{TODOIST_DONE_NEW}&cursor=done.2"),
        r#"{"items": [{"id": "c2", "project_id": "p8", "content": "Druga strona — ĄĆĘŁŃÓŚŹŻ", "completed_at": "2026-08-02T18:45:00Z"}], "next_cursor": null}"#,
        200,
    );
    s.json(TODOIST_DONE_OLD, r#"{"items": []}"#, 200);
    // And `c1`'s comments have two pages: both are fetched.
    s.json(
        &todoist_comments("c1"),
        r#"{"results": [{"id": "k1", "content": "Zażółć gęślą jaźń — ąćęłńóśźż"}], "next_cursor": "kom.2"}"#,
        200,
    );
    s.json(
        &format!("{}&cursor=kom.2", todoist_comments("c1")),
        r#"{"results": [{"id": "k2", "content": "Źdźbło — ĄĆĘŁŃÓŚŹŻ"}], "next_cursor": ""}"#,
        200,
    );

    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    d.set_max_pages(2, 2);
    let out = attach(&d);
    d.start("tok-123");
    s.drain();

    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert_eq!(
        asked(&s),
        [
            "https://api.todoist.com/api/v1/sync".to_owned(),
            format!("https://{TODOIST_ARCHIVED}"),
            format!("https://{TODOIST_ARCHIVED}&cursor=arch.2"),
            format!("https://{TODOIST_DONE_NEW}"),
            format!("https://{TODOIST_DONE_NEW}&cursor=done.2"),
            format!("https://{TODOIST_DONE_OLD}"),
            format!("https://{}", todoist_comments("c1")),
            format!("https://{}&cursor=kom.2", todoist_comments("c1")),
        ]
    );
    assert_eq!(warnings, [ARCHIVED_CUT]);
    let contents: Vec<String> = exported_items(&files)
        .iter()
        .map(|i| i.value("content").to_qstring())
        .collect();
    assert_eq!(
        contents,
        ["Zażółć gęślą jaźń — ąćęłńóśźż", "Druga strona — ĄĆĘŁŃÓŚŹŻ"]
    );
    let comments: Vec<String> = exported_notes(&files)
        .into_iter()
        .map(|(_, task, text)| format!("{task}: {text}"))
        .collect();
    assert_eq!(
        comments,
        [
            "c1: Zażółć gęślą jaźń — ąćęłńóśźż",
            "c1: Źdźbło — ĄĆĘŁŃÓŚŹŻ"
        ]
    );
}

#[test]
fn todoist_a_listing_cut_by_its_page_cap_warns_and_one_that_ends_there_does_not() {
    // A window of completed tasks with more pages than the cap: cut, with a warning.
    let s = FakeServer::new();
    todoist_sync_joined(&s, "[]");
    s.json(TODOIST_ARCHIVED, r#"{"results": []}"#, 200);
    s.json(
        TODOIST_DONE_NEW,
        r#"{"items": [{"id": "c1", "project_id": "p1", "content": "Pierwsza — żółć", "note_count": 3}], "next_cursor": "done.2"}"#,
        200,
    );
    s.json(
        &format!("{TODOIST_DONE_NEW}&cursor=done.2"),
        r#"{"items": [{"id": "c2", "project_id": "p1", "content": "Nigdy nie pobrana"}]}"#,
        200,
    );
    s.json(TODOIST_DONE_OLD, r#"{"items": []}"#, 200);
    // `c1`'s comments: three pages, the cap is two.
    s.json(
        &todoist_comments("c1"),
        r#"{"results": [{"id": "k1", "content": "Jeden — ą"}], "next_cursor": "kom.2"}"#,
        200,
    );
    s.json(
        &format!("{}&cursor=kom.2", todoist_comments("c1")),
        r#"{"results": [{"id": "k2", "content": "Dwa — ę"}], "next_cursor": "kom.3"}"#,
        200,
    );
    s.json(
        &format!("{}&cursor=kom.3", todoist_comments("c1")),
        r#"{"results": [{"id": "k3", "content": "Trzy — nigdy"}]}"#,
        200,
    );
    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    d.set_max_pages(1, 2);
    let out = attach(&d);
    d.start("tok-123");
    s.drain();
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert_eq!(warnings, [COMPLETED_CUT, COMMENTS_CUT]);
    let urls = asked(&s);
    assert!(
        !urls.iter().any(|u| u.ends_with("cursor=done.2")),
        "{urls:?}"
    );
    assert!(
        !urls.iter().any(|u| u.ends_with("cursor=kom.3")),
        "{urls:?}"
    );
    assert!(urls.iter().any(|u| u.ends_with("cursor=kom.2")), "{urls:?}");
    assert_eq!(exported_items(&files).len(), 1);
    assert_eq!(exported_notes(&files).len(), 2);

    // Listings that end exactly at their caps (no further cursor) were not cut: no warning.
    let s = FakeServer::new();
    todoist_sync_joined(&s, "[]");
    s.json(
        TODOIST_ARCHIVED,
        r#"{"results": [{"id": "p9", "name": "Archiwum"}], "next_cursor": null}"#,
        200,
    );
    s.json(
        TODOIST_DONE_NEW,
        r#"{"items": [{"id": "c1", "project_id": "p9", "content": "Ostatnia", "note_count": 1}]}"#,
        200,
    );
    s.json(TODOIST_DONE_OLD, r#"{"items": []}"#, 200);
    s.json(
        &todoist_comments("c1"),
        r#"{"results": [{"id": "k1", "content": "Jedyny — ż"}], "next_cursor": null}"#,
        200,
    );
    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    d.set_max_pages(1, 1);
    let out = attach(&d);
    d.start("tok-123");
    s.drain();
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(exported_items(&files).len(), 1);
    assert_eq!(exported_notes(&files).len(), 1);
}

// ---------------------------------------------------------------------------------------------
// Host guards: a link or a redirect to another host is never asked, so it never sees the token.

#[test]
fn host_guards_reject_lookalikes_and_odd_urls() {
    let todoist_ok = [
        "https://todoist.com/api",
        "https://api.todoist.com/api/v1/sync",
        "https://files.todoist.com/a/b?c=d",
        "https://A.B.TODOIST.COM/x",
        "https://todoist.com:443/x",
        // Empty user info is no user info: the request still goes to todoist.com alone.
        "https://:@todoist.com/a",
    ];
    for url in todoist_ok {
        assert!(is_https_domain(&Url::new(url), "todoist.com"), "{url}");
    }
    let todoist_bad = [
        "https://eviltodoist.com/a",
        "https://todoist.com.evil/a",
        "https://todoist.com.evil.com/a",
        "https://api.todoist.com.evil/a",
        "http://todoist.com/a",
        "HTTP://todoist.com/a",
        "ftp://todoist.com/a",
        "https://todoist.com:444/a",
        "https://todoist.com:80/a",
        "https://todoist.com@evil.com/a",
        "https://user:pass@todoist.com/a",
        "https://user@todoist.com/a",
        "https://evil.com#@todoist.com",
        "https://evil.com?.todoist.com",
        "https://evil.com/.todoist.com",
        "https://evil.com\\@todoist.com/a",
        "https://todoist.com\\@evil.com/a",
        "https://[::1]/todoist.com",
        "https://[2001:db8::1]:443/a",
        "https://todoist .com/a",
        " https://evil.com/todoist.com",
        "https://todoist.com./a",
        "https:todoist.com/a",
        "https:///todoist.com/a",
        "//todoist.com/a",
        "todoist.com/a",
        "",
        "https://",
        "https://xn--todoist-.com/a",
    ];
    for url in todoist_bad {
        assert!(!is_https_domain(&Url::new(url), "todoist.com"), "{url}");
    }

    let graph = "graph.microsoft.com";
    for url in [
        "https://graph.microsoft.com/v1.0/me",
        "https://Graph.Microsoft.com:443/v1.0/me?a=b",
    ] {
        assert!(is_https_host(&Url::new(url), graph), "{url}");
    }
    for url in [
        "https://graph.microsoft.com.evil/v1.0/me",
        "https://evilgraph.microsoft.com/v1.0/me",
        "https://sub.graph.microsoft.com/v1.0/me",
        "http://graph.microsoft.com/v1.0/me",
        "https://graph.microsoft.com:444/v1.0/me",
        "https://graph.microsoft.com@evil.com/v1.0/me",
        "https://u:p@graph.microsoft.com/v1.0/me",
        "https://graph.microsoft.com\\@evil.com/v1.0/me",
        "https://evil.com#@graph.microsoft.com",
        "https://[::1]/v1.0/me",
        "https://graph .microsoft.com/v1.0/me",
        "https://graph.microsoft.com./v1.0/me",
        "graph.microsoft.com/v1.0/me",
        "",
    ] {
        assert!(!is_https_host(&Url::new(url), graph), "{url}");
    }
}

#[test]
fn onenote_next_link_to_another_host_stops_the_listing_without_asking_it() {
    let hostile = [
        "https://graph.microsoft.com.evil/v1.0/me/onenote/notebooks?%24skip=1",
        "http://graph.microsoft.com/v1.0/me/onenote/notebooks?%24skip=1",
        "https://evil.com/v1.0/me/onenote/notebooks?%24skip=1",
        "https://graph.microsoft.com@evil.com/v1.0/me/onenote/notebooks",
        "https://user:pass@graph.microsoft.com/v1.0/me/onenote/notebooks",
        "https://graph.microsoft.com:444/v1.0/me/onenote/notebooks",
        "https://graph.microsoft.com\\@evil.com/v1.0/me/onenote/notebooks",
        "//evil.com/v1.0/me/onenote/notebooks",
        "/v1.0/me/onenote/notebooks?%24skip=1",
    ];
    for link in hostile {
        let s = FakeServer::new();
        let body = Value::Object({
            let mut o = Object::new();
            o.insert(
                "value",
                parse(r#"[{"id": "nb1", "displayName": "Notatnik — ąćęłńóśźż"}]"#.as_bytes())
                    .expect("json"),
            );
            o.insert("@odata.nextLink", link);
            o
        });
        s.push(
            &format!(
                "{GRAPH}/me/onenote/notebooks?%24select=id,displayName&%24orderby=displayName"
            ),
            Answer::status(200, to_json(&body, JsonFormat::Compact).as_bytes()),
        );
        s.json(
            &format!("{GRAPH}/me/onenote/notebooks/nb1/sections?%24select=id,displayName"),
            r#"{"value": []}"#,
            200,
        );
        s.json(
            &format!("{GRAPH}/me/onenote/notebooks/nb1/sectionGroups?%24select=id,displayName"),
            r#"{"value": []}"#,
            200,
        );
        let d = OneNoteDownload::new(s.host());
        d.client().set_time_unit_ms(1);
        let out = attach(&d);
        d.start("secret-graph-token", &[]);
        s.drain();

        let (_, warnings) = out
            .borrow()
            .finished
            .clone()
            .unwrap_or_else(|| panic!("{link}: should finish, got {:?}", out.borrow().failed));
        assert!(
            warnings.iter().any(|w| w.contains("Not everything")),
            "{link}: {warnings:?}"
        );
        let reqs = s.requests();
        assert_eq!(reqs.len(), 3, "{link}: {:?}", asked(&s));
        for r in reqs.iter() {
            assert!(
                r.url.starts_with("https://graph.microsoft.com/v1.0/"),
                "{link}: asked {}",
                r.url
            );
            assert_eq!(r.authorization(), "Bearer secret-graph-token");
        }
    }
}

#[test]
fn a_redirect_answer_is_not_followed_by_the_client() {
    // The client itself never follows a 3xx (a redirect is the host transport's, which keeps the
    // Authorization header only on the same server): the listing ends there, nothing else is
    // asked.
    for location in [
        "https://evil.com/steal",
        "https://graph.microsoft.com.evil/v1.0/me/onenote/notebooks",
        "http://graph.microsoft.com/v1.0/me/onenote/notebooks",
    ] {
        let s = FakeServer::new();
        s.push(
            &format!(
                "{GRAPH}/me/onenote/notebooks?%24select=id,displayName&%24orderby=displayName"
            ),
            Answer::status(302, b"").with_header("Location", location),
        );
        let d = OneNoteDownload::new(s.host());
        d.client().set_time_unit_ms(1);
        let out = attach(&d);
        d.start("secret-graph-token", &[]);
        s.drain();
        assert!(out.borrow().finished.is_none(), "{location}");
        let (_, message) = out.borrow().failed.clone().expect("fails");
        assert!(!message.contains("secret-graph-token"));
        assert_eq!(s.requests().len(), 1, "{location}: {:?}", asked(&s));
    }

    // Todoist: the Sync API's 302 to another host fails the download without asking it.
    let s = FakeServer::new();
    s.push(
        "api.todoist.com/api/v1/sync",
        Answer::status(307, b"").with_header("Location", "https://todoist.com.evil/api/v1/sync"),
    );
    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start("tok-123");
    s.drain();
    assert!(out.borrow().failed.is_some());
    assert_eq!(asked(&s), ["https://api.todoist.com/api/v1/sync"]);
}

#[test]
fn todoist_files_of_comments_on_other_hosts_are_linked_not_asked() {
    let s = FakeServer::new();
    todoist_sync_with_notes(
        &s,
        r#"[{"id": "a1", "project_id": "p1", "content": "Zadanie"}]"#,
        r#"[
            {"id": "n1", "item_id": "a1", "content": "a", "file_attachment": {"file_name": "a.png", "file_url": "https://todoist.com.evil/a.png"}},
            {"id": "n2", "item_id": "a1", "content": "b", "file_attachment": {"file_name": "b.png", "file_url": "http://files.todoist.com/b.png"}},
            {"id": "n3", "item_id": "a1", "content": "c", "file_attachment": {"file_name": "c.png", "file_url": "https://files.todoist.com@evil.com/c.png"}},
            {"id": "n4", "item_id": "a1", "content": "d", "file_attachment": {"file_name": "żółw.png", "file_url": "https://files.todoist.com/d.png"}}
        ]"#,
    );
    s.json(TODOIST_ARCHIVED, r#"{"results": []}"#, 200);
    s.json(TODOIST_DONE_NEW, r#"{"items": []}"#, 200);
    s.json(TODOIST_DONE_OLD, r#"{"items": []}"#, 200);
    s.bytes("files.todoist.com/d.png", b"PNG", "image/png");
    let d = TodoistDownload::new(s.host());
    d.client().set_time_unit_ms(1);
    let out = attach(&d);
    d.start("tok-123");
    s.drain();
    let (files, warnings) = out.borrow().finished.clone().expect("should finish");
    assert_eq!(
        warnings,
        ["Files stored outside Todoist were linked, not downloaded."]
    );
    for r in s.requests().iter() {
        let url = r.parsed_url();
        assert_eq!(url.scheme(), "https", "{}", r.url);
        assert!(url.host().ends_with("todoist.com"), "{}", r.url);
        assert!(url.user_info_is_empty(), "{}", r.url);
    }
    let png = attachment_input_path("https://files.todoist.com/d.png", "żółw.png");
    assert_eq!(file_by_path(&files, &png).data, b"PNG");
}

#[test]
fn attachment_paths_match_brulion_io_on_edge_cases() {
    let rows = [
        ("https://files.todoist.com/a", "zażółć/gęślą ąćęłńóśźż.png"),
        ("https://x.pl/a", ".."),
        ("https://x.pl/a", "a/../b"),
        ("https://x.pl/a", "../../etc/passwd"),
        ("https://x.pl/a", "a\\b.png"),
        ("https://x.pl/a", "..\\..\\win.ini"),
        ("", ""),
        ("   ", "  /  "),
        ("https://x.pl/a?b=c&d=%C4%85#frag", "plik%2F..%2Fx.png"),
        ("https://x.pl/\u{0}\u{7}", "nazwa\u{0}\u{1b}\r\n.png"),
        ("\u{3000}https://x.pl/a\u{a0}", "\u{2003}żółw.png\u{3000}"),
        ("https://x.pl/a", "folder/"),
        ("https://x.pl/a", "/"),
    ];
    for (url, name) in rows {
        let ours = attachment_input_path(url, name);
        assert_eq!(
            ours,
            brulion_io::csvmap::csv_attachment_input_path(url, name),
            "{url:?} {name:?}"
        );
        let parts: Vec<&str> = ours.split('/').collect();
        assert_eq!(parts.len(), 3, "{ours:?}");
        assert_eq!(parts[0], "_attachments");
        assert!(!parts[2].is_empty());
    }
    assert_eq!(
        attachment_input_path("https://x.pl/a", "zażółć/gęślą ąćęłńóśźż.png")
            .rsplit('/')
            .next(),
        Some("gęślą ąćęłńóśźż.png")
    );
    assert!(attachment_input_path("https://x.pl/a", "/").ends_with("/attachment"));
}
