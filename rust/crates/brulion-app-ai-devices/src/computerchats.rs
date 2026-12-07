//! `computerchats.{h,cpp}`: multi-host live conversation polling and steering (`ComputerChats`).
//!
//! Follows the conversations of one or more paired computers (and devices relayed through them)
//! via long-poll `GET chats`, fetches conversation pages when a remote computer is ahead of this
//! device's local copy, and forwards `send`, `stop`, `answer`, `set_option`, `resume`, and `start`
//! requests.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_acp::{
    RemoteChat, RemoteChatDetail, RemoteChatPartner, RemoteChats, RemoteError, RemoteErrorKind,
    RemotePicture, SendMode, device_address, device_of, fetch_remote_chat_page, fetch_remote_chats,
    host_address_of, normalize_remote_base, post_remote_chat, send_remote_chat,
    start_remote_thread,
};
use brulion_chat::parse as parse_chat;
use brulion_host::{Clock, Http};
use brulion_qt::eq_ignoring_case;
use brulion_qtjson::Object;
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::unicode::to_lower;

/// Default long-poll wait duration in seconds (`ComputerChats::WaitSeconds`).
pub const WAIT_SECONDS: i32 = 25;
/// Shortest wait between two long polls (`MinPollGapMs`).
pub const MIN_POLL_GAP_MS: u64 = 250;

/// One paired computer (or relayed device) to follow (`ComputerChats::Computer`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Computer {
    pub url: String,
    pub token: String,
    pub host: String,
}

/// One remote conversation annotated with the computer running it (`ComputerChats::Chat`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Chat {
    pub row: RemoteChat,
    pub url: String,
    pub host: String,
}

/// Events emitted by [`ComputerChats`] (the C++ signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComputerChatsEvent {
    Changed,
    ChatChanged(String),
    PageChanged(String),
}

/// Callback reporting an action error (`""` on success).
pub type Done = Box<dyn FnOnce(String)>;
/// Callback reporting an action's raw error and translated words.
pub type SendDone = Box<dyn FnOnce(RemoteError, String)>;
/// Callback reporting a newly started thread's path and error words (`""` on success).
pub type StartDone = Box<dyn FnOnce(String, String)>;
/// Returns how many messages this device's local copy of `path` has.
pub type LocalMessagesFn = Rc<dyn Fn(&str) -> i32>;

/// Normalizes a computer URL while preserving a `#device=<id>` fragment if present.
pub fn normalize_computer_url(url: &str) -> String {
    let given = Url::new(url);
    let host_str = host_address_of(&given).to_display_string();
    let host = normalize_remote_base(&host_str);
    if !host.is_valid() {
        return String::new();
    }
    device_address(&host, &device_of(&given)).to_display_string()
}

#[derive(Debug, Clone, Default)]
struct CachedPage {
    text: String,
    messages: i32,
}

#[derive(Debug)]
struct Poll {
    computer: Computer,
    revision: i64,
    asking: bool,
    quick: bool,
    generation: i32,
    attached: bool,
    gone: bool,
    failures: i32,
    retry_at_ms: Option<u64>,
    last_ok_ms: Option<u64>,
    rows: Vec<RemoteChat>,
    detail: Option<RemoteChatDetail>,
    agents: Vec<RemoteChatPartner>,
    pages: HashMap<String, CachedPage>,
    fetching: HashSet<String>,
}

impl Poll {
    fn new(computer: Computer) -> Self {
        Self {
            computer,
            revision: -1,
            asking: false,
            quick: false,
            generation: 0,
            attached: false,
            gone: false,
            failures: 0,
            retry_at_ms: None,
            last_ok_ms: None,
            rows: Vec::new(),
            detail: None,
            agents: Vec::new(),
            pages: HashMap::new(),
            fetching: HashSet::new(),
        }
    }

    fn host_name(&self) -> String {
        if self.computer.host.is_empty() {
            Url::new(&self.computer.url).host()
        } else {
            self.computer.host.clone()
        }
    }
}

struct State {
    http: Rc<dyn Http>,
    clock: Arc<dyn Clock>,
    polls: Vec<Poll>,
    watched: String,
    active: bool,
    network_retry_ms: u64,
    app_retry_ms: u64,
    old_retry_ms: u64,
    stale_ms: u64,
    local_messages: Option<LocalMessagesFn>,
    events: Vec<ComputerChatsEvent>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("polls", &self.polls.len())
            .field("watched", &self.watched)
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}

impl State {
    fn poll_index(&self, url: &str) -> Option<usize> {
        let base = normalize_computer_url(url);
        self.polls.iter().position(|p| p.computer.url == base)
    }

    fn poll_listing_index(&self, path: &str) -> Option<usize> {
        if path.is_empty() {
            return None;
        }
        self.polls
            .iter()
            .position(|p| p.rows.iter().any(|c| eq_ignoring_case(&c.path, path)))
    }

    fn forget_at(&mut self, index: usize) {
        let p = &mut self.polls[index];
        let mut paths: Vec<String> = p.rows.iter().map(|c| c.path.clone()).collect();
        if let Some(detail) = &p.detail
            && !paths.contains(&detail.path)
        {
            paths.push(detail.path.clone());
        }
        p.rows.clear();
        p.detail = None;
        p.revision = -1;
        if paths.is_empty() {
            return;
        }
        self.events.push(ComputerChatsEvent::Changed);
        for path in paths {
            self.events.push(ComputerChatsEvent::ChatChanged(path));
        }
    }

    fn local_count(&self, path: &str) -> i32 {
        self.local_messages.as_ref().map_or(0, |f| f(path))
    }
}

/// Multi-host remote conversations controller (`brulion::shell::ComputerChats`).
#[derive(Debug)]
pub struct ComputerChats {
    state: Rc<RefCell<State>>,
}

impl ComputerChats {
    pub fn new(http: Rc<dyn Http>, clock: Arc<dyn Clock>) -> Self {
        Self {
            state: Rc::new(RefCell::new(State {
                http,
                clock,
                polls: Vec::new(),
                watched: String::new(),
                active: true,
                network_retry_ms: 5_000,
                app_retry_ms: 60_000,
                old_retry_ms: 10 * 60_000,
                stale_ms: 60_000,
                local_messages: None,
                events: Vec::new(),
            })),
        }
    }

    /// Overrides retry and staleness timings (milliseconds) — mainly for tests.
    pub fn set_retry_delays(&mut self, network_ms: u64, app_ms: u64, old_ms: u64, stale_ms: u64) {
        let mut s = self.state.borrow_mut();
        s.network_retry_ms = network_ms.max(1);
        s.app_retry_ms = app_ms.max(1);
        s.old_retry_ms = old_ms.max(1);
        s.stale_ms = stale_ms;
    }

    /// Sets the callback reporting how many messages this device has locally for a path.
    pub fn set_local_messages(&mut self, local: Option<LocalMessagesFn>) {
        self.state.borrow_mut().local_messages = local;
    }

    /// Replaces the list of computers to poll (order preserved; duplicates and invalid entries dropped).
    pub fn set_computers(&mut self, computers: Vec<Computer>) {
        let mut clean: Vec<Computer> = Vec::new();
        for mut c in computers {
            c.url = normalize_computer_url(&c.url);
            if c.url.is_empty() || c.token.is_empty() || clean.iter().any(|o| o.url == c.url) {
                continue;
            }
            clean.push(c);
        }

        let urls_to_ask: Vec<String> = {
            let mut s = self.state.borrow_mut();
            let current: Vec<Computer> = s.polls.iter().map(|p| p.computer.clone()).collect();
            if clean == current {
                return;
            }
            let mut lost = false;
            let mut i = s.polls.len();
            while i > 0 {
                i -= 1;
                if clean.contains(&s.polls[i].computer) {
                    continue;
                }
                lost = lost || !s.polls[i].rows.is_empty();
                s.forget_at(i);
                s.polls.remove(i);
            }
            for c in &clean {
                if s.polls.iter().all(|p| p.computer.url != c.url) {
                    s.polls.push(Poll::new(c.clone()));
                }
            }
            s.polls.sort_by_key(|p| {
                clean
                    .iter()
                    .position(|c| c.url == p.computer.url)
                    .unwrap_or(usize::MAX)
            });
            if lost {
                s.events.push(ComputerChatsEvent::Changed);
            }
            s.polls.iter().map(|p| p.computer.url.clone()).collect()
        };

        for url in urls_to_ask {
            Self::ask_url(&self.state, &url);
        }
    }

    pub fn computers(&self) -> Vec<Computer> {
        self.state
            .borrow()
            .polls
            .iter()
            .map(|p| p.computer.clone())
            .collect()
    }

    pub fn active(&self) -> bool {
        self.state.borrow().active
    }

    /// Enables or pauses long polling. Resuming starts any poll without a pending retry timer.
    pub fn set_active(&mut self, active: bool) {
        let urls_to_ask: Vec<String> = {
            let mut s = self.state.borrow_mut();
            if s.active == active {
                return;
            }
            s.active = active;
            if !active {
                return;
            }
            s.polls
                .iter()
                .filter(|p| p.retry_at_ms.is_none())
                .map(|p| p.computer.url.clone())
                .collect()
        };
        for url in urls_to_ask {
            Self::ask_url(&self.state, &url);
        }
    }

    pub fn watched(&self) -> String {
        self.state.borrow().watched.clone()
    }

    /// Follows live detail of `path` (`""` stops following).
    pub fn watch(&mut self, path: &str) {
        let ask_now_url: Option<String> = {
            let mut s = self.state.borrow_mut();
            if eq_ignoring_case(path, &s.watched) {
                s.watched = path.to_owned();
                return;
            }
            s.watched = path.to_owned();
            if let Some(listed_path) = s.polls.iter().find_map(|p| {
                p.rows
                    .iter()
                    .find(|c| eq_ignoring_case(&c.path, path))
                    .map(|c| c.path.clone())
            }) {
                s.watched = listed_path;
            }
            let mut cleared = Vec::new();
            for p in &mut s.polls {
                if let Some(detail) = &p.detail
                    && !eq_ignoring_case(&detail.path, path)
                {
                    cleared.push(detail.path.clone());
                    p.detail = None;
                }
            }
            for was in cleared {
                s.events.push(ComputerChatsEvent::ChatChanged(was));
            }
            s.poll_listing_index(path)
                .map(|idx| s.polls[idx].computer.url.clone())
        };
        if let Some(url) = ask_now_url {
            Self::ask_now_url(&self.state, &url);
        }
    }

    /// Earliest pending retry deadline in monotonic milliseconds (`None` if no timer is armed).
    pub fn next_timer_ms(&self) -> Option<u64> {
        self.state
            .borrow()
            .polls
            .iter()
            .filter_map(|p| p.retry_at_ms)
            .min()
    }

    /// Fires every retry timer whose deadline has passed according to `clock.monotonic_ms()`.
    pub fn run_timers(&mut self) {
        let now = self.state.borrow().clock.monotonic_ms();
        let due: Vec<String> = {
            let mut s = self.state.borrow_mut();
            let mut out = Vec::new();
            for p in &mut s.polls {
                if let Some(at) = p.retry_at_ms
                    && now >= at
                {
                    p.retry_at_ms = None;
                    out.push(p.computer.url.clone());
                }
            }
            out
        };
        for url in due {
            Self::ask_url(&self.state, &url);
        }
    }

    /// Drains all events emitted since the last call, in order.
    pub fn take_events(&mut self) -> Vec<ComputerChatsEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    pub fn find(&self, path: &str) -> Option<Chat> {
        if path.is_empty() {
            return None;
        }
        let s = self.state.borrow();
        for p in &s.polls {
            for c in &p.rows {
                if eq_ignoring_case(&c.path, path) {
                    return Some(Chat {
                        row: c.clone(),
                        url: p.computer.url.clone(),
                        host: p.host_name(),
                    });
                }
            }
        }
        None
    }

    pub fn detail(&self, path: &str) -> Option<RemoteChatDetail> {
        if path.is_empty() {
            return None;
        }
        let s = self.state.borrow();
        let idx = s.poll_listing_index(path)?;
        let detail = s.polls[idx].detail.as_ref()?;
        if eq_ignoring_case(&detail.path, path) {
            Some(detail.clone())
        } else {
            None
        }
    }

    pub fn page(&self, path: &str) -> String {
        let key = to_lower(path);
        let s = self.state.borrow();
        let local = s.local_count(path);
        for p in &s.polls {
            if let Some(page) = p.pages.get(&key)
                && page.messages > local
            {
                return page.text.clone();
            }
        }
        String::new()
    }

    pub fn page_messages(&self, path: &str) -> i32 {
        let key = to_lower(path);
        let s = self.state.borrow();
        let mut n = 0;
        for p in &s.polls {
            if let Some(page) = p.pages.get(&key) {
                n = n.max(page.messages);
            }
        }
        n
    }

    pub fn chats(&self) -> Vec<Chat> {
        let s = self.state.borrow();
        let mut out: Vec<Chat> = Vec::new();
        for p in &s.polls {
            for c in &p.rows {
                if out.iter().any(|o| eq_ignoring_case(&o.row.path, &c.path)) {
                    continue;
                }
                out.push(Chat {
                    row: c.clone(),
                    url: p.computer.url.clone(),
                    host: p.host_name(),
                });
            }
        }
        out.sort_by_key(|c| if c.row.active() { 0u8 } else { 1u8 });
        out
    }

    pub fn attached(&self, url: &str) -> bool {
        let s = self.state.borrow();
        s.poll_index(url).is_some_and(|idx| s.polls[idx].attached)
    }

    pub fn agents_of(&self, url: &str) -> Vec<RemoteChatPartner> {
        let s = self.state.borrow();
        s.poll_index(url)
            .map(|idx| s.polls[idx].agents.clone())
            .unwrap_or_default()
    }

    pub fn computer_of(&self, path: &str) -> Option<Computer> {
        let s = self.state.borrow();
        s.poll_listing_index(path)
            .map(|idx| s.polls[idx].computer.clone())
    }

    /// Sends a message to the computer currently running `path`.
    pub fn send(
        &self,
        path: &str,
        text: &str,
        pictures: &[RemotePicture],
        mode: SendMode,
        done: Done,
    ) {
        let url = {
            let s = self.state.borrow();
            s.poll_listing_index(path)
                .map(|idx| s.polls[idx].computer.url.clone())
        };
        let Some(url) = url else {
            done(tr!(
                "brulion::shell::ComputerChats",
                "This conversation does not run on another computer now."
            ));
            return;
        };
        self.send_to(
            &url,
            path,
            text,
            pictures,
            mode,
            Box::new(move |_, words| done(words)),
        );
    }

    /// Sends a message to `path` on a specific paired computer `url`.
    pub fn send_to(
        &self,
        url: &str,
        path: &str,
        text: &str,
        pictures: &[RemotePicture],
        mode: SendMode,
        done: SendDone,
    ) {
        let target = {
            let s = self.state.borrow();
            s.poll_index(url).map(|idx| {
                let p = &s.polls[idx];
                (
                    Rc::clone(&s.http),
                    p.computer.url.clone(),
                    p.computer.token.clone(),
                    p.host_name(),
                )
            })
        };
        let Some((http, base, token, host)) = target else {
            let err = RemoteError::new(RemoteErrorKind::Refused, 0, "not_paired", "");
            done(
                err,
                tr!(
                    "brulion::shell::ComputerChats",
                    "This device is not paired with that computer."
                ),
            );
            return;
        };
        let weak = Rc::downgrade(&self.state);
        let base_url = Url::new(&base);
        let base_cb = base.clone();
        send_remote_chat(
            &*http,
            &base_url,
            &token,
            path,
            text,
            mode,
            pictures,
            Box::new(move |error| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                let words = error_text(&host, &error);
                done(error, words);
                Self::ask_now_url(&state_rc, &base_cb);
            }),
        );
    }

    fn act(&self, path: &str, endpoint: &str, body: &Object, done: Done) {
        let target = {
            let s = self.state.borrow();
            s.poll_listing_index(path).map(|idx| {
                let p = &s.polls[idx];
                (
                    Rc::clone(&s.http),
                    p.computer.url.clone(),
                    p.computer.token.clone(),
                    p.host_name(),
                )
            })
        };
        let Some((http, url, token, host)) = target else {
            done(tr!(
                "brulion::shell::ComputerChats",
                "This conversation does not run on another computer now."
            ));
            return;
        };
        let weak = Rc::downgrade(&self.state);
        let base_url = Url::new(&url);
        let url_cb = url.clone();
        post_remote_chat(
            &*http,
            &base_url,
            &token,
            endpoint,
            body,
            Box::new(move |error| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                done(error_text(&host, &error));
                Self::ask_now_url(&state_rc, &url_cb);
            }),
        );
    }

    pub fn stop(&self, path: &str, done: Done) {
        let mut body = Object::new();
        body.insert("path", path);
        self.act(path, "chats/stop", &body, done);
    }

    pub fn answer(&self, path: &str, option: &str, done: Done) {
        let mut body = Object::new();
        body.insert("path", path);
        body.insert("option", option);
        self.act(path, "chats/answer", &body, done);
    }

    pub fn set_option(&self, path: &str, option: &str, value: &str, done: Done) {
        let mut body = Object::new();
        body.insert("path", path);
        body.insert("option", option);
        body.insert("value", value);
        self.act(path, "chats/option", &body, done);
    }

    pub fn resume(&self, path: &str, done: Done) {
        let mut body = Object::new();
        body.insert("path", path);
        self.act(path, "chats/resume", &body, done);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        url: &str,
        project: &str,
        text: &str,
        partner: &str,
        worktree: &str,
        branch: &str,
        pictures: &[RemotePicture],
        done: StartDone,
    ) {
        let target = {
            let s = self.state.borrow();
            s.poll_index(url).map(|idx| {
                let p = &s.polls[idx];
                (
                    Rc::clone(&s.http),
                    p.computer.url.clone(),
                    p.computer.token.clone(),
                    p.host_name(),
                )
            })
        };
        let Some((http, base, token, host)) = target else {
            done(
                String::new(),
                tr!(
                    "brulion::shell::ComputerChats",
                    "This device is not paired with that computer."
                ),
            );
            return;
        };
        let weak = Rc::downgrade(&self.state);
        let base_url = Url::new(&base);
        let base_cb = base.clone();
        start_remote_thread(
            &*http,
            &base_url,
            &token,
            project,
            text,
            partner,
            worktree,
            branch,
            pictures,
            Box::new(move |path, error| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                done(path, error_text(&host, &error));
                Self::ask_now_url(&state_rc, &base_cb);
            }),
        );
    }

    fn ask_url(state_rc: &Rc<RefCell<State>>, url: &str) {
        let req = {
            let mut s = state_rc.borrow_mut();
            if !s.active {
                return;
            }
            let Some(idx) = s.poll_index(url) else {
                return;
            };
            let lists = s.poll_listing_index(&s.watched) == Some(idx);
            let watched = if lists {
                s.watched.clone()
            } else {
                String::new()
            };
            let http = Rc::clone(&s.http);
            let p = &mut s.polls[idx];
            if p.asking || p.gone || p.retry_at_ms.is_some() {
                return;
            }
            p.asking = true;
            (
                http,
                p.computer.url.clone(),
                p.computer.token.clone(),
                p.revision,
                p.generation,
                watched,
            )
        };
        let (http, base, token, since, generation, watched) = req;
        let weak: Weak<RefCell<State>> = Rc::downgrade(state_rc);
        let base_url = Url::new(&base);
        let url_cb = base.clone();
        fetch_remote_chats(
            &*http,
            &base_url,
            &token,
            since,
            WAIT_SECONDS,
            &watched,
            Box::new(move |chats, error| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                {
                    let mut s = state_rc.borrow_mut();
                    let Some(idx) = s.poll_index(&url_cb) else {
                        return;
                    };
                    if s.polls[idx].generation != generation {
                        return;
                    }
                    s.polls[idx].asking = false;
                    if !error.failed() && chats.revision < since {
                        s.polls[idx].revision = -1;
                    }
                }
                Self::received(&state_rc, &url_cb, chats, error, false);
            }),
            "",
        );
    }

    fn ask_now_url(state_rc: &Rc<RefCell<State>>, url: &str) {
        let req = {
            let mut s = state_rc.borrow_mut();
            let Some(idx) = s.poll_index(url) else {
                return;
            };
            let watched = s.watched.clone();
            let http = Rc::clone(&s.http);
            let p = &mut s.polls[idx];
            if p.quick || p.gone {
                return;
            }
            p.quick = true;
            (
                http,
                p.computer.url.clone(),
                p.computer.token.clone(),
                p.generation,
                watched,
            )
        };
        let (http, base, token, generation, watched) = req;
        let weak: Weak<RefCell<State>> = Rc::downgrade(state_rc);
        let base_url = Url::new(&base);
        let url_cb = base.clone();
        fetch_remote_chats(
            &*http,
            &base_url,
            &token,
            -1,
            0,
            &watched,
            Box::new(move |chats, error| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                {
                    let mut s = state_rc.borrow_mut();
                    let Some(idx) = s.poll_index(&url_cb) else {
                        return;
                    };
                    if s.polls[idx].generation != generation {
                        return;
                    }
                    s.polls[idx].quick = false;
                }
                Self::received(&state_rc, &url_cb, chats, error, true);
            }),
            "",
        );
    }

    fn received(
        state_rc: &Rc<RefCell<State>>,
        url: &str,
        chats: RemoteChats,
        error: RemoteError,
        quick: bool,
    ) {
        if error.failed() {
            if !quick {
                Self::failed(state_rc, url, &error);
            }
            return;
        }
        let mut ask_now = false;
        let mut pages_to_fetch: Vec<String> = Vec::new();
        {
            let mut s = state_rc.borrow_mut();
            let now_mono = s.clock.monotonic_ms();
            let Some(idx) = s.poll_index(url) else {
                return;
            };
            s.polls[idx].failures = 0;
            s.polls[idx].last_ok_ms = Some(now_mono);
            s.polls[idx].attached = true;
            if chats.revision >= s.polls[idx].revision {
                let (newly, fetch) = Self::apply_inner(&mut s, idx, chats, true);
                ask_now = newly;
                pages_to_fetch = fetch;
            }
            if !quick {
                s.polls[idx].retry_at_ms = Some(now_mono.saturating_add(MIN_POLL_GAP_MS));
            }
        }
        if ask_now {
            Self::ask_now_url(state_rc, url);
        }
        for path in pages_to_fetch {
            Self::fetch_page_url(state_rc, url, &path);
        }
    }

    fn failed(state_rc: &Rc<RefCell<State>>, url: &str, error: &RemoteError) {
        let mut s = state_rc.borrow_mut();
        let now_mono = s.clock.monotonic_ms();
        let Some(idx) = s.poll_index(url) else {
            return;
        };
        let network_retry = s.network_retry_ms;
        let app_retry = s.app_retry_ms;
        let old_retry = s.old_retry_ms;
        let stale_ms = s.stale_ms;
        let mut wait = network_retry;
        let drop_state: bool;

        if error.kind == RemoteErrorKind::Unauthorized {
            s.polls[idx].gone = true;
            drop_state = true;
        } else if error.kind == RemoteErrorKind::Refused && error.status == 404 {
            drop_state = true;
            wait = old_retry;
        } else if error.code == "app_unavailable"
            || (error.kind == RemoteErrorKind::Server && error.status == 503)
        {
            drop_state = true;
            wait = app_retry;
        } else {
            s.polls[idx].failures += 1;
            let shift = (s.polls[idx].failures - 1).min(4) as u32;
            wait =
                (network_retry.saturating_mul(1u64 << shift)).min(network_retry.saturating_mul(12));
            drop_state = match s.polls[idx].last_ok_ms {
                None => true,
                Some(last) => now_mono.saturating_sub(last) >= stale_ms,
            };
        }

        if drop_state {
            s.polls[idx].attached = false;
            s.forget_at(idx);
        }
        if !s.polls[idx].gone {
            s.polls[idx].retry_at_ms = Some(now_mono.saturating_add(wait));
        }
    }

    fn apply_inner(
        s: &mut State,
        idx: usize,
        chats: RemoteChats,
        with_detail: bool,
    ) -> (bool, Vec<String>) {
        let watched = s.watched.clone();
        let was_listing_watched = s.poll_listing_index(&watched) == Some(idx);

        let mut touched: Vec<String> = Vec::new();
        let mut push_touched = |path: &str| {
            if !touched.iter().any(|p| p == path) {
                touched.push(path.to_owned());
            }
        };

        let mut before: HashMap<String, RemoteChat> = HashMap::new();
        for c in &s.polls[idx].rows {
            before.insert(to_lower(&c.path), c.clone());
        }
        let mut list_changed = before.len() != chats.chats.len();
        let mut changed_rows: Vec<(String, i32)> = Vec::new();
        for c in &chats.chats {
            let k = to_lower(&c.path);
            let same = before.get(&k).is_some_and(|prev| prev == c);
            if !same {
                push_touched(&c.path);
                list_changed = true;
                changed_rows.push((c.path.clone(), c.messages));
            }
            before.remove(&k);
        }
        for gone in before.values() {
            push_touched(&gone.path);
        }

        let newly_listed = !watched.is_empty()
            && !was_listing_watched
            && chats
                .chats
                .iter()
                .any(|c| eq_ignoring_case(&c.path, &watched));

        s.polls[idx].revision = chats.revision;
        s.polls[idx].rows = chats.chats;
        if chats.agents != s.polls[idx].agents {
            s.polls[idx].agents = chats.agents;
            list_changed = true;
        }

        let detail_messages = s.polls[idx].detail.as_ref().map_or(-1, |d| d.messages);
        if with_detail {
            let incoming = chats.detail.clone();
            let mut detail = incoming.clone();
            if let Some(d) = &detail
                && !eq_ignoring_case(&d.path, &watched)
            {
                detail = None;
            }
            if let Some(d) = detail {
                if s.polls[idx].detail.as_ref() != Some(&d) {
                    push_touched(&d.path);
                    s.polls[idx].detail = Some(d);
                }
            } else if incoming.is_some()
                && let Some(prev) = s.polls[idx].detail.take()
            {
                push_touched(&prev.path);
            }
        }

        let mut pages_to_fetch: Vec<String> = Vec::new();
        let mut check_page = |s: &State, path: &str, messages: i32| {
            let local = s.local_count(path);
            let known = s.polls[idx]
                .pages
                .get(&to_lower(path))
                .map_or(0, |p| p.messages);
            if messages > local.max(known)
                && !pages_to_fetch.iter().any(|p| eq_ignoring_case(p, path))
            {
                pages_to_fetch.push(path.to_owned());
            }
        };
        for (path, messages) in &changed_rows {
            check_page(s, path, *messages);
        }
        if let Some(detail) = &s.polls[idx].detail
            && detail.messages != detail_messages
        {
            check_page(s, &detail.path, detail.messages);
        }

        if list_changed {
            s.events.push(ComputerChatsEvent::Changed);
        }
        for path in touched {
            s.events.push(ComputerChatsEvent::ChatChanged(path));
        }
        (newly_listed, pages_to_fetch)
    }

    fn fetch_page_url(state_rc: &Rc<RefCell<State>>, url: &str, path: &str) {
        let key = to_lower(path);
        let req = {
            let mut s = state_rc.borrow_mut();
            let Some(idx) = s.poll_index(url) else {
                return;
            };
            let http = Rc::clone(&s.http);
            let p = &mut s.polls[idx];
            if p.fetching.contains(&key) || !device_of(&Url::new(&p.computer.url)).is_empty() {
                return;
            }
            p.fetching.insert(key.clone());
            (
                http,
                p.computer.url.clone(),
                p.computer.token.clone(),
                p.generation,
            )
        };
        let (http, base, token, generation) = req;
        let weak = Rc::downgrade(state_rc);
        let base_url = Url::new(&base);
        let url_cb = base.clone();
        let path_cb = path.to_owned();
        fetch_remote_chat_page(
            &*http,
            &base_url,
            &token,
            path,
            Box::new(move |text, error| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                let refetch = {
                    let mut s = state_rc.borrow_mut();
                    let Some(idx) = s.poll_index(&url_cb) else {
                        return;
                    };
                    if s.polls[idx].generation != generation {
                        return;
                    }
                    s.polls[idx].fetching.remove(&key);
                    if error.failed() {
                        return;
                    }
                    let messages = parse_chat(&text).messages.len() as i32;
                    let changed = s.polls[idx]
                        .pages
                        .get(&key)
                        .is_none_or(|prev| prev.text != text);
                    if !changed {
                        return;
                    }
                    s.polls[idx]
                        .pages
                        .insert(key.clone(), CachedPage { text, messages });
                    s.events
                        .push(ComputerChatsEvent::PageChanged(path_cb.clone()));
                    let local = s.local_count(&path_cb);
                    s.polls[idx]
                        .rows
                        .iter()
                        .find(|c| eq_ignoring_case(&c.path, &path_cb))
                        .and_then(|c| {
                            if c.messages > local.max(messages) {
                                Some(c.path.clone())
                            } else {
                                None
                            }
                        })
                };
                if let Some(again) = refetch {
                    Self::fetch_page_url(&state_rc, &url_cb, &again);
                }
            }),
        );
    }
}

/// Human-readable message for a scope refusal (`ComputerChats::scopeText`).
pub fn scope_text(host: &str, scope: &str) -> String {
    if scope == "see" {
        return tr!(
            "brulion::shell::ComputerChats",
            "This device may not see the threads of %1.",
            host
        );
    }
    if scope == "start" {
        return tr!(
            "brulion::shell::ComputerChats",
            "This device may not start threads on %1.",
            host
        );
    }
    tr!(
        "brulion::shell::ComputerChats",
        "This device may not steer the threads of %1.",
        host
    )
}

/// Human-readable message for a remote chat error (`ComputerChats::errorText`).
pub fn error_text(host: &str, error: &RemoteError) -> String {
    match error.kind {
        RemoteErrorKind::None => return String::new(),
        RemoteErrorKind::Network => {
            return tr!(
                "brulion::shell::ComputerChats",
                "%1 cannot be reached: %2",
                host,
                error.detail
            );
        }
        RemoteErrorKind::Unauthorized => {
            return tr!(
                "brulion::shell::ComputerChats",
                "This device is no longer paired with %1: pair it again in Settings → AI → AI agents.",
                host
            );
        }
        RemoteErrorKind::Version => {
            return tr!(
                "brulion::shell::ComputerChats",
                "%1 runs another version of Brulion: update Brulion there and here.",
                host
            );
        }
        RemoteErrorKind::Malformed => {
            return tr!(
                "brulion::shell::ComputerChats",
                "%1 gave an answer this device does not understand (%2).",
                host,
                error.detail
            );
        }
        RemoteErrorKind::Refused | RemoteErrorKind::Server => {}
    }
    match error.code.as_str() {
        "app_unavailable" => tr!(
            "brulion::shell::ComputerChats",
            "Brulion does not run on %1 now, or it does not share its agents with this device.",
            host
        ),
        "no_question" => tr!(
            "brulion::shell::ComputerChats",
            "The question on %1 was answered already.",
            host
        ),
        "busy" => tr!(
            "brulion::shell::ComputerChats",
            "Its turn on %1 is still running.",
            host
        ),
        "not_found" => tr!(
            "brulion::shell::ComputerChats",
            "%1 does not know this conversation (its notebook may not be this one).",
            host
        ),
        "not_held" => tr!(
            "brulion::shell::ComputerChats",
            "No messages wait on %1 any more.",
            host
        ),
        "device_asleep" => tr!(
            "brulion::shell::ComputerChats",
            "%1 did not answer: it may be asleep.",
            host
        ),
        "no_device" => tr!(
            "brulion::shell::ComputerChats",
            "%1 does not share its threads there any more.",
            host
        ),
        "scope" => scope_text(host, &error.detail),
        _ => {
            let reason = if error.detail.is_empty() {
                error.code.as_str()
            } else {
                error.detail.as_str()
            };
            tr!(
                "brulion::shell::ComputerChats",
                "%1 refused it: %2",
                host,
                reason
            )
        }
    }
}
