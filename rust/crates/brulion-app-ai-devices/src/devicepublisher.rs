//! `devicepublisher.{h,cpp}`: device publication and inbox relay (`DevicePublisher`).
//!
//! Publishes this device's live conversations to every paired host (`POST devices/publish`),
//! long-polls each host's inbox (`GET devices/inbox`), dispatches incoming remote commands to the
//! app's chat handlers, and reports completion (`POST devices/done`).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_acp::{
    DeviceKind, DevicePublication, INBOX_WAIT_SECONDS, InboxRequest, MAX_WATCHED, RemoteChats,
    RemoteError, RemoteErrorKind, Scopes, fetch_inbox, publish_device, report_inbox_done,
};
use brulion_host::{Clock, Http};
use brulion_qt::eq_ignoring_case;
use brulion_qtjson::Object;
use brulion_qurl::Url;

use crate::deviceaccess::allow_for;

/// Default coalescing delay after a local change (`DevicePublisher::MinIntervalMs`).
pub const MIN_INTERVAL_MS: u64 = 250;
/// Default periodic republish interval (`DevicePublisher::RepublishMs`).
pub const REPUBLISH_MS: u64 = 60_000;
/// Default retry delay after a transient publish failure (`DevicePublisher::RetryMs`).
pub const RETRY_MS: u64 = 15_000;
/// Default backoff for an older host returning 404 (`DevicePublisher::RetryOldMs`).
pub const RETRY_OLD_MS: i64 = 10 * 60 * 1000;

/// One host this device publishes to (`DevicePublisher::Host`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PublisherHost {
    pub url: String,
    pub token: String,
}

/// Outcome of dispatching an inbox request (`DevicePublisher::Answer`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Answer {
    pub ok: bool,
    pub code: String,
    pub message: String,
    pub result: Object,
}

impl Answer {
    pub fn ok(result: Object) -> Self {
        Self {
            ok: true,
            code: String::new(),
            message: String::new(),
            result,
        }
    }

    pub fn err(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            code: code.into(),
            message: message.into(),
            result: Object::new(),
        }
    }
}

/// Returns the app's live-chats JSON snapshot (with optional watched conversation `path`).
pub type LiveFn = Rc<dyn Fn(&str) -> Object>;
/// Completion callback for an inbox command dispatch.
pub type AnswerCallback = Box<dyn FnOnce(Answer)>;
/// Dispatches an inbox method (`method`, `params`, completion callback).
pub type DispatchFn = Rc<dyn Fn(&str, Object, AnswerCallback)>;

#[derive(Debug)]
struct Link {
    host: PublisherHost,
    old: bool,
    old_retry_at_utc_ms: i64,
    retry_at_ms: Option<u64>,
    polling: bool,
    watch: Vec<String>,
}

struct State {
    http: Rc<dyn Http>,
    clock: Arc<dyn Clock>,
    links: Vec<Link>,
    kind: DeviceKind,
    live: Option<LiveFn>,
    dispatch: Option<DispatchFn>,
    allow: BTreeMap<String, Scopes>,
    active: bool,
    last_active: Option<i64>,
    min_interval_ms: u64,
    republish_ms: u64,
    retry_ms: u64,
    retry_old_ms: i64,
    soon_at_ms: Option<u64>,
    periodic_at_ms: Option<u64>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("links", &self.links.len())
            .field("kind", &self.kind)
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}

impl State {
    fn link_index(&self, url: &str) -> Option<usize> {
        self.links.iter().position(|l| l.host.url == url)
    }

    fn schedule_soon(&mut self) {
        if self.soon_at_ms.is_none() {
            self.soon_at_ms = Some(
                self.clock
                    .monotonic_ms()
                    .saturating_add(self.min_interval_ms),
            );
        }
    }

    fn set_watch(&mut self, index: usize, watch: Vec<String>) {
        if self.links[index].watch == watch {
            return;
        }
        self.links[index].watch = watch;
        self.schedule_soon();
    }

    fn publication(&self, host_url: &str) -> DevicePublication {
        let mut p = DevicePublication {
            kind: self.kind,
            active: self.active,
            last_active: self.last_active,
            allow: allow_for(&self.allow, host_url),
            ..DevicePublication::default()
        };
        if let Some(live) = &self.live {
            p.chats = RemoteChats::from_json(&live("")).unwrap_or_default();
            p.chats.detail = None;
            let mut followed: Vec<String> = Vec::new();
            for link in &self.links {
                for path in &link.watch {
                    if !followed.iter().any(|f| eq_ignoring_case(f, path))
                        && followed.len() < MAX_WATCHED
                    {
                        followed.push(path.clone());
                    }
                }
            }
            for path in &followed {
                if let Some(with) = RemoteChats::from_json(&live(path))
                    && let Some(detail) = with.detail
                    && eq_ignoring_case(&detail.path, path)
                {
                    p.details.push(detail);
                }
            }
        }
        p
    }
}

/// Maps an inbox endpoint to its local app method name (`DevicePublisher::methodFor`).
pub fn method_for(endpoint: &str) -> &'static str {
    match endpoint {
        "chats/send" => "chatSend",
        "chats/start" => "chatStart",
        "chats/stop" => "chatStop",
        "chats/answer" => "chatAnswer",
        "chats/option" => "chatOption",
        "chats/resume" => "chatResume",
        _ => "",
    }
}

/// Device publication and inbox controller (`brulion::shell::DevicePublisher`).
#[derive(Debug)]
pub struct DevicePublisher {
    state: Rc<RefCell<State>>,
}

impl DevicePublisher {
    pub fn new(http: Rc<dyn Http>, clock: Arc<dyn Clock>) -> Self {
        Self {
            state: Rc::new(RefCell::new(State {
                http,
                clock,
                links: Vec::new(),
                kind: DeviceKind::Phone,
                live: None,
                dispatch: None,
                allow: BTreeMap::new(),
                active: true,
                last_active: None,
                min_interval_ms: MIN_INTERVAL_MS,
                republish_ms: REPUBLISH_MS,
                retry_ms: RETRY_MS,
                retry_old_ms: RETRY_OLD_MS,
                soon_at_ms: None,
                periodic_at_ms: None,
            })),
        }
    }

    pub fn set_kind(&mut self, kind: DeviceKind) {
        self.state.borrow_mut().kind = kind;
    }

    pub fn set_live(&mut self, live: Option<LiveFn>) {
        self.state.borrow_mut().live = live;
    }

    pub fn set_dispatch(&mut self, dispatch: Option<DispatchFn>) {
        self.state.borrow_mut().dispatch = dispatch;
    }

    pub fn set_timings(
        &mut self,
        min_interval_ms: u64,
        republish_ms: u64,
        retry_ms: u64,
        retry_old_ms: i64,
    ) {
        let mut s = self.state.borrow_mut();
        s.min_interval_ms = min_interval_ms;
        s.republish_ms = republish_ms;
        s.retry_ms = retry_ms;
        s.retry_old_ms = retry_old_ms;
    }

    /// Updates the set of hosts this device publishes to, publishing immediately to newly added hosts.
    pub fn set_hosts(&mut self, hosts: Vec<PublisherHost>) {
        let added_urls: Vec<String> = {
            let mut s = self.state.borrow_mut();
            s.links.retain(|l| hosts.contains(&l.host));
            let mut added = Vec::new();
            for h in hosts {
                if s.link_index(&h.url).is_some() {
                    continue;
                }
                added.push(h.url.clone());
                s.links.push(Link {
                    host: h,
                    old: false,
                    old_retry_at_utc_ms: 0,
                    retry_at_ms: None,
                    polling: false,
                    watch: Vec::new(),
                });
            }
            if s.links.is_empty() {
                s.periodic_at_ms = None;
            } else if s.periodic_at_ms.is_none() {
                let now = s.clock.monotonic_ms();
                s.periodic_at_ms = Some(now.saturating_add(s.republish_ms));
            }
            added
        };
        for url in added_urls {
            Self::publish_url(&self.state, &url);
        }
    }

    pub fn set_allow(&mut self, allow: BTreeMap<String, Scopes>) {
        let mut s = self.state.borrow_mut();
        if s.allow == allow {
            return;
        }
        s.allow = allow;
        s.schedule_soon();
    }

    pub fn set_active(&mut self, active: bool, last_active: Option<i64>) {
        let mut s = self.state.borrow_mut();
        if s.active == active && s.last_active == last_active {
            return;
        }
        s.active = active;
        s.last_active = last_active;
        s.schedule_soon();
    }

    /// Marks local state dirty so a coalesced publication is sent after [`MIN_INTERVAL_MS`].
    pub fn changed(&mut self) {
        self.state.borrow_mut().schedule_soon();
    }

    /// Earliest pending timer deadline in monotonic milliseconds.
    pub fn next_timer_ms(&self) -> Option<u64> {
        let s = self.state.borrow();
        let mut earliest = s.soon_at_ms;
        if let Some(p) = s.periodic_at_ms {
            earliest = Some(earliest.map_or(p, |e| e.min(p)));
        }
        for l in &s.links {
            if let Some(r) = l.retry_at_ms {
                earliest = Some(earliest.map_or(r, |e| e.min(r)));
            }
        }
        earliest
    }

    /// Fires due coalesced, periodic, and retry timers according to `clock.monotonic_ms()`.
    pub fn run_timers(&mut self) {
        let now = self.state.borrow().clock.monotonic_ms();
        let mut publish_all = false;
        let mut retry_urls: Vec<String> = Vec::new();
        let all_urls: Vec<String> = {
            let mut s = self.state.borrow_mut();
            if let Some(at) = s.soon_at_ms
                && now >= at
            {
                s.soon_at_ms = None;
                publish_all = true;
            }
            if let Some(at) = s.periodic_at_ms
                && now >= at
            {
                s.periodic_at_ms = Some(now.saturating_add(s.republish_ms));
                publish_all = true;
            }
            for l in &mut s.links {
                if let Some(at) = l.retry_at_ms
                    && now >= at
                {
                    l.retry_at_ms = None;
                    retry_urls.push(l.host.url.clone());
                }
            }
            s.links.iter().map(|l| l.host.url.clone()).collect()
        };

        if publish_all {
            for url in &all_urls {
                Self::publish_url(&self.state, url);
            }
        }
        for url in retry_urls {
            if !publish_all {
                Self::publish_url(&self.state, &url);
            }
        }
    }

    fn publish_url(state_rc: &Rc<RefCell<State>>, url: &str) {
        let req = {
            let s = state_rc.borrow();
            let Some(idx) = s.link_index(url) else {
                return;
            };
            let l = &s.links[idx];
            if l.old && s.clock.now_utc_ms() < l.old_retry_at_utc_ms {
                return;
            }
            let pub_body = s.publication(&l.host.url);
            (
                Rc::clone(&s.http),
                l.host.url.clone(),
                l.host.token.clone(),
                pub_body,
            )
        };
        let (http, host_url, token, pub_body) = req;
        let weak: Weak<RefCell<State>> = Rc::downgrade(state_rc);
        let base = Url::new(&host_url);
        let url_cb = host_url.clone();
        publish_device(
            &*http,
            &base,
            &token,
            &pub_body,
            Box::new(move |watch, err| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                Self::on_published(&state_rc, &url_cb, watch, err);
            }),
        );
    }

    fn on_published(
        state_rc: &Rc<RefCell<State>>,
        url: &str,
        watch: Vec<String>,
        err: RemoteError,
    ) {
        let should_poll = {
            let mut s = state_rc.borrow_mut();
            let Some(idx) = s.link_index(url) else {
                return;
            };
            if err.status == 404 {
                let until = s.clock.now_utc_ms().saturating_add(s.retry_old_ms);
                s.links[idx].old = true;
                s.links[idx].old_retry_at_utc_ms = until;
                return;
            }
            s.links[idx].old = false;
            if err.failed() {
                let at = s.clock.monotonic_ms().saturating_add(s.retry_ms);
                s.links[idx].retry_at_ms = Some(at);
                return;
            }
            s.set_watch(idx, watch);
            !s.links[idx].polling
        };
        if should_poll {
            Self::poll_inbox(state_rc, url);
        }
    }

    fn poll_inbox(state_rc: &Rc<RefCell<State>>, url: &str) {
        let req = {
            let mut s = state_rc.borrow_mut();
            let Some(idx) = s.link_index(url) else {
                return;
            };
            s.links[idx].polling = true;
            (
                Rc::clone(&s.http),
                s.links[idx].host.url.clone(),
                s.links[idx].host.token.clone(),
            )
        };
        let (http, host_url, token) = req;
        let weak = Rc::downgrade(state_rc);
        let base = Url::new(&host_url);
        let url_cb = host_url.clone();
        fetch_inbox(
            &*http,
            &base,
            &token,
            INBOX_WAIT_SECONDS,
            Box::new(move |requests, watch, err| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                Self::on_polled(&state_rc, &url_cb, requests, watch, err);
            }),
        );
    }

    fn on_polled(
        state_rc: &Rc<RefCell<State>>,
        url: &str,
        requests: Vec<InboxRequest>,
        watch: Vec<String>,
        err: RemoteError,
    ) {
        {
            let mut s = state_rc.borrow_mut();
            let Some(idx) = s.link_index(url) else {
                return;
            };
            s.links[idx].polling = false;
            if err.failed() {
                return;
            }
            s.set_watch(idx, watch);
        }
        for req in requests {
            Self::handle_request(state_rc, url, req);
        }
        let poll_again = {
            let s = state_rc.borrow();
            s.link_index(url).is_some_and(|idx| !s.links[idx].polling)
        };
        if poll_again {
            Self::poll_inbox(state_rc, url);
        }
    }

    fn handle_request(state_rc: &Rc<RefCell<State>>, url: &str, request: InboxRequest) {
        let (http, host, dispatch) = {
            let s = state_rc.borrow();
            let Some(idx) = s.link_index(url) else {
                return;
            };
            (
                Rc::clone(&s.http),
                s.links[idx].host.clone(),
                s.dispatch.clone(),
            )
        };
        let method = method_for(&request.endpoint);
        let weak = Rc::downgrade(state_rc);
        let req_id = request.id.clone();

        let report = move |error: RemoteError, result: Object| {
            if weak.upgrade().is_none() {
                return;
            }
            let base = Url::new(&host.url);
            report_inbox_done(
                &*http,
                &base,
                &host.token,
                &req_id,
                &error,
                Box::new(|_| {}),
                &result,
            );
        };

        let Some(dispatch) = dispatch else {
            report(
                RemoteError::new(
                    RemoteErrorKind::Refused,
                    404,
                    "not_found",
                    "No such request here",
                ),
                Object::new(),
            );
            return;
        };
        if method.is_empty() {
            report(
                RemoteError::new(
                    RemoteErrorKind::Refused,
                    404,
                    "not_found",
                    "No such request here",
                ),
                Object::new(),
            );
            return;
        }

        let mut params = request.body;
        params.remove("from");
        dispatch(
            method,
            params,
            Box::new(move |answer| {
                if answer.ok {
                    report(RemoteError::default(), answer.result);
                } else {
                    report(
                        RemoteError::new(
                            RemoteErrorKind::Refused,
                            409,
                            &answer.code,
                            &answer.message,
                        ),
                        Object::new(),
                    );
                }
            }),
        );
    }
}
