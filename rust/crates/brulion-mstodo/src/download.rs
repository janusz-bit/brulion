//! `download.h`, `download.cpp`: the download of the user's Microsoft To Do lists from Microsoft
//! Graph into the JSON bundle that the io module's "mstodo" importer reads — `GET
//! /v1.0/me/todo/lists`, every list's tasks (`$expand=checklistItems,linkedResources`; per-task
//! requests when Graph refuses the expansion or leaves it out), the attachments of tasks that
//! have some (within a size budget), `@odata.nextLink` paging (never to another host), Retry-After
//! on 429 / 503 / 504.
//!
//! [`TodoDownload`] is a state machine the host drives (R7), as [`crate::DeviceCodeLogin`]: the
//! requests one after another over the host's `Http` ([`TodoDownload::pump`]), the waits for
//! Retry-After as timers ([`TodoDownload::take_timers`], answered by
//! [`TodoDownload::timer_fired`]), the signals as [`DownloadEvent`]s
//! ([`TodoDownload::take_events`]). The C++'s continuations are the explicit state of the
//! requests on their way (what each answer is for) and of the jobs queued per list.
//!
//! Security: the access token stays in memory (registered with the event log's redaction while in
//! use) and is never written, logged or put into a message; only graph.microsoft.com is ever
//! contacted (paging links to other hosts are not followed).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use brulion_host::{Clock, Header, Http, HttpError, HttpRequest, HttpResult};
use brulion_log::{ScopedSecret, redact};
use brulion_qt::{
    bytes_to_i32, contains_ignoring_case, eq_ignoring_case, left, percent_encoded, simplified,
};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::strings::utf16_len;

use crate::wire::{Timer, Wire};

/// Microsoft Graph.
pub const GRAPH_HOST: &str = "graph.microsoft.com";

/// What a download may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadLimits {
    /// Attachments larger than this are left out (To Do itself takes up to 25 MB per file).
    pub max_attachment_bytes: i64,
    /// All attachments together; the rest are left out (with a warning).
    pub max_total_attachment_bytes: i64,
    /// Tasks of all lists together; more are left out (the importer says the export is
    /// incomplete).
    pub max_tasks: i32,
    /// Retries of one request after 429 / 503 / 504 or a dropped connection.
    pub max_retries: i32,
    /// Longest wait for one Retry-After, in seconds.
    pub max_retry_after_seconds: i32,
    /// Time limit of one request in ms.
    pub timeout_ms: u32,
}

impl Default for DownloadLimits {
    fn default() -> Self {
        Self {
            max_attachment_bytes: 25 * 1024 * 1024,
            max_total_attachment_bytes: 100 * 1024 * 1024,
            max_tasks: 100_000,
            max_retries: 4,
            max_retry_after_seconds: 60,
            timeout_ms: 60_000,
        }
    }
}

/// What a download tells the host (the C++'s signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadEvent {
    /// `lists_done` of `lists` downloaded, `tasks` so far.
    Progress {
        lists_done: i32,
        lists: i32,
        tasks: i32,
    },
    /// The bundle (UTF-8 JSON) and what was left out (translated).
    Finished {
        bundle: Vec<u8>,
        warnings: Vec<String>,
    },
    /// "unauthorized" (sign-in expired or not accepted), "forbidden" (no Tasks.Read), "network",
    /// "throttled", "server", "no-mailbox"; `message` translated.
    Failed { code: String, message: String },
}

#[derive(Debug, Clone)]
struct ListData {
    list: Object,
    tasks: Vec<Object>,
    incomplete: bool,
}

/// What a collection of pages is for.
#[derive(Debug, Clone)]
enum Kind {
    Lists,
    Tasks {
        index: usize,
        expand: bool,
    },
    Relation {
        index: usize,
        task: usize,
        relation: &'static str,
    },
    AttachmentList {
        index: usize,
        task: usize,
        path: String,
    },
}

/// One task's attachments, downloaded one after another.
#[derive(Debug, Clone)]
struct Attachments {
    list: usize,
    task: usize,
    /// The task's, in Graph.
    path: String,
    /// Still to come.
    queue: VecDeque<Object>,
    kept: Vec<Value>,
}

/// What the answer of a request is for.
#[derive(Debug, Clone)]
enum Then {
    /// A page of a collection; the items of the pages so far.
    Collect { kind: Kind, items: Vec<Value> },
    /// One attachment, whole.
    Attachment(Box<Attachments>),
}

#[derive(Debug, Clone)]
struct Pending {
    url: String,
    attempt: u32,
    then: Then,
}

/// A task's steps, links or attachments to download, then the next job.
#[derive(Debug, Clone)]
enum Job {
    Relation {
        index: usize,
        task: usize,
        path: String,
        relation: &'static str,
    },
    Attachments {
        index: usize,
        task: usize,
        path: String,
    },
}

/// A request that got no 2xx answer.
#[derive(Debug, Clone, Default)]
struct Failed {
    /// 0: no answer.
    status: u16,
    timed_out: bool,
    body: Vec<u8>,
    retry_after: Option<String>,
}

fn failed_of(result: HttpResult) -> Failed {
    match result {
        Ok(response) => Failed {
            status: response.status,
            timed_out: false,
            retry_after: response.header("retry-after").map(str::to_owned),
            body: response.body,
        },
        Err(HttpError::Timeout) => Failed {
            timed_out: true,
            ..Failed::default()
        },
        Err(_) => Failed::default(),
    }
}

/// `id` as one percent-encoded path segment.
fn segment(id: &str) -> String {
    percent_encoded(id)
}

/// A Graph v1.0 address; `path` and `query` are already percent-encoded.
fn graph(path: &str, query: &str) -> String {
    let mut url = format!("https://{GRAPH_HOST}/v1.0{path}");
    if !query.is_empty() {
        url.push('?');
        url.push_str(query);
    }
    url
}

fn is_graph_url(url: &Url) -> bool {
    url.is_valid()
        && url.scheme() == "https"
        && eq_ignoring_case(&url.host(), GRAPH_HOST)
        && !url.has_user_info()
        && (url.port() == -1 || url.port() == 443)
}

/// Bytes a base64 text decodes to (about).
fn decoded_size(base64_length: i64) -> i64 {
    base64_length / 4 * 3
}

/// The size an attachment claims: 0 for none or a negative one, at most 1e15.
fn declared_size(attachment: &Object) -> i64 {
    let size = attachment.value("size").to_double();
    if size > 0.0 { size.min(1e15) as i64 } else { 0 }
}

/// Downloads everything: lists, tasks (with steps and links), attachments. Requests run one
/// after another. Ends in exactly one of [`DownloadEvent::Finished`] / [`DownloadEvent::Failed`]
/// per [`Self::start`] — none after [`Self::cancel`].
pub struct TodoDownload {
    clock: Arc<dyn Clock>,
    wire: Wire,
    limits: DownloadLimits,
    time_unit_ms: i64,
    token: String,
    secret: Option<ScopedSecret<'static>>,
    lists: Vec<ListData>,
    jobs: VecDeque<Job>,
    warnings: Vec<String>,
    task_count: i32,
    attachment_bytes: i64,
    active: bool,
    /// Graph accepts `$expand=checklistItems,linkedResources` on tasks.
    expand: bool,
    /// The list whose tasks are being downloaded.
    current_list: usize,
    next_tag: u64,
    pending: HashMap<u64, Pending>,
    requests: Vec<(u64, HttpRequest)>,
    /// Requests waiting for their Retry-After, by the timer's ticket.
    retries: HashMap<u64, Pending>,
    timers: Vec<Timer>,
    last_ticket: u64,
    events: Vec<DownloadEvent>,
}

impl std::fmt::Debug for TodoDownload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TodoDownload")
            .field("active", &self.active)
            .field("lists", &self.lists.len())
            .finish_non_exhaustive()
    }
}

impl TodoDownload {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            wire: Wire::default(),
            limits: DownloadLimits::default(),
            time_unit_ms: 1000,
            token: String::new(),
            secret: None,
            lists: Vec::new(),
            jobs: VecDeque::new(),
            warnings: Vec::new(),
            task_count: 0,
            attachment_bytes: 0,
            active: false,
            expand: true,
            current_list: 0,
            next_tag: 0,
            pending: HashMap::new(),
            requests: Vec::new(),
            retries: HashMap::new(),
            timers: Vec::new(),
            last_ticket: 0,
            events: Vec::new(),
        }
    }

    pub fn set_limits(&mut self, limits: DownloadLimits) {
        self.limits = limits;
    }

    /// Length of one second of Retry-After in ms (default 1000; tests).
    pub fn set_time_unit_ms(&mut self, ms: i64) {
        self.time_unit_ms = ms.max(1);
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// Start with an access token from [`crate::DeviceCodeLogin`] (cancels a running download).
    /// The token is kept in memory until the download ends.
    pub fn start(&mut self, access_token: &str) {
        self.cancel(); // also drops what an earlier download left
        self.token = access_token.to_owned();
        self.secret = Some(ScopedSecret::new(access_token));
        self.active = true;
        self.warnings.clear();
        self.task_count = 0;
        self.attachment_bytes = 0;
        self.expand = true;
        self.get(
            graph("/me/todo/lists", ""),
            Then::Collect {
                kind: Kind::Lists,
                items: Vec::new(),
            },
            0,
        );
    }

    /// Stops; no event follows. What was downloaded is dropped (the lists, the attachments).
    pub fn cancel(&mut self) {
        self.active = false;
        self.lists.clear();
        self.jobs.clear();
        self.token.clear();
        self.secret = None;
        self.pending.clear();
        self.requests.clear();
        self.retries.clear();
        self.timers.clear();
    }

    /// What happened since the last call (the signals).
    pub fn take_events(&mut self) -> Vec<DownloadEvent> {
        std::mem::take(&mut self.events)
    }

    /// The timers to start (each once): when one has run, [`Self::timer_fired`] with its ticket.
    pub fn take_timers(&mut self) -> Vec<Timer> {
        std::mem::take(&mut self.timers)
    }

    /// Takes the answers that came, then sends the requests queued over `http`. The host calls it
    /// after `start`, after every callback of `http` it ran and after a timer fired.
    pub fn pump(&mut self, http: &dyn Http) {
        for (tag, result) in self.wire.take() {
            self.handle_response(tag, result);
        }
        for (tag, request) in std::mem::take(&mut self.requests) {
            self.wire.send(http, tag, request);
        }
    }

    /// The requests queued (a host with another transport sends them itself and answers with
    /// [`Self::handle_response`] under the tag).
    pub fn take_requests(&mut self) -> Vec<(u64, HttpRequest)> {
        std::mem::take(&mut self.requests)
    }

    // ---- requests ---------------------------------------------------------------------------

    fn get(&mut self, url: String, then: Then, attempt: u32) {
        let mut request = HttpRequest::new("GET", url.as_str());
        request.headers = vec![
            Header::new("Authorization", format!("Bearer {}", self.token)),
            Header::new("Accept", "application/json"),
        ];
        request.timeout_ms = self.limits.timeout_ms;
        self.next_tag += 1;
        self.pending
            .insert(self.next_tag, Pending { url, attempt, then });
        self.requests.push((self.next_tag, request));
    }

    /// A Retry-After wait is over: the request goes out again.
    pub fn timer_fired(&mut self, ticket: u64) {
        if !self.active {
            return;
        }
        if let Some(p) = self.retries.remove(&ticket) {
            self.get(p.url, p.then, p.attempt);
        }
    }

    /// The answer to the request queued under `tag`; one of a download that was cancelled
    /// meanwhile is ignored.
    pub fn handle_response(&mut self, tag: u64, result: HttpResult) {
        if !self.active {
            return;
        }
        let Some(p) = self.pending.remove(&tag) else {
            return;
        };
        let page = match &result {
            Ok(response) if (200..300).contains(&response.status) => Some(parse(&response.body)),
            _ => None,
        };
        match page {
            Some(Ok(page)) if page.is_object() => self.page(p.then, &page),
            Some(_) => self.fail(
                "server",
                tr!(
                    "MsTodoMessages",
                    "Microsoft Graph sent an answer Brulion does not understand."
                ),
            ),
            None => self.unsuccessful(p, failed_of(result)),
        }
    }

    fn unsuccessful(&mut self, p: Pending, f: Failed) {
        let retry = matches!(f.status, 429 | 503 | 504) || (f.status == 0 && !f.timed_out);
        if retry && i64::from(p.attempt) < i64::from(self.limits.max_retries) {
            let numeric = f
                .retry_after
                .as_deref()
                .map(|v| v.trim().as_bytes())
                .and_then(bytes_to_i32)
                .filter(|&seconds| seconds >= 0);
            let seconds = numeric.unwrap_or(1 << p.attempt.min(30)); // 1, 2, 4, 8 s
            let seconds = seconds.clamp(1, self.limits.max_retry_after_seconds.max(1));
            self.last_ticket += 1;
            let ticket = self.last_ticket;
            self.timers.push(Timer {
                ticket,
                after_ms: i64::from(seconds) * self.time_unit_ms,
            });
            self.retries.insert(
                ticket,
                Pending {
                    attempt: p.attempt + 1,
                    ..p
                },
            );
            return;
        }
        self.failure(p.then, &f);
    }

    /// A page arrived: the collection goes on, or is complete.
    fn page(&mut self, then: Then, page: &Value) {
        match then {
            Then::Collect { kind, mut items } => {
                items.extend(page.get("value").items().iter().cloned());
                let next = page.get("@odata.nextLink").to_qstring();
                if next.is_empty() {
                    self.collected(kind, items, false);
                    return;
                }
                let url = Url::new(&next);
                if !is_graph_url(&url) || items.len() as i64 >= i64::from(self.limits.max_tasks) {
                    self.collected(kind, items, true); // never sent anywhere else
                    return;
                }
                self.get(url.to_encoded(), Then::Collect { kind, items }, 0);
            }
            Then::Attachment(mut a) => {
                self.keep(&mut a, page.clone());
                self.fetch_attachments(*a);
            }
        }
    }

    fn failure(&mut self, then: Then, f: &Failed) {
        match then {
            Then::Collect {
                kind: Kind::Lists, ..
            } => self.fail_with(f),
            Then::Collect {
                kind: Kind::Tasks { index, expand },
                ..
            } => {
                // Graph may refuse $expand on tasks: then steps and links come task by task.
                if expand && f.status == 400 {
                    self.expand = false;
                    self.fetch_tasks(index, false);
                } else if f.status == 404 {
                    // A list deleted meanwhile: the others still come.
                    self.warn(tr!("MsTodoMessages", "Not every list could be downloaded."));
                    self.fetch_list(index + 1);
                } else {
                    self.fail_with(f);
                }
            }
            Then::Collect { .. } => {
                if self.skipping(f, true) {
                    self.run_jobs();
                }
            }
            Then::Attachment(a) => {
                // A large file may take longer than the time limit on a slow line: only that
                // file is left out.
                if self.skipping(f, false) {
                    self.fetch_attachments(*a);
                }
            }
        }
    }

    /// A failed request for a step, link or attachment: a warning and on (true), unless it
    /// cannot succeed later either (no network — a timed-out request too, unless `timeout_fatal`
    /// is false —, sign-in expired, no permission), which fails the download (false).
    fn skipping(&mut self, f: &Failed, timeout_fatal: bool) -> bool {
        let lost = f.status == 0 && (timeout_fatal || !f.timed_out);
        if lost || f.status == 401 || f.status == 403 {
            self.fail_with(f);
            return false;
        }
        self.warn(tr!(
            "MsTodoMessages",
            "Some steps, links or attachments could not be downloaded."
        ));
        true
    }

    fn fail_with(&mut self, f: &Failed) {
        // Graph's error answer {"error": {"code", "message"}}; any other body gives the general
        // texts.
        let body = match parse(&f.body) {
            Ok(value) if value.is_object() => value,
            _ => Value::Undefined,
        };
        let error = body.get("error");
        let code = error.get("code").to_qstring();
        let status = f.status;
        if status == 0 {
            let message = if f.timed_out {
                tr!(
                    "MsTodoMessages",
                    "Microsoft Graph did not answer in time. Try again."
                )
            } else {
                tr!(
                    "MsTodoMessages",
                    "Microsoft Graph cannot be reached. Check the internet connection."
                )
            };
            self.fail("network", message);
        } else if status == 401 {
            self.fail(
                "unauthorized",
                tr!(
                    "MsTodoMessages",
                    "Microsoft did not accept the sign-in (it may have expired). Sign in again."
                ),
            );
        } else if status == 403 {
            self.fail(
                "forbidden",
                tr!(
                    "MsTodoMessages",
                    "Brulion may not read your tasks. Add the delegated permission \
                     Tasks.Read to the app registration and sign in again."
                ),
            );
        } else if contains_ignoring_case(&code, "Mailbox") {
            self.fail(
                "no-mailbox",
                tr!(
                    "MsTodoMessages",
                    "Microsoft To Do is not available for this account (it has no \
                     Exchange Online mailbox)."
                ),
            );
        } else if matches!(status, 429 | 503 | 504) {
            self.fail(
                "throttled",
                tr!(
                    "MsTodoMessages",
                    "Microsoft is limiting requests right now. Try again in a few minutes."
                ),
            );
        } else {
            let mut detail = left(&simplified(&error.get("message").to_qstring()), 300).to_owned();
            if detail.is_empty() {
                detail = code;
            }
            let message = if detail.is_empty() {
                tr!(
                    "MsTodoMessages",
                    "Microsoft Graph answered with an error (HTTP %1).",
                    status
                )
            } else {
                tr!(
                    "MsTodoMessages",
                    "Microsoft Graph answered with an error (HTTP %1): %2",
                    status,
                    detail
                )
            };
            self.fail("server", message);
        }
    }

    fn fail(&mut self, code: &str, message: String) {
        // Redacted while the token is still registered: cancel() forgets it.
        let text = redact(&message);
        self.cancel();
        self.events.push(DownloadEvent::Failed {
            code: code.to_owned(),
            message: text,
        });
    }

    fn warn(&mut self, message: String) {
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    // ---- the lists --------------------------------------------------------------------------

    /// A collection is complete (`incomplete`: a paging link was not followed, or the limit hit).
    fn collected(&mut self, kind: Kind, items: Vec<Value>, incomplete: bool) {
        match kind {
            Kind::Lists => {
                for v in &items {
                    if let Some(list) = v.as_object()
                        && !list.value("id").to_qstring().is_empty()
                    {
                        self.lists.push(ListData {
                            list: list.clone(),
                            tasks: Vec::new(),
                            incomplete: false,
                        });
                    }
                }
                if incomplete {
                    self.warn(tr!("MsTodoMessages", "Not every list could be downloaded."));
                }
                self.fetch_list(0);
            }
            Kind::Tasks { index, .. } => {
                let mut incomplete = incomplete;
                for v in &items {
                    let Some(task) = v.as_object() else {
                        continue;
                    };
                    if self.task_count >= self.limits.max_tasks {
                        incomplete = true;
                        break;
                    }
                    self.lists[index].tasks.push(task.clone());
                    self.task_count += 1;
                }
                self.lists[index].incomplete = incomplete;
                self.queue_task_details(index);
                self.run_jobs();
            }
            Kind::Relation {
                index,
                task,
                relation,
            } => {
                self.lists[index].tasks[task].insert(relation, Value::Array(items));
                self.run_jobs();
            }
            Kind::AttachmentList { index, task, path } => {
                let queue = items
                    .iter()
                    .filter_map(|v| v.as_object().cloned())
                    .collect::<VecDeque<_>>();
                self.fetch_attachments(Attachments {
                    list: index,
                    task,
                    path,
                    queue,
                    kept: Vec::new(),
                });
            }
        }
    }

    fn report_progress(&mut self, lists_done: usize) {
        self.events.push(DownloadEvent::Progress {
            lists_done: i32::try_from(lists_done).unwrap_or(i32::MAX),
            lists: i32::try_from(self.lists.len()).unwrap_or(i32::MAX),
            tasks: self.task_count,
        });
    }

    fn fetch_list(&mut self, index: usize) {
        if index >= self.lists.len() {
            self.finish();
        } else {
            self.report_progress(index);
            self.fetch_tasks(index, self.expand);
        }
    }

    fn fetch_tasks(&mut self, index: usize, expand: bool) {
        self.current_list = index;
        let id = self.lists[index].list.value("id").to_qstring();
        let path = format!("/me/todo/lists/{}/tasks", segment(&id));
        let query = if expand {
            "%24top=100&%24expand=checklistItems,linkedResources"
        } else {
            "%24top=100"
        };
        self.get(
            graph(&path, query),
            Then::Collect {
                kind: Kind::Tasks { index, expand },
                items: Vec::new(),
            },
            0,
        );
    }

    fn queue_task_details(&mut self, index: usize) {
        let list_path = format!(
            "/me/todo/lists/{}",
            segment(&self.lists[index].list.value("id").to_qstring())
        );
        for t in 0..self.lists[index].tasks.len() {
            let task = &self.lists[index].tasks[t];
            let id = task.value("id").to_qstring();
            if id.is_empty() {
                continue;
            }
            let task_path = format!("{list_path}/tasks/{}", segment(&id));
            // Without $expand (refused), or when Graph answered but left the expansion out (an
            // expanded collection is always there, if empty): task by task.
            let missing: Vec<&'static str> = ["checklistItems", "linkedResources"]
                .into_iter()
                .filter(|relation| !task.contains_key(relation))
                .collect();
            let attachments = task.value("hasAttachments").to_bool();
            for relation in missing {
                self.jobs.push_back(Job::Relation {
                    index,
                    task: t,
                    path: task_path.clone(),
                    relation,
                });
            }
            if attachments {
                self.jobs.push_back(Job::Attachments {
                    index,
                    task: t,
                    path: task_path,
                });
            }
        }
    }

    /// The next job of the list; with none left, on to the next list.
    fn run_jobs(&mut self) {
        if !self.active {
            return;
        }
        let Some(job) = self.jobs.pop_front() else {
            let next = self.current_list + 1;
            self.report_progress(next);
            self.fetch_list(next);
            return;
        };
        match job {
            Job::Relation {
                index,
                task,
                path,
                relation,
            } => self.get(
                graph(&format!("{path}/{relation}"), ""),
                Then::Collect {
                    kind: Kind::Relation {
                        index,
                        task,
                        relation,
                    },
                    items: Vec::new(),
                },
                0,
            ),
            Job::Attachments { index, task, path } => self.get(
                graph(&format!("{path}/attachments"), ""),
                Then::Collect {
                    kind: Kind::AttachmentList {
                        index,
                        task,
                        path: path.clone(),
                    },
                    items: Vec::new(),
                },
                0,
            ),
        }
    }

    // ---- the attachments --------------------------------------------------------------------

    /// Whether an attachment of `bytes` still fits the size budget (a warning when not).
    fn fits_budget(&mut self, bytes: i64) -> bool {
        if bytes > self.limits.max_attachment_bytes {
            self.warn(tr!(
                "MsTodoMessages",
                "Attachments larger than 25 MB were left out."
            ));
            return false;
        }
        if self.attachment_bytes + bytes > self.limits.max_total_attachment_bytes {
            self.warn(tr!(
                "MsTodoMessages",
                "Some attachments were left out: together they are too large to import at once."
            ));
            return false;
        }
        true
    }

    /// `full` (an attachment with its content) into the task's, when it fits the budget.
    fn keep(&mut self, a: &mut Attachments, full: Value) {
        let bytes = decoded_size(utf16_len(&full.get("contentBytes").to_qstring()) as i64);
        if self.fits_budget(bytes) {
            self.attachment_bytes += bytes;
            a.kept.push(full);
        }
    }

    /// One by one, each within the size budget. A loop (no recursion) over those that need no
    /// request: the stack stays flat however many a task has.
    fn fetch_attachments(&mut self, mut a: Attachments) {
        while let Some(attachment) = a.queue.pop_front() {
            if !self.fits_budget(declared_size(&attachment)) {
                continue;
            }
            if attachment.contains_key("contentBytes") {
                self.keep(&mut a, Value::Object(attachment));
                continue;
            }
            let id = attachment.value("id").to_qstring();
            if id.is_empty() {
                continue;
            }
            // A large file may take longer than the time limit on a slow line: only that file is
            // left out.
            let url = graph(&format!("{}/attachments/{}", a.path, segment(&id)), "");
            self.get(url, Then::Attachment(Box::new(a)), 0);
            return;
        }
        self.lists[a.list].tasks[a.task].insert("attachments", Value::Array(a.kept));
        self.run_jobs();
    }

    // ---- the end ----------------------------------------------------------------------------

    fn finish(&mut self) {
        let mut lists = Vec::new();
        for data in &self.lists {
            let mut list = data.list.clone();
            list.insert(
                "tasks",
                Value::Array(data.tasks.iter().cloned().map(Value::Object).collect()),
            );
            if data.incomplete {
                list.insert("tasks@odata.nextLink", "(not downloaded)");
            }
            lists.push(Value::Object(list));
        }
        let exported = jiff::Timestamp::from_second(self.clock.now_utc_ms().div_euclid(1000))
            .map(|t| t.to_string())
            .unwrap_or_default();
        let mut bundle = Object::new();
        bundle.insert("brulion", "mstodo-export");
        bundle.insert("version", 1);
        bundle.insert("exported", exported);
        bundle.insert("lists", Value::Array(lists));
        let warnings = self.warnings.clone();
        self.cancel(); // forgets the token and the lists
        self.events.push(DownloadEvent::Finished {
            bundle: to_json(&Value::Object(bundle), JsonFormat::Compact).into_bytes(),
            warnings,
        });
    }
}
