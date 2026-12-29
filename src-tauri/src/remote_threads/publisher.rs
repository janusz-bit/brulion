//! Device publisher runtime for publishing conversations and polling host inboxes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use brulion_acp::appchats::{MAX_REMOTE_PAGE_BYTES, RemoteChats};
use brulion_acp::isotime::iso_ms;
use brulion_acp::{
    DeviceKind, DevicePublication, INBOX_WAIT_SECONDS, MAX_INBOX_PAGE_RESULT_BYTES,
    MAX_INBOX_REQUESTS, MAX_INBOX_RESULT_BYTES, MAX_WATCHED, Scopes, device_kind_name,
    watched_from,
};
use brulion_ipc::protocol::control_error;
use brulion_qtjson::{Object as QtObject, Value as QtValue, parse as parse_qt_json};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};

use super::DEFAULT_ACTION_TIMEOUT_SECS;
use super::client_http::*;
use super::dto::is_published_device_id;
use super::host_chat::*;
use super::host_start_send::*;
use super::paths::*;
use crate::acp_agents::{AcpAgentsRuntime, build_no_redirect_http_client, chat_live_revision};
use crate::paths::PersistedAcpDevice;

// ---------------------------------------------------------------------------
// Publishing this device's conversations to its hosts (a phone: `POST devices/publish`,
// `GET devices/inbox?wait=`, `POST devices/done`)
// ---------------------------------------------------------------------------

/// Set to `1`, a computer publishes its conversations to the hosts it is paired with as a phone
/// always does (the desktop app's end-to-end tests; a computer that does not serve itself).
pub(super) const DEVICE_PUBLISH_VARIABLE: &str = "BRULION_DEVICE_PUBLISH";

/// When the publisher does what (docs/CODE.md "The user's devices and their threads", 3. and 4.).
#[derive(Debug, Clone, Copy)]
pub(super) struct PublisherTimings {
    /// Two publications are at least this far apart ("at most twice a second").
    pub(super) min_interval: Duration,
    /// Published again after this long with nothing changed (the host's `lastSeen`).
    pub(super) republish: Duration,
    /// A host that was not reached, or failed, is tried again after this.
    pub(super) retry: Duration,
    /// A host without the endpoints (an older one: 404) is tried again after this.
    pub(super) retry_old: Duration,
    /// The inbox's long poll (`wait=`).
    pub(super) inbox_wait_secs: u32,
    /// How often the conversations' revision is looked at.
    pub(super) tick: Duration,
    /// How often the paired hosts are read again (the app's state file, their tokens).
    pub(super) hosts_refresh: Duration,
}

impl Default for PublisherTimings {
    fn default() -> Self {
        Self {
            min_interval: Duration::from_millis(500),
            republish: Duration::from_secs(60),
            retry: Duration::from_secs(15),
            retry_old: Duration::from_secs(10 * 60),
            inbox_wait_secs: INBOX_WAIT_SECONDS.max(0) as u32,
            tick: Duration::from_millis(500),
            hosts_refresh: Duration::from_secs(10),
        }
    }
}

/// What the publisher needs of the app: the hosts it is paired with, its conversations as
/// `chatLive` gives them, and the handlers of what another device asks (`chatSend` …).
pub(super) trait PublisherApp: Send + Sync + 'static {
    fn hosts(&self) -> Vec<PersistedAcpDevice>;
    fn revision(&self) -> u64;
    fn live(&self, watch_path: Option<&str>) -> Value;
    fn call(&self, method: &str, params: &Value) -> Result<Value, (String, String)>;
}

pub(super) struct TauriPublisherApp<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> PublisherApp for TauriPublisherApp<R> {
    fn hosts(&self) -> Vec<PersistedAcpDevice> {
        self.app
            .try_state::<AcpAgentsRuntime>()
            .map(|acp| acp.paired_devices_raw())
            .unwrap_or_default()
    }

    fn revision(&self) -> u64 {
        chat_live_revision()
    }

    fn live(&self, watch_path: Option<&str>) -> Value {
        host_chat_live(&self.app, watch_path)
    }

    fn call(&self, method: &str, params: &Value) -> Result<Value, (String, String)> {
        match method {
            "chatRead" => host_chat_read(&self.app, params),
            "chatSend" => host_chat_send(&self.app, params),
            "chatStart" => host_chat_start(&self.app, params),
            "chatStop" => host_chat_stop(&self.app, params),
            "chatAnswer" => host_chat_answer(&self.app, params),
            "chatOption" => host_chat_option(&self.app, params),
            "chatResume" => host_chat_resume(&self.app, params),
            "chatDelete" => host_chat_delete(&self.app, params),
            "chatRename" => host_chat_rename(&self.app, params),
            _ => Err((
                control_error::NOT_FOUND.to_owned(),
                "No such request here".to_owned(),
            )),
        }
    }
}

pub(super) fn serde_to_qt_object(value: &Value) -> Option<QtObject> {
    let bytes = serde_json::to_vec(value).ok()?;
    match parse_qt_json(&bytes) {
        Ok(QtValue::Object(o)) => Some(o),
        _ => None,
    }
}

/// What this device publishes: its conversations (`chatLive`'s list), the full state of those
/// another device follows now (`watch`, as the host said last), and who may do what on them —
/// every device paired with that host, within what the host itself lets each do.
pub(super) fn build_device_publication(
    app: &dyn PublisherApp,
    kind: DeviceKind,
    watch: &[String],
) -> DevicePublication {
    let mut publication = DevicePublication {
        kind,
        ..DevicePublication::default()
    };
    publication.allow.insert("*".to_owned(), Scopes::ALL);
    if let Some(chats) =
        serde_to_qt_object(&app.live(None)).and_then(|o| RemoteChats::from_json(&o))
    {
        publication.chats = chats;
        publication.chats.detail = None;
    }
    for path in watch.iter().take(MAX_WATCHED) {
        let detail = serde_to_qt_object(&app.live(Some(path)))
            .and_then(|o| RemoteChats::from_json(&o))
            .and_then(|chats| chats.detail)
            .filter(|detail| detail.path.eq_ignore_ascii_case(path));
        if let Some(detail) = detail
            && !publication
                .details
                .iter()
                .any(|d| d.path.eq_ignore_ascii_case(&detail.path))
        {
            publication.details.push(detail);
        }
    }
    publication
}

/// What a host said to a request of the publisher.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum HostAnswer {
    /// 200: its JSON object.
    Ok(QtObject),
    /// 404: a host that does not list devices (an older one).
    Old,
    /// 401: this device is not paired there (any more), or its pairing ran out.
    Unpaired(String),
    /// Not reached, or anything else.
    Failed(String),
}

pub(super) fn host_answer(result: Result<(u16, Vec<u8>), String>) -> HostAnswer {
    match result {
        Ok((200, body)) => match parse_qt_json(&body) {
            Ok(QtValue::Object(o)) => HostAnswer::Ok(o),
            _ => HostAnswer::Failed("Invalid JSON from remote host".to_owned()),
        },
        Ok((401, body)) => HostAnswer::Unpaired(extract_api_error_message(401, &body).1),
        Ok((404, _)) => HostAnswer::Old,
        Ok((status, body)) => HostAnswer::Failed(extract_api_error_message(status, &body).1),
        Err(err) => HostAnswer::Failed(err),
    }
}

/// `POST devices/publish`.
pub(super) async fn publish_to_host(
    client: &tauri_plugin_http::reqwest::Client,
    host: &PersistedAcpDevice,
    publication: &DevicePublication,
) -> HostAnswer {
    let body = qt_to_serde(&QtValue::Object(publication.to_json()));
    let url = endpoint_url(&host.url, "devices/publish");
    host_answer(
        http_post_json_bounded(
            client,
            &url,
            &host.token,
            &body,
            DEFAULT_ACTION_TIMEOUT_SECS,
        )
        .await,
    )
}

/// `GET devices/inbox?wait=`: a long poll, answered at once when another device asks something
/// of this one or opens one of its conversations.
pub(super) async fn poll_host_inbox(
    client: &tauri_plugin_http::reqwest::Client,
    host: &PersistedAcpDevice,
    wait_secs: u32,
) -> HostAnswer {
    let url = endpoint_url(&host.url, &format!("devices/inbox?wait={wait_secs}"));
    host_answer(http_get_bounded(client, &url, &host.token, u64::from(wait_secs) + 10).await)
}

/// One thing another device asks of this one, as the host's inbox hands it over.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct InboxItem {
    pub(super) id: String,
    pub(super) endpoint: String,
    pub(super) body: Value,
}

/// The requests of an inbox answer: each with an id (so that every one of them is answered,
/// also one this version does not know), [`MAX_INBOX_REQUESTS`] at most.
pub(super) fn inbox_items(answer: &QtObject) -> Vec<InboxItem> {
    let mut out = Vec::new();
    for item in answer.value("requests").items() {
        if out.len() >= MAX_INBOX_REQUESTS {
            break;
        }
        let item = item.to_object();
        let id = item.value("id").to_qstring();
        if !is_published_device_id(&id) {
            continue;
        }
        out.push(InboxItem {
            id,
            endpoint: item.value("endpoint").to_qstring(),
            body: qt_to_serde(item.value("body")),
        });
    }
    out
}

/// The app's handler of a `chats/…` request another device sends through the host.
pub(super) fn inbox_method(endpoint: &str) -> Option<&'static str> {
    match endpoint {
        "chats/page" => Some("chatRead"),
        "chats/send" => Some("chatSend"),
        "chats/start" => Some("chatStart"),
        "chats/stop" => Some("chatStop"),
        "chats/answer" => Some("chatAnswer"),
        "chats/option" => Some("chatOption"),
        "chats/resume" => Some("chatResume"),
        "chats/delete" => Some("chatDelete"),
        "chats/rename" => Some("chatRename"),
        _ => None,
    }
}

/// What this device says to a request (`POST devices/done`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct InboxAnswer {
    pub(super) ok: bool,
    pub(super) code: String,
    pub(super) message: String,
    pub(super) result: Value,
}

impl InboxAnswer {
    fn refused(code: &str, message: &str) -> Self {
        Self {
            ok: false,
            code: code.to_owned(),
            message: message.to_owned(),
            result: Value::Null,
        }
    }
}

/// Runs what another device asked as if this device's own user had (the same handlers the
/// desktop app's `acp serve` reaches over its socket), and words the answer as a host words its
/// own app's: `{path, text}` for `chats/page`, otherwise the conversation's `path` and the
/// request's flag/title — never the full internal thread object.
///
/// `host`: the id of the host it came through.
pub(super) fn answer_inbox_request(
    app: &dyn PublisherApp,
    host: &str,
    item: &InboxItem,
) -> InboxAnswer {
    let Some(method) = inbox_method(&item.endpoint) else {
        return InboxAnswer::refused("not_found", "No such request here");
    };
    let mut params = item.body.clone();
    let Some(map) = params.as_object_mut() else {
        return InboxAnswer::refused("bad_request", "A JSON object is needed");
    };
    // Who asked is the host's to know (it checked what that device may do), and so is the
    // device's own id. A message's `id` is one of the device that asked, through this host.
    let from = map.remove("from");
    map.remove("device");
    if matches!(method, "chatSend" | "chatStart") && map.contains_key("id") {
        let from = from.as_ref().and_then(Value::as_str).unwrap_or_default();
        map.insert("from".to_owned(), Value::String(format!("{host}/{from}")));
    }
    match app.call(method, &params) {
        Ok(answered) => {
            let mut result = serde_json::Map::new();
            if item.endpoint == "chats/page" {
                if let Some(path) = answered.get("path").and_then(Value::as_str) {
                    result.insert("path".to_owned(), Value::String(path.to_owned()));
                }
                if let Some(text) = answered.get("text").and_then(Value::as_str) {
                    if text.len() > MAX_REMOTE_PAGE_BYTES {
                        return InboxAnswer::refused(
                            "too_large",
                            "Conversation transcript exceeds the relay page limit",
                        );
                    }
                    result.insert("text".to_owned(), Value::String(text.to_owned()));
                }
                let result_val = Value::Object(result);
                if serde_json::to_vec(&result_val)
                    .is_ok_and(|bytes| bytes.len() > MAX_INBOX_PAGE_RESULT_BYTES)
                {
                    return InboxAnswer::refused(
                        "too_large",
                        "Conversation transcript exceeds the relay page limit",
                    );
                }
                return InboxAnswer {
                    ok: true,
                    code: String::new(),
                    message: String::new(),
                    result: result_val,
                };
            } else {
                for key in ["path", "stopped", "answered", "resumed", "deleted", "title"] {
                    if let Some(value) = answered.get(key)
                        && (value.is_string() || value.is_boolean())
                    {
                        result.insert(key.to_owned(), value.clone());
                    }
                }
            }
            InboxAnswer {
                ok: true,
                code: String::new(),
                message: String::new(),
                result: Value::Object(result),
            }
        }
        Err((code, message)) => InboxAnswer::refused(&code, &message),
    }
}

/// `POST devices/done {id, ok, code?, message?, result?}`.
pub(super) async fn report_inbox_done(
    client: &tauri_plugin_http::reqwest::Client,
    host: &PersistedAcpDevice,
    id: &str,
    endpoint: &str,
    answer: &InboxAnswer,
) -> HostAnswer {
    let mut body = serde_json::Map::new();
    body.insert("id".to_owned(), Value::String(id.to_owned()));
    body.insert("ok".to_owned(), Value::Bool(answer.ok));
    let max_result_bytes = if endpoint == "chats/page" {
        MAX_INBOX_PAGE_RESULT_BYTES
    } else {
        MAX_INBOX_RESULT_BYTES
    };
    if !answer.ok {
        body.insert("code".to_owned(), Value::String(answer.code.clone()));
        body.insert("message".to_owned(), Value::String(answer.message.clone()));
    } else if answer.result.as_object().is_some_and(|o| !o.is_empty())
        && serde_json::to_vec(&answer.result).is_ok_and(|b| b.len() <= max_result_bytes)
    {
        body.insert("result".to_owned(), answer.result.clone());
    }
    let url = endpoint_url(&host.url, "devices/done");
    host_answer(
        http_post_json_bounded(
            client,
            &url,
            &host.token,
            &Value::Object(body),
            DEFAULT_ACTION_TIMEOUT_SECS,
        )
        .await,
    )
}

/// How publishing to one host goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PublishState {
    Connecting,
    Publishing,
    /// The host has no such endpoints (an older one).
    OldHost,
    /// The host refused this device: unpaired there, or its pairing ran out. Nothing more is
    /// sent to it until the device is paired again.
    Unpaired,
    /// Not reached; tried again.
    Offline,
}

impl PublishState {
    fn name(&self) -> &'static str {
        match self {
            PublishState::Connecting => "connecting",
            PublishState::Publishing => "publishing",
            PublishState::OldHost => "oldHost",
            PublishState::Unpaired => "unpaired",
            PublishState::Offline => "offline",
        }
    }
}

#[derive(Debug)]
pub(super) struct PublishStatus {
    state: PublishState,
    last_published_ms: Option<i64>,
    error: Option<String>,
}

#[derive(Debug, Default)]
pub(super) struct LinkSignal {
    /// Something changed that the host does not know yet.
    dirty: bool,
    stop: bool,
}

/// This device's connection to one host it publishes to.
pub(super) struct PublishLink {
    pub(super) host: PersistedAcpDevice,
    signal: Mutex<LinkSignal>,
    wake: Condvar,
    /// The conversations another device follows now, as the host said last.
    watch: Mutex<Vec<String>>,
    status: Mutex<PublishStatus>,
    inbox_running: AtomicBool,
}

impl PublishLink {
    pub(super) fn new(host: PersistedAcpDevice) -> Self {
        Self {
            host,
            signal: Mutex::new(LinkSignal::default()),
            wake: Condvar::new(),
            watch: Mutex::new(Vec::new()),
            status: Mutex::new(PublishStatus {
                state: PublishState::Connecting,
                last_published_ms: None,
                error: None,
            }),
            inbox_running: AtomicBool::new(false),
        }
    }

    fn stop(&self) {
        self.signal.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
        self.wake.notify_all();
    }

    fn stopped(&self) -> bool {
        self.signal.lock().unwrap_or_else(|e| e.into_inner()).stop
    }

    fn mark_dirty(&self) {
        self.signal.lock().unwrap_or_else(|e| e.into_inner()).dirty = true;
        self.wake.notify_all();
    }

    fn take_dirty(&self) {
        self.signal.lock().unwrap_or_else(|e| e.into_inner()).dirty = false;
    }

    /// Waits until something changed, at most `timeout`; `false` once the link is stopped.
    fn wait_changed(&self, timeout: Duration) -> bool {
        self.wait(timeout, true)
    }

    /// Waits `timeout` whatever changes meanwhile; `false` once the link is stopped.
    fn pause(&self, timeout: Duration) -> bool {
        self.wait(timeout, false)
    }

    fn wait(&self, timeout: Duration, until_dirty: bool) -> bool {
        let deadline = Instant::now() + timeout;
        let mut signal = self.signal.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if signal.stop {
                return false;
            }
            if until_dirty && signal.dirty {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            signal = self
                .wake
                .wait_timeout(signal, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn watch(&self) -> Vec<String> {
        self.watch.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// `true` when the host's `watch` is another than before (the details to publish change).
    fn set_watch(&self, watch: Vec<String>) -> bool {
        let mut current = self.watch.lock().unwrap_or_else(|e| e.into_inner());
        if *current == watch {
            return false;
        }
        *current = watch;
        true
    }

    fn set_state(&self, state: PublishState, error: Option<String>) {
        let mut status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if state == PublishState::Publishing {
            status.last_published_ms = Some(current_utc_ms());
        }
        status.state = state;
        status.error = error;
    }

    #[cfg(test)]
    pub(super) fn state(&self) -> PublishState {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .clone()
    }

    pub(super) fn dto(&self) -> DevicePublishLinkDto {
        let status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        DevicePublishLinkDto {
            device_id: self.host.id.clone(),
            name: self.host.name.clone(),
            state: status.state.name().to_owned(),
            watched: self.watch().len() as u32,
            last_published: status.last_published_ms.map(iso_ms),
            error: status.error.clone(),
        }
    }
}

/// Keeps one host's copy of this device's conversations current: publishes them, again whenever
/// they or what others follow change (at most every [`PublisherTimings::min_interval`]) and every
/// [`PublisherTimings::republish`]; starts the inbox's loop once the host took a publication.
pub(super) fn run_publish_loop(
    app: Arc<dyn PublisherApp>,
    link: Arc<PublishLink>,
    kind: DeviceKind,
    timings: PublisherTimings,
) {
    let Ok(client) = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS) else {
        link.set_state(PublishState::Offline, None);
        return;
    };
    let mut published_at: Option<Instant> = None;
    while !link.stopped() {
        if let Some(at) = published_at {
            let since = at.elapsed();
            if since < timings.min_interval && !link.pause(timings.min_interval - since) {
                break;
            }
        }
        link.take_dirty();
        let publication = build_device_publication(app.as_ref(), kind, &link.watch());
        let answer =
            tauri::async_runtime::block_on(publish_to_host(&client, &link.host, &publication));
        published_at = Some(Instant::now());
        if link.stopped() {
            break;
        }
        let go_on = match answer {
            HostAnswer::Ok(said) => {
                link.set_state(PublishState::Publishing, None);
                if link.set_watch(watched_from(&said)) {
                    // Someone opened (or left) a conversation: its details go out at once.
                    link.mark_dirty();
                }
                if !link.inbox_running.swap(true, Ordering::SeqCst) {
                    let (inbox_app, inbox_link) = (app.clone(), link.clone());
                    let spawned = std::thread::Builder::new()
                        .name("brulion-device-inbox".to_owned())
                        .spawn(move || run_inbox_loop(inbox_app, inbox_link, timings));
                    if spawned.is_err() {
                        link.inbox_running.store(false, Ordering::SeqCst);
                    }
                }
                link.wait_changed(timings.republish)
            }
            HostAnswer::Old => {
                link.set_state(PublishState::OldHost, None);
                link.pause(timings.retry_old)
            }
            HostAnswer::Unpaired(why) => {
                link.set_state(PublishState::Unpaired, Some(why));
                link.stop();
                false
            }
            HostAnswer::Failed(why) => {
                link.set_state(PublishState::Offline, Some(why));
                link.pause(timings.retry)
            }
        };
        if !go_on {
            break;
        }
    }
}

/// Takes what other devices ask of this one from the host's inbox, one long poll after another,
/// runs each request and tells the host what came of it.
pub(super) fn run_inbox_loop(
    app: Arc<dyn PublisherApp>,
    link: Arc<PublishLink>,
    timings: PublisherTimings,
) {
    let wait_secs = timings.inbox_wait_secs;
    let Ok(client) = build_no_redirect_http_client(5, u64::from(wait_secs) + 15) else {
        link.inbox_running.store(false, Ordering::SeqCst);
        return;
    };
    while !link.stopped() {
        let asked_at = Instant::now();
        let answer =
            tauri::async_runtime::block_on(poll_host_inbox(&client, &link.host, wait_secs));
        if link.stopped() {
            break;
        }
        let go_on = match answer {
            HostAnswer::Ok(said) => {
                if link.set_watch(watched_from(&said)) {
                    link.mark_dirty();
                }
                let items = inbox_items(&said);
                let idle = items.is_empty();
                for item in items {
                    let done = answer_inbox_request(app.as_ref(), &link.host.id, &item);
                    let _ = tauri::async_runtime::block_on(report_inbox_done(
                        &client,
                        &link.host,
                        &item.id,
                        &item.endpoint,
                        &done,
                    ));
                    // What it did shows in this device's conversations: published at once.
                    if item.endpoint != "chats/page" {
                        link.mark_dirty();
                    }
                }
                // A host that answers an empty poll at once is not asked in a tight loop.
                if idle && asked_at.elapsed() < Duration::from_millis(250) {
                    link.pause(Duration::from_millis(250))
                } else {
                    true
                }
            }
            HostAnswer::Unpaired(why) => {
                link.set_state(PublishState::Unpaired, Some(why));
                link.stop();
                false
            }
            HostAnswer::Old => link.pause(timings.retry_old),
            HostAnswer::Failed(_) => link.pause(timings.retry.min(Duration::from_secs(5))),
        };
        if !go_on {
            break;
        }
    }
    link.inbox_running.store(false, Ordering::SeqCst);
}

/// What the publisher's threads share with the app.
#[derive(Default)]
pub(super) struct PublisherShared {
    pub(super) enabled: AtomicBool,
    pub(super) stop: AtomicBool,
    pub(super) kind: Mutex<Option<DeviceKind>>,
    pub(super) links: Mutex<Vec<Arc<PublishLink>>>,
}

impl PublisherShared {
    pub(super) fn links(&self) -> Vec<Arc<PublishLink>> {
        self.links.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

pub(super) fn same_pairing(a: &PersistedAcpDevice, b: &PersistedAcpDevice) -> bool {
    a.id == b.id && a.url == b.url && a.token == b.token
}

/// One link per paired host: a host unpaired here (or paired anew: another token) loses its
/// link, a new one gets a link and its first publication.
pub(super) fn reconcile_publish_links(
    app: &Arc<dyn PublisherApp>,
    shared: &PublisherShared,
    kind: DeviceKind,
    timings: PublisherTimings,
) {
    let hosts: Vec<PersistedAcpDevice> = app
        .hosts()
        .into_iter()
        .filter(|h| !h.url.trim().is_empty() && !h.token.trim().is_empty())
        .collect();
    let mut links = shared.links.lock().unwrap_or_else(|e| e.into_inner());
    links.retain(|link| {
        let kept = hosts.iter().any(|h| same_pairing(h, &link.host));
        if !kept {
            link.stop();
        }
        kept
    });
    for host in hosts {
        if links.iter().any(|link| same_pairing(&host, &link.host)) {
            continue;
        }
        let link = Arc::new(PublishLink::new(host));
        let (loop_app, loop_link) = (app.clone(), link.clone());
        let spawned = std::thread::Builder::new()
            .name("brulion-device-publish".to_owned())
            .spawn(move || run_publish_loop(loop_app, loop_link, kind, timings));
        if spawned.is_ok() {
            links.push(link);
        }
    }
}

/// The publisher's own loop: follows the paired hosts and tells every link when this device's
/// conversations changed.
pub(super) fn run_device_publisher(
    app: Arc<dyn PublisherApp>,
    shared: Arc<PublisherShared>,
    kind: DeviceKind,
    timings: PublisherTimings,
) {
    let mut revision = app.revision();
    let mut hosts_read: Option<Instant> = None;
    while !shared.stop.load(Ordering::SeqCst) {
        if hosts_read.is_none_or(|at| at.elapsed() >= timings.hosts_refresh) {
            hosts_read = Some(Instant::now());
            reconcile_publish_links(&app, &shared, kind, timings);
        }
        let links = shared.links();
        let now = app.revision();
        if now != revision {
            revision = now;
            for link in &links {
                link.mark_dirty();
            }
        }
        // With no host to publish to there is nothing to follow closely.
        std::thread::sleep(if links.is_empty() {
            timings.hosts_refresh.min(Duration::from_secs(2))
        } else {
            timings.tick
        });
    }
    for link in shared.links() {
        link.stop();
    }
}

/// The app's device publisher (`start_device_publisher`), for `acp_device_publish_status`.
#[derive(Default)]
pub struct DevicePublisherRuntime {
    shared: Arc<PublisherShared>,
}

/// Whether this app publishes its conversations to the hosts it is paired with: a phone always
/// (it cannot serve), a computer only when asked to ([`DEVICE_PUBLISH_VARIABLE`]).
pub(super) fn device_publish_kind() -> Option<DeviceKind> {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return Some(DeviceKind::Phone);
    }
    std::env::var(DEVICE_PUBLISH_VARIABLE)
        .is_ok_and(|v| v.trim() == "1")
        .then_some(DeviceKind::Computer)
}

/// Starts publishing this device's conversations to every host it is paired with, for as long as
/// the app runs (a phone; see [`device_publish_kind`]). Called once the app's runtimes are
/// managed.
pub(crate) fn start_device_publisher<R: Runtime>(app: &AppHandle<R>) {
    let shared = Arc::new(PublisherShared::default());
    app.manage(DevicePublisherRuntime {
        shared: shared.clone(),
    });
    let Some(kind) = device_publish_kind() else {
        return;
    };
    shared.enabled.store(true, Ordering::SeqCst);
    *shared.kind.lock().unwrap_or_else(|e| e.into_inner()) = Some(kind);
    let publisher_app: Arc<dyn PublisherApp> = Arc::new(TauriPublisherApp { app: app.clone() });
    let spawned = std::thread::Builder::new()
        .name("brulion-device-publisher".to_owned())
        .spawn(move || {
            run_device_publisher(publisher_app, shared, kind, PublisherTimings::default());
        });
    if let Err(e) = spawned {
        log::warn!("cannot start the device publisher: {e}");
    }
}

/// How publishing this device's conversations to one paired host goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicePublishLinkDto {
    /// The paired host's id (`acp_devices_manage`'s).
    pub device_id: String,
    pub name: String,
    /// "connecting" | "publishing" | "oldHost" | "unpaired" | "offline".
    pub state: String,
    /// How many of this device's conversations another device follows there now.
    pub watched: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_published: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicePublishStatusDto {
    /// Whether this device publishes its conversations (a phone; a computer serves instead).
    pub enabled: bool,
    /// What it publishes as: "phone" or "computer" ("" when it does not publish).
    pub kind: String,
    pub links: Vec<DevicePublishLinkDto>,
}

/// Whether this device publishes its own conversations to the hosts it is paired with, and how
/// that goes per host (`POST /acp/v1/devices/publish`, `GET /acp/v1/devices/inbox`).
#[tauri::command]
pub async fn acp_device_publish_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<DevicePublishStatusDto, String> {
    let Some(runtime) = app.try_state::<DevicePublisherRuntime>() else {
        return Ok(DevicePublishStatusDto {
            enabled: false,
            kind: String::new(),
            links: Vec::new(),
        });
    };
    let shared = &runtime.shared;
    let kind = *shared.kind.lock().unwrap_or_else(|e| e.into_inner());
    Ok(DevicePublishStatusDto {
        enabled: shared.enabled.load(Ordering::SeqCst),
        kind: kind.map(device_kind_name).unwrap_or_default().to_owned(),
        links: shared.links().iter().map(|link| link.dto()).collect(),
    })
}
