//! Deterministic in-memory test doubles for [`CalendarsHost`], [`SchedulerTimers`],
//! [`CalendarFiles`], [`HttpTransport`], and [`StoreLocker`].

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::rc::Rc;

use brulion_caldav::files::{CalendarFiles, MemFiles};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::{Callback, LockAttempt, Post, StoreLocker, Task};
use brulion_sync::scheduler::SchedulerTimers;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::host::{CalendarsHost, WatchHandle, read_secret_file, write_secret_file};

/// Single-threaded virtual event loop and timer wheel implementing [`SchedulerTimers`].
#[derive(Clone)]
pub struct FakeClockTimers {
    inner: Rc<RefCell<TimersState>>,
}

struct TimersState {
    now_ms: i64,
    next_handle: i32,
    timers: BTreeMap<(i64, i32), Box<dyn FnOnce()>>,
    posts: VecDeque<Task>,
}

impl std::fmt::Debug for FakeClockTimers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let st = self.inner.borrow();
        f.debug_struct("FakeClockTimers")
            .field("now_ms", &st.now_ms)
            .field("pending_timers", &st.timers.len())
            .field("pending_posts", &st.posts.len())
            .finish()
    }
}

impl FakeClockTimers {
    /// Creates a timer wheel starting at `initial_now_ms` (ms since Unix epoch).
    pub fn new(initial_now_ms: i64) -> Self {
        Self {
            inner: Rc::new(RefCell::new(TimersState {
                now_ms: initial_now_ms,
                next_handle: 1,
                timers: BTreeMap::new(),
                posts: VecDeque::new(),
            })),
        }
    }

    /// Sets the virtual clock without firing timers.
    pub fn set_now_ms(&self, now_ms: i64) {
        self.inner.borrow_mut().now_ms = now_ms;
    }

    pub fn now_ms(&self) -> i64 {
        self.inner.borrow().now_ms
    }

    /// Posts a task onto the virtual event loop.
    pub fn post(&self, task: impl FnOnce() + 'static) {
        self.inner.borrow_mut().posts.push_back(Box::new(task));
    }

    /// Returns a [`Post`] handle wired to this event loop.
    pub fn post_fn(&self) -> Post {
        let me = self.clone();
        Rc::new(move |task| {
            me.inner.borrow_mut().posts.push_back(task);
        })
    }

    /// Number of currently armed timers.
    pub fn pending_timers(&self) -> usize {
        self.inner.borrow().timers.len()
    }

    /// Drains all posted tasks and any timers due at or before the current time.
    pub fn drain(&self) {
        let mut steps = 0usize;
        loop {
            let posted = self.inner.borrow_mut().posts.pop_front();
            if let Some(task) = posted {
                steps += 1;
                assert!(steps <= 50_000, "virtual event loop exceeded 50 000 turns");
                task();
                continue;
            }
            let due = {
                let mut st = self.inner.borrow_mut();
                let now = st.now_ms;
                let next_key = st
                    .timers
                    .keys()
                    .next()
                    .copied()
                    .filter(|&(at, _)| at <= now);
                next_key.and_then(|k| st.timers.remove(&k))
            };
            let Some(cb) = due else {
                break;
            };
            steps += 1;
            assert!(steps <= 50_000, "virtual event loop exceeded 50 000 turns");
            cb();
        }
    }

    /// Advances the virtual clock by `delta_ms` milliseconds, firing all timers due in chronological
    /// order and draining posted tasks after each one.
    pub fn advance(&self, delta_ms: i64) {
        let target = self.inner.borrow().now_ms + delta_ms.max(0);
        self.drain();
        let mut steps = 0usize;
        loop {
            let next = {
                let mut st = self.inner.borrow_mut();
                let next_key = st
                    .timers
                    .keys()
                    .next()
                    .copied()
                    .filter(|&(at, _)| at <= target);
                if let Some(key) = next_key {
                    st.now_ms = st.now_ms.max(key.0);
                    st.timers.remove(&key)
                } else {
                    st.now_ms = target;
                    None
                }
            };
            let Some(cb) = next else {
                break;
            };
            steps += 1;
            assert!(steps <= 50_000, "virtual timer wheel exceeded 50 000 steps");
            cb();
            self.drain();
        }
        self.drain();
    }
}

impl SchedulerTimers for FakeClockTimers {
    fn now(&self) -> i64 {
        self.inner.borrow().now_ms
    }

    fn start(&self, delay_ms: i64, callback: Box<dyn FnOnce()>) -> i32 {
        let mut st = self.inner.borrow_mut();
        let handle = st.next_handle;
        st.next_handle += 1;
        let fire_at = st.now_ms + delay_ms.max(0);
        st.timers.insert((fire_at, handle), callback);
        handle
    }

    fn cancel(&self, handle: i32) {
        let mut st = self.inner.borrow_mut();
        let key = st.timers.keys().copied().find(|&(_, h)| h == handle);
        if let Some(k) = key {
            st.timers.remove(&k);
        }
    }
}

struct WatcherEntry {
    id: u64,
    folder: String,
    callback: Rc<dyn Fn()>,
}

struct FakeWatchHandle {
    id: u64,
    watchers: Rc<RefCell<Vec<WatcherEntry>>>,
}

impl std::fmt::Debug for FakeWatchHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeWatchHandle")
            .field("id", &self.id)
            .finish()
    }
}

impl Drop for FakeWatchHandle {
    fn drop(&mut self) {
        self.watchers.borrow_mut().retain(|w| w.id != self.id);
    }
}

impl WatchHandle for FakeWatchHandle {}

/// In-memory [`CalendarFiles`] backed by [`MemFiles`] that triggers registered directory watchers
/// whenever a file is written into a watched folder.
pub struct NotifyingCalendarFiles {
    inner: MemFiles,
    watchers: Rc<RefCell<Vec<WatcherEntry>>>,
    next_watcher: Cell<u64>,
    post: Post,
}

impl std::fmt::Debug for NotifyingCalendarFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotifyingCalendarFiles")
            .field("files", &self.inner)
            .field("watcher_count", &self.watchers.borrow().len())
            .finish()
    }
}

impl NotifyingCalendarFiles {
    pub fn new(post: Post) -> Self {
        Self {
            inner: MemFiles::new(),
            watchers: Rc::new(RefCell::new(Vec::new())),
            next_watcher: Cell::new(1),
            post,
        }
    }

    pub fn set_fail_writes(&self, fail: bool) {
        self.inner.set_fail_writes(fail);
    }

    pub fn paths(&self) -> Vec<String> {
        self.inner.paths()
    }

    pub fn put(&self, path: &str, data: &[u8]) {
        self.inner.put(path, data);
        self.notify_parent(path);
    }

    pub fn has_folder(&self, folder: &str) -> bool {
        self.inner.has_folder(folder)
    }

    pub fn watched_folders(&self) -> Vec<String> {
        self.watchers
            .borrow()
            .iter()
            .map(|w| w.folder.clone())
            .collect()
    }

    pub fn watch(&self, folder: &str, on_changed: Box<dyn Fn()>) -> Box<dyn WatchHandle> {
        let id = self.next_watcher.get();
        self.next_watcher.set(id + 1);
        let cb: Rc<dyn Fn()> = Rc::from(on_changed);
        self.watchers.borrow_mut().push(WatcherEntry {
            id,
            folder: folder.to_owned(),
            callback: cb,
        });
        Box::new(FakeWatchHandle {
            id,
            watchers: Rc::clone(&self.watchers),
        })
    }

    fn notify_parent(&self, path: &str) {
        let Some(slash) = path.rfind('/') else {
            return;
        };
        let parent = &path[..slash];
        let callbacks: Vec<Rc<dyn Fn()>> = self
            .watchers
            .borrow()
            .iter()
            .filter(|w| w.folder == parent)
            .map(|w| Rc::clone(&w.callback))
            .collect();
        for cb in callbacks {
            (self.post)(Box::new(move || cb()));
        }
    }
}

impl CalendarFiles for NotifyingCalendarFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.inner.read(path)
    }

    fn size(&self, path: &str) -> Option<u64> {
        self.inner.size(path)
    }

    fn exists(&self, path: &str) -> bool {
        self.inner.exists(path)
    }

    fn make_private_folder(&self, folder: &str) -> bool {
        self.inner.make_private_folder(folder)
    }

    fn write_private(&self, path: &str, data: &[u8]) -> bool {
        let ok = self.inner.write_private(path, data);
        if ok {
            self.notify_parent(path);
        }
        ok
    }

    fn remove(&self, path: &str) {
        self.inner.remove(path);
    }

    fn list_json(&self, folder: &str) -> Vec<String> {
        self.inner.list_json(folder)
    }
}

/// In-memory inter-process lock double implementing [`StoreLocker`].
#[derive(Clone, Default)]
pub struct FakeLocker {
    held: Rc<RefCell<HashSet<String>>>,
}

impl std::fmt::Debug for FakeLocker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeLocker")
            .field("held", &self.held.borrow().len())
            .finish()
    }
}

struct FakeLockGuard {
    held: Rc<RefCell<HashSet<String>>>,
    path: String,
}

impl Drop for FakeLockGuard {
    fn drop(&mut self) {
        self.held.borrow_mut().remove(&self.path);
    }
}

impl FakeLocker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn try_lock(&self, path: &str) -> Option<Box<dyn std::any::Any>> {
        if self.held.borrow_mut().insert(path.to_owned()) {
            Some(Box::new(FakeLockGuard {
                held: Rc::clone(&self.held),
                path: path.to_owned(),
            }))
        } else {
            None
        }
    }

    pub fn locker(&self) -> StoreLocker {
        let me = self.clone();
        Rc::new(move |path| match me.try_lock(path) {
            Some(guard) => LockAttempt::Held(guard),
            None => LockAttempt::Busy,
        })
    }
}

/// In-memory ICS feed HTTP server implementing [`HttpTransport`] (mirrors `Feeds` in
/// `tst_workspace_calendars.cpp`).
pub struct FakeFeedTransport {
    timers: FakeClockTimers,
    body: RefCell<Vec<u8>>,
    status: Cell<i32>,
    etag: RefCell<String>,
    network_error: RefCell<String>,
    asked: Cell<usize>,
    last_url: RefCell<String>,
}

impl std::fmt::Debug for FakeFeedTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeFeedTransport")
            .field("status", &self.status.get())
            .field("asked", &self.asked.get())
            .finish()
    }
}

impl FakeFeedTransport {
    pub fn new(timers: FakeClockTimers) -> Self {
        Self {
            timers,
            body: RefCell::new(Vec::new()),
            status: Cell::new(200),
            etag: RefCell::new("\"f1\"".to_owned()),
            network_error: RefCell::new(String::new()),
            asked: Cell::new(0),
            last_url: RefCell::new(String::new()),
        }
    }

    pub fn set_body(&self, body: impl Into<Vec<u8>>) {
        *self.body.borrow_mut() = body.into();
    }

    pub fn set_status(&self, status: i32) {
        self.status.set(status);
    }

    pub fn set_etag(&self, etag: impl Into<String>) {
        *self.etag.borrow_mut() = etag.into();
    }

    pub fn set_network_error(&self, error: impl Into<String>) {
        *self.network_error.borrow_mut() = error.into();
    }

    pub fn asked(&self) -> usize {
        self.asked.get()
    }

    pub fn last_url(&self) -> String {
        self.last_url.borrow().clone()
    }
}

impl HttpTransport for FakeFeedTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        self.asked.set(self.asked.get() + 1);
        *self.last_url.borrow_mut() = request.url;
        let mut resp = TransportResponse {
            status: self.status.get(),
            body: self.body.borrow().clone(),
            network_error: self.network_error.borrow().clone(),
            ..TransportResponse::default()
        };
        let etag = self.etag.borrow().clone();
        if !etag.is_empty() && resp.status == 200 {
            resp.headers.insert("etag".to_owned(), etag);
        }
        self.timers.post(move || done(resp));
    }
}

/// Complete deterministic in-memory [`CalendarsHost`] for tests.
pub struct FakeCalendarsHost {
    timers: FakeClockTimers,
    files: Rc<NotifyingCalendarFiles>,
    locker: FakeLocker,
    zone: RefCell<Option<TimeZone>>,
    wall_clock: Cell<Option<Timestamp>>,
    online: Cell<bool>,
    fail_secret_writes: Cell<bool>,
    default_caldav: RefCell<Option<Rc<dyn HttpTransport>>>,
    default_feeds: RefCell<Option<Rc<dyn HttpTransport>>>,
}

impl std::fmt::Debug for FakeCalendarsHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeCalendarsHost")
            .field("timers", &self.timers)
            .field("online", &self.online.get())
            .field("fail_secret_writes", &self.fail_secret_writes.get())
            .finish_non_exhaustive()
    }
}

impl FakeCalendarsHost {
    /// Creates a fake host starting at `initial_now` in `zone`.
    pub fn new(initial_now: Timestamp, zone: Option<TimeZone>) -> Rc<Self> {
        let timers = FakeClockTimers::new(initial_now.as_millisecond());
        let files = Rc::new(NotifyingCalendarFiles::new(timers.post_fn()));
        Rc::new(Self {
            timers,
            files,
            locker: FakeLocker::new(),
            zone: RefCell::new(zone),
            wall_clock: Cell::new(None),
            online: Cell::new(true),
            fail_secret_writes: Cell::new(false),
            default_caldav: RefCell::new(None),
            default_feeds: RefCell::new(None),
        })
    }

    pub fn timers_wheel(&self) -> &FakeClockTimers {
        &self.timers
    }

    pub fn files(&self) -> &Rc<NotifyingCalendarFiles> {
        &self.files
    }

    pub fn fake_locker(&self) -> &FakeLocker {
        &self.locker
    }

    /// Pins [`CalendarsHost::now`] to a fixed timestamp (`None` follows the timer wheel's clock).
    pub fn set_fixed_wall_clock(&self, ts: Option<Timestamp>) {
        self.wall_clock.set(ts);
    }

    pub fn set_online(&self, online: bool) {
        self.online.set(online);
    }

    pub fn set_fail_secret_writes(&self, fail: bool) {
        self.fail_secret_writes.set(fail);
    }

    pub fn set_default_transports(
        &self,
        caldav: Option<Rc<dyn HttpTransport>>,
        feeds: Option<Rc<dyn HttpTransport>>,
    ) {
        *self.default_caldav.borrow_mut() = caldav;
        *self.default_feeds.borrow_mut() = feeds;
    }

    pub fn drain(&self) {
        self.timers.drain();
    }

    pub fn advance(&self, delta_ms: i64) {
        self.timers.advance(delta_ms);
    }
}

impl CalendarsHost for FakeCalendarsHost {
    fn calendar_files(&self) -> Rc<dyn CalendarFiles> {
        Rc::clone(&self.files) as Rc<dyn CalendarFiles>
    }

    fn post(&self) -> Post {
        self.timers.post_fn()
    }

    fn timers(&self) -> Rc<dyn SchedulerTimers> {
        Rc::new(self.timers.clone()) as Rc<dyn SchedulerTimers>
    }

    fn now(&self) -> Timestamp {
        self.wall_clock.get().unwrap_or_else(|| {
            Timestamp::from_millisecond(self.timers.now_ms()).unwrap_or(Timestamp::UNIX_EPOCH)
        })
    }

    fn default_zone(&self) -> Option<TimeZone> {
        self.zone.borrow().clone()
    }

    fn default_caldav_transport(&self) -> Option<Rc<dyn HttpTransport>> {
        self.default_caldav.borrow().clone()
    }

    fn default_feed_transport(&self) -> Option<Rc<dyn HttpTransport>> {
        self.default_feeds.borrow().clone()
    }

    fn locker(&self) -> Option<StoreLocker> {
        Some(self.locker.locker())
    }

    fn is_online(&self) -> bool {
        self.online.get()
    }

    fn read_secret(&self, path: &str) -> String {
        read_secret_file(self.files.as_ref(), path)
    }

    fn write_secret(&self, path: &str, value: &str) -> bool {
        if self.fail_secret_writes.get() && !value.is_empty() {
            return false;
        }
        write_secret_file(self.files.as_ref(), path, value)
    }

    fn watch_directory(
        &self,
        folder: &str,
        on_changed: Box<dyn Fn()>,
    ) -> Option<Box<dyn WatchHandle>> {
        Some(self.files.watch(folder, on_changed))
    }
}
