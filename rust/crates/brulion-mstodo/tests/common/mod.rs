//! `fakemicrosoft.cpp`: a fake Microsoft for the mstodo tests — the identity platform's
//! device-code and token endpoints and the Microsoft Graph To Do API, answered from memory behind
//! the host's [`Http`] (a [`FakeHttp`] with this as its responder). No network. The data is
//! synthetic, shaped like Graph's todoTaskList / todoTask documentation.
#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use brulion_host::testing::{FakeHttp, FixedClock};
use brulion_host::{Header, HttpError, HttpRequest, HttpResponse, HttpResult};
use brulion_mstodo::{DeviceCodeLogin, DownloadEvent, LoginEvent, TodoDownload};
use brulion_qt::percent_decoded;
use brulion_qtjson::{JsonFormat, Object, Value, to_json};

pub fn s(text: &str) -> Value {
    Value::from(text)
}

pub fn n(number: i64) -> Value {
    Value::Integer(number)
}

pub fn obj(pairs: Vec<(&str, Value)>) -> Object {
    let mut o = Object::new();
    for (key, value) in pairs {
        o.insert(key, value);
    }
    o
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(obj(pairs))
}

fn json(status: u16, o: &Object) -> HttpResult {
    Ok(HttpResponse {
        status,
        headers: vec![Header::new(
            "content-type",
            "application/json; charset=utf-8",
        )],
        body: to_json(&Value::Object(o.clone()), JsonFormat::Compact).into_bytes(),
    })
}

fn graph_error(status: u16, code: &str, message: &str) -> HttpResult {
    json(
        status,
        &obj(vec![(
            "error",
            object(vec![("code", s(code)), ("message", s(message))]),
        )]),
    )
}

fn date_time(value: &str) -> Value {
    object(vec![("dateTime", s(value)), ("timeZone", s("UTC"))])
}

/// An address taken apart: scheme, host, the path's segments (each decoded), the query's items
/// (decoded) and the path and query as written.
struct Parsed {
    scheme: String,
    host: String,
    segments: Vec<String>,
    query: HashMap<String, String>,
    key: String,
}

fn parse_url(url: &str) -> Option<Parsed> {
    let (scheme, rest) = url.split_once("://")?;
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority_and_path, query) = match rest.split_once('?') {
        Some((before, query)) => (before, Some(query)),
        None => (rest, None),
    };
    let (host, path) = match authority_and_path.find('/') {
        Some(at) => (&authority_and_path[..at], &authority_and_path[at..]),
        None => (authority_and_path, ""),
    };
    let segments = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(percent_decoded)
        .collect();
    let mut items = HashMap::new();
    if let Some(query) = query {
        for item in percent_decoded(query).split('&').filter(|i| !i.is_empty()) {
            let mut parts = item.split('=');
            let key = parts.next().unwrap_or_default().to_owned();
            let value = parts.next().unwrap_or_default().to_owned();
            items.insert(key, value);
        }
    }
    Some(Parsed {
        scheme: scheme.to_lowercase(),
        host: host.to_lowercase(),
        segments,
        query: items,
        key: match query {
            Some(query) => format!("{path}?{query}"),
            None => path.to_owned(),
        },
    })
}

fn header<'a>(request: &'a HttpRequest, name: &str) -> &'a str {
    request
        .headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map_or("", |h| h.value.as_str())
}

/// The fake's state: what the tests set, and what happened.
#[derive(Debug)]
pub struct Ms {
    // ---- Sign-in
    pub client_id: String,
    pub access_token: String,
    pub user_code: String,
    /// The scope the device-code request must ask for (OneNote: "Notes.Read").
    pub scope: String,
    pub interval: i64,
    pub expires_in: i64,
    pub verification_uri: String,
    /// Answers of the polls in order: "authorization_pending", "slow_down",
    /// "authorization_declined", "expired_token", "AADSTS7000218", "network" (no answer), …; then
    /// the token.
    pub poll_script: VecDeque<String>,
    /// Error JSON for the device-code request (none = a code is given); an unknown client id
    /// answers AADSTS700016 by itself.
    pub device_code_error: Option<Object>,
    pub polls: i32,

    // ---- Graph
    /// The lists (todoTaskList objects with an "id").
    pub lists: Vec<Object>,
    /// list id -> its tasks (todoTask objects with an "id"; without checklistItems etc.).
    pub tasks: HashMap<String, Vec<Object>>,
    /// task id -> its steps / linked resources / attachments (taskFileAttachment, with
    /// contentBytes — the list request leaves them out unless `attachment_list_has_content`).
    pub checklist_items: HashMap<String, Vec<Value>>,
    pub linked_resources: HashMap<String, Vec<Value>>,
    pub attachments: HashMap<String, Vec<Value>>,
    pub list_page_size: usize,
    pub task_page_size: usize,
    pub refuse_expand: bool,
    /// $expand is answered 200 but without the expanded collections.
    pub ignore_expand: bool,
    pub attachment_list_has_content: bool,
    /// The first `throttle` Graph requests are answered 429 with Retry-After.
    pub throttle: i32,
    /// The Retry-After of those answers (none: no header).
    pub retry_after: Option<String>,
    /// Answer every Graph request with this status (0 = normally, -1 = no answer at all).
    pub graph_status: i32,
    /// The error message and code of those answers.
    pub graph_error_message: String,
    pub graph_error_code: String,
    /// After this many Graph requests every further one gets no answer (-1 = never).
    pub drop_network_after: i32,
    /// Graph requests whose address contains one of these time out.
    pub timeout_on: Vec<String>,
    /// Lists that answer 404 (deleted while downloading).
    pub missing_lists: Vec<String>,
    /// The tasks' paging link of this list points to another host.
    pub foreign_next_link_list: String,
    /// Other Graph answers by path and query (fully encoded): the OneNote import's requests
    /// (with the same token check).
    pub other_graph: HashMap<String, Vec<u8>>,

    // ---- What happened
    /// Every answer's body.
    pub answers: Vec<String>,
    graph_seen: i32,
}

impl Default for Ms {
    fn default() -> Self {
        Self {
            client_id: "3f2504e0-4f89-41d3-9a0c-0305e82c3301".to_owned(),
            access_token: "EwBwA8l6BAAUfakeAccessTokenZażółć1234567890".to_owned(),
            user_code: "F7GH2K9QX".to_owned(),
            scope: "Tasks.Read".to_owned(),
            interval: 5,
            expires_in: 900,
            verification_uri: "https://microsoft.com/devicelogin".to_owned(),
            poll_script: VecDeque::from([
                "authorization_pending".to_owned(),
                "authorization_pending".to_owned(),
            ]),
            device_code_error: None,
            polls: 0,
            lists: Vec::new(),
            tasks: HashMap::new(),
            checklist_items: HashMap::new(),
            linked_resources: HashMap::new(),
            attachments: HashMap::new(),
            list_page_size: 1,
            task_page_size: 2,
            refuse_expand: false,
            ignore_expand: false,
            attachment_list_has_content: false,
            throttle: 0,
            retry_after: Some("1".to_owned()),
            graph_status: 0,
            graph_error_message: "Something failed.".to_owned(),
            graph_error_code: "ErrorCode".to_owned(),
            drop_network_after: -1,
            timeout_on: Vec::new(),
            missing_lists: Vec::new(),
            foreign_next_link_list: String::new(),
            other_graph: HashMap::new(),
            answers: Vec::new(),
            graph_seen: 0,
        }
    }
}

impl Ms {
    fn answer(&mut self, request: &HttpRequest) -> HttpResult {
        let Some(url) = parse_url(&request.url).filter(|u| u.scheme == "https") else {
            return Err(HttpError::Network("not https".to_owned()));
        };
        let result = match url.host.as_str() {
            "login.microsoftonline.com" => self.login(request, &url),
            "graph.microsoft.com" => self.graph(request, &url),
            _ => Err(HttpError::Network("Host not found".to_owned())),
        };
        if let Ok(response) = &result {
            self.answers
                .push(String::from_utf8_lossy(&response.body).into_owned());
        }
        result
    }

    fn login(&mut self, request: &HttpRequest, url: &Parsed) -> HttpResult {
        let form: HashMap<String, String> = String::from_utf8_lossy(&request.body)
            .split('&')
            .filter_map(|item| item.split_once('='))
            .map(|(k, v)| (percent_decoded(k), percent_decoded(v)))
            .collect();
        let path = &url.segments;
        let not_found = || json(404, &obj(vec![("error", s("not_found"))]));
        if request.method != "POST"
            || path.len() != 4
            || path[1] != "oauth2"
            || path[2] != "v2.0"
            || header(request, "Content-Type") != "application/x-www-form-urlencoded"
        {
            return not_found();
        }
        let field = |name: &str| form.get(name).cloned().unwrap_or_default();
        if path[3] == "devicecode" {
            if let Some(e) = &self.device_code_error {
                return json(400, e);
            }
            if field("client_id") != self.client_id {
                return json(
                    400,
                    &obj(vec![
                        ("error", s("unauthorized_client")),
                        (
                            "error_description",
                            s(&format!(
                                "AADSTS700016: Application with identifier '{}' was not found in \
                                 the directory 'Microsoft Accounts'.\r\nTrace ID: 0000\r\nTimestamp: \
                                 2026-10-27 10:00:00Z",
                                field("client_id")
                            )),
                        ),
                        ("error_codes", Value::Array(vec![n(700016)])),
                    ]),
                );
            }
            if field("scope") != self.scope {
                return json(400, &obj(vec![("error", s("invalid_scope"))]));
            }
            return json(
                200,
                &obj(vec![
                    ("user_code", s(&self.user_code)),
                    ("device_code", s("fake-device-code")),
                    ("verification_uri", s(&self.verification_uri)),
                    ("expires_in", n(self.expires_in)),
                    ("interval", n(self.interval)),
                    (
                        "message",
                        s(&format!(
                            "To sign in, use a web browser to open the page \
                             https://microsoft.com/devicelogin and enter the code {} to \
                             authenticate.",
                            self.user_code
                        )),
                    ),
                ]),
            );
        }
        if path[3] == "token" {
            if field("grant_type") != "urn:ietf:params:oauth:grant-type:device_code"
                || field("client_id") != self.client_id
                || field("device_code") != "fake-device-code"
            {
                return json(400, &obj(vec![("error", s("invalid_grant"))]));
            }
            self.polls += 1;
            if let Some(step) = self.poll_script.pop_front() {
                if step == "network" {
                    return Err(HttpError::Network("Connection reset".to_owned()));
                }
                if let Some(digits) = step.strip_prefix("AADSTS") {
                    let code: i64 = digits.parse().unwrap_or(0);
                    return json(
                        400,
                        &obj(vec![
                            (
                                "error",
                                s(if code == 7000218 {
                                    "invalid_client"
                                } else {
                                    "invalid_request"
                                }),
                            ),
                            (
                                "error_description",
                                s(&format!("{step}: something went wrong.\r\nTrace ID: 1")),
                            ),
                            ("error_codes", Value::Array(vec![n(code)])),
                        ]),
                    );
                }
                return json(
                    400,
                    &obj(vec![
                        ("error", s(&step)),
                        ("error_description", s("AADSTS70016: pending")),
                    ]),
                );
            }
            return json(
                200,
                &obj(vec![
                    ("token_type", s("Bearer")),
                    ("scope", s(&self.scope)),
                    ("expires_in", n(3599)),
                    ("access_token", s(&self.access_token)),
                ]),
            );
        }
        not_found()
    }

    fn graph(&mut self, request: &HttpRequest, url: &Parsed) -> HttpResult {
        if header(request, "Authorization") != format!("Bearer {}", self.access_token) {
            return graph_error(401, "InvalidAuthenticationToken", "Access token is empty.");
        }
        if self.graph_status < 0
            || (self.drop_network_after >= 0 && self.graph_seen >= self.drop_network_after)
        {
            return Err(HttpError::Network("Connection refused".to_owned()));
        }
        self.graph_seen += 1;
        if self
            .timeout_on
            .iter()
            .any(|part| request.url.contains(part.as_str()))
        {
            return Err(HttpError::Timeout);
        }
        if self.graph_status != 0 {
            return graph_error(
                u16::try_from(self.graph_status).unwrap_or(500),
                &self.graph_error_code,
                &self.graph_error_message,
            );
        }
        if self.throttle > 0 {
            self.throttle -= 1;
            let mut response = graph_error(429, "TooManyRequests", "Please retry again later.")?;
            if let Some(after) = &self.retry_after {
                response
                    .headers
                    .push(Header::new("retry-after", after.as_str()));
            }
            return Ok(response);
        }
        if let Some(other) = self.other_graph.get(&url.key) {
            return Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: other.clone(),
            });
        }
        let path = &url.segments;
        if request.method != "GET" || path.len() < 4 || path[..4] != ["v1.0", "me", "todo", "lists"]
        {
            return graph_error(404, "ResourceNotFound", "Not found.");
        }
        let rest = &path[4..];
        let base = "https://graph.microsoft.com/v1.0/me/todo/lists";
        let number = |name: &str| url.query.get(name).and_then(|v| v.parse::<usize>().ok());
        if rest.is_empty() {
            let skip = number("$skiptoken").unwrap_or(0);
            let page: Vec<Value> = self
                .lists
                .iter()
                .skip(skip)
                .take(self.list_page_size)
                .cloned()
                .map(Value::Object)
                .collect();
            let mut o = obj(vec![
                (
                    "@odata.context",
                    s("https://graph.microsoft.com/v1.0/$metadata#users('x')/todo/lists"),
                ),
                ("value", Value::Array(page)),
            ]);
            if skip + self.list_page_size < self.lists.len() {
                o.insert(
                    "@odata.nextLink",
                    format!("{base}?$skiptoken={}", skip + self.list_page_size),
                );
            }
            return json(200, &o);
        }
        let list_id = &rest[0];
        if !self.tasks.contains_key(list_id)
            || self.missing_lists.contains(list_id)
            || rest.len() < 2
            || rest[1] != "tasks"
        {
            return graph_error(404, "ResourceNotFound", "The list was not found.");
        }
        let list_tasks = &self.tasks[list_id];
        if rest.len() == 2 {
            let expand = url.query.get("$expand").cloned().unwrap_or_default();
            if !expand.is_empty() && self.refuse_expand {
                return graph_error(400, "BadRequest", "Invalid $expand.");
            }
            let top = number("$top").unwrap_or(0);
            let size = if top > 0 {
                top.min(self.task_page_size)
            } else {
                self.task_page_size
            };
            let skip = number("$skip").unwrap_or(0);
            let mut page = Vec::new();
            for task in list_tasks.iter().skip(skip).take(size) {
                let mut task = task.clone();
                let id = task.value("id").to_qstring();
                if expand.contains("checklistItems") && !self.ignore_expand {
                    task.insert(
                        "checklistItems",
                        Value::Array(self.checklist_items.get(&id).cloned().unwrap_or_default()),
                    );
                }
                if expand.contains("linkedResources") && !self.ignore_expand {
                    task.insert(
                        "linkedResources",
                        Value::Array(self.linked_resources.get(&id).cloned().unwrap_or_default()),
                    );
                }
                page.push(Value::Object(task));
            }
            let mut o = obj(vec![("value", Value::Array(page))]);
            if skip + size < list_tasks.len() {
                let host = if *list_id == self.foreign_next_link_list {
                    "https://evil.example.com/v1.0/me/todo/lists"
                } else {
                    base
                };
                let mut next = format!(
                    "{host}/{}/tasks?$top={size}&$skip={}",
                    brulion_qt::percent_encoded(list_id),
                    skip + size
                );
                if !expand.is_empty() {
                    next.push_str(&format!("&$expand={expand}"));
                }
                o.insert("@odata.nextLink", next);
            }
            return json(200, &o);
        }
        let task_id = &rest[2];
        if !list_tasks
            .iter()
            .any(|t| t.value("id").to_qstring() == *task_id)
        {
            return graph_error(404, "ResourceNotFound", "The task was not found.");
        }
        let collection = |items: Option<&Vec<Value>>| {
            json(
                200,
                &obj(vec![(
                    "value",
                    Value::Array(items.cloned().unwrap_or_default()),
                )]),
            )
        };
        if rest.len() == 4 && rest[3] == "checklistItems" {
            return collection(self.checklist_items.get(task_id));
        }
        if rest.len() == 4 && rest[3] == "linkedResources" {
            return collection(self.linked_resources.get(task_id));
        }
        if rest.len() == 4 && rest[3] == "attachments" {
            let mut out = Vec::new();
            for v in self.attachments.get(task_id).into_iter().flatten() {
                let mut a = v.to_object();
                if !self.attachment_list_has_content {
                    a.remove("contentBytes");
                }
                out.push(Value::Object(a));
            }
            return json(200, &obj(vec![("value", Value::Array(out))]));
        }
        if rest.len() == 5 && rest[3] == "attachments" {
            for v in self.attachments.get(task_id).into_iter().flatten() {
                if v.get("id").to_qstring() == rest[4] {
                    return json(200, &v.to_object());
                }
            }
        }
        graph_error(404, "ResourceNotFound", "Not found.")
    }

    /// Two lists ("Zadania" — the default list — and "Zakupy ąę") with tasks, steps, links and an
    /// attachment.
    pub fn add_sample_data(&mut self) {
        let zadania = "AAMkADZhZG==";
        let zakupy = "AAMkADZak-_x";
        self.lists = vec![
            obj(vec![
                ("id", s(zadania)),
                ("displayName", s("Zadania")),
                ("isOwner", Value::Bool(true)),
                ("isShared", Value::Bool(false)),
                ("wellknownListName", s("defaultList")),
            ]),
            obj(vec![
                ("id", s(zakupy)),
                ("displayName", s("Zakupy ąę")),
                ("isOwner", Value::Bool(true)),
                ("isShared", Value::Bool(true)),
                ("wellknownListName", s("none")),
            ]),
        ];
        self.tasks.insert(
            zadania.to_owned(),
            vec![
                obj(vec![
                    ("id", s("t1==")),
                    ("title", s("Zadzwonić do pani Józefy")),
                    ("status", s("notStarted")),
                    ("importance", s("high")),
                    ("isReminderOn", Value::Bool(true)),
                    ("reminderDateTime", date_time("2026-10-27T07:00:00.0000000")),
                    ("dueDateTime", date_time("2026-10-26T23:00:00.0000000")),
                    ("createdDateTime", s("2026-10-20T08:12:33.1234567Z")),
                    ("hasAttachments", Value::Bool(true)),
                    (
                        "body",
                        object(vec![
                            ("content", s("Numer w notesie — źródło: ąćęłńóśźż")),
                            ("contentType", s("text")),
                        ]),
                    ),
                ]),
                obj(vec![
                    ("id", s("t2")),
                    ("title", s("Podlać kwiaty")),
                    ("status", s("inProgress")),
                    ("importance", s("normal")),
                    ("isReminderOn", Value::Bool(false)),
                    ("hasAttachments", Value::Bool(false)),
                    ("dueDateTime", date_time("2026-10-30T23:00:00.0000000")),
                    (
                        "recurrence",
                        object(vec![
                            (
                                "pattern",
                                object(vec![
                                    ("type", s("weekly")),
                                    ("interval", n(1)),
                                    ("daysOfWeek", Value::Array(vec![s("saturday")])),
                                ]),
                            ),
                            (
                                "range",
                                object(vec![("type", s("noEnd")), ("startDate", s("2026-10-31"))]),
                            ),
                        ]),
                    ),
                ]),
                obj(vec![
                    ("id", s("t3")),
                    ("title", s("Oddać książkę")),
                    ("status", s("completed")),
                    ("importance", s("normal")),
                    ("hasAttachments", Value::Bool(false)),
                    (
                        "completedDateTime",
                        date_time("2026-10-25T10:00:00.0000000"),
                    ),
                ]),
            ],
        );
        self.tasks.insert(
            zakupy.to_owned(),
            vec![obj(vec![
                ("id", s("t4")),
                ("title", s("Chleb")),
                ("status", s("notStarted")),
                ("importance", s("low")),
                ("hasAttachments", Value::Bool(false)),
            ])],
        );
        self.checklist_items.insert(
            "t1==".to_owned(),
            vec![
                object(vec![
                    ("displayName", s("Znaleźć numer")),
                    ("isChecked", Value::Bool(true)),
                ]),
                object(vec![
                    ("displayName", s("Umówić się")),
                    ("isChecked", Value::Bool(false)),
                ]),
            ],
        );
        self.linked_resources.insert(
            "t1==".to_owned(),
            vec![object(vec![
                ("webUrl", s("https://example.com/kontakt")),
                ("displayName", s("Kontakt")),
                ("applicationName", s("Edge")),
            ])],
        );
        self.attachments.insert(
            "t1==".to_owned(),
            vec![object(vec![
                ("@odata.type", s("#microsoft.graph.taskFileAttachment")),
                ("id", s("att-1")),
                ("name", s("notatka.txt")),
                ("contentType", s("text/plain")),
                ("size", n(12)),
                (
                    "contentBytes",
                    s(&brulion_qt::base64::encode("źdźbło".as_bytes())),
                ),
            ])],
        );
    }
}

/// The fake behind the host's HTTP, with the state the tests read and set.
#[derive(Debug, Clone)]
pub struct FakeMicrosoft {
    state: Arc<Mutex<Ms>>,
}

impl FakeMicrosoft {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(Ms::default())),
        }
    }

    pub fn with_sample_data() -> Self {
        let ms = Self::new();
        ms.with(Ms::add_sample_data);
        ms
    }

    /// Reads or changes the state.
    pub fn with<R>(&self, f: impl FnOnce(&mut Ms) -> R) -> R {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn access_token(&self) -> String {
        self.with(|ms| ms.access_token.clone())
    }

    pub fn client_id(&self) -> String {
        self.with(|ms| ms.client_id.clone())
    }

    pub fn polls(&self) -> i32 {
        self.with(|ms| ms.polls)
    }

    /// The host's HTTP, answered by this fake.
    pub fn http(&self) -> FakeHttp {
        let state = Arc::clone(&self.state);
        FakeHttp::new(move |request| {
            state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .answer(request)
        })
    }
}

impl Default for FakeMicrosoft {
    fn default() -> Self {
        Self::new()
    }
}

/// Requests to Graph among `sent`.
pub fn graph_requests(http: &FakeHttp) -> usize {
    http.sent()
        .iter()
        .filter(|r| r.url.starts_with("https://graph.microsoft.com/"))
        .count()
}

/// Requests whose address, percent-decoded, contains `part`.
pub fn requests_matching(http: &FakeHttp, part: &str) -> usize {
    http.sent()
        .iter()
        .filter(|r| percent_decoded(&r.url).contains(part))
        .count()
}

pub fn clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        jiff::civil::date(2026, 10, 27).at(10, 0, 0, 0),
        1_793_095_200_000, // 2026-10-27 10:00 UTC
    ))
}

/// Pump, answer, collect: until nothing is on its way and no timer is waiting.
pub fn drive_login(
    login: &mut DeviceCodeLogin,
    http: &FakeHttp,
    clock: &FixedClock,
) -> Vec<LoginEvent> {
    let mut events = Vec::new();
    for _ in 0..100_000 {
        if !step_login(login, http, clock, &mut events) {
            return events;
        }
    }
    panic!("the sign-in does not end");
}

/// One round of [`drive_login`]; false when it was idle.
pub fn step_login(
    login: &mut DeviceCodeLogin,
    http: &FakeHttp,
    clock: &FixedClock,
    events: &mut Vec<LoginEvent>,
) -> bool {
    login.pump(http);
    let answered = http.run_pending();
    events.extend(login.take_events());
    match login.take_timer() {
        Some(timer) => {
            clock.advance(timer.after_ms);
            login.timer_fired(timer.ticket);
            true
        }
        None => answered > 0,
    }
}

pub fn drive_download(download: &mut TodoDownload, http: &FakeHttp) -> Vec<DownloadEvent> {
    let mut events = Vec::new();
    for _ in 0..200_000 {
        if !step_download(download, http, &mut events) {
            return events;
        }
    }
    panic!("the download does not end");
}

/// One round of [`drive_download`]; false when it was idle.
pub fn step_download(
    download: &mut TodoDownload,
    http: &FakeHttp,
    events: &mut Vec<DownloadEvent>,
) -> bool {
    download.pump(http);
    let answered = http.run_pending();
    events.extend(download.take_events());
    let timers = download.take_timers();
    for timer in &timers {
        download.timer_fired(timer.ticket);
    }
    answered > 0 || !timers.is_empty()
}
