//! Paired devices relay for `acp serve` (`src/cli/acpdevices.{h,cpp}`).
//!
//! Paired devices that cannot serve (phones, browsers) publish their conversations to the host
//! (`POST devices/publish`), other paired devices list them (`GET devices`), read/follow their
//! conversations (`GET chats?device=…`), and send steering/start requests (`POST chats/…`) that
//! wait in the publishing device's inbox (`GET devices/inbox?wait=`) until answered via
//! `POST devices/done` (or `504 device_asleep` on timeout — such a request leaves the inbox with
//! its answer: a device that wakes up later is never handed what its asker was told did not
//! arrive).
//!
//! Pure R7 state machine over [`FsHandle`] and [`ClockHandle`]: no sockets and no timers.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;

use brulion_acp::isotime::{iso_ms, parse_iso_ms};
use brulion_acp::{
    CHATS_FEATURE, DevicePublication, INBOX_WAIT_SECONDS, InboxRequest, MAX_DEVICES,
    MAX_INBOX_PAGE_RESULT_BYTES, MAX_INBOX_REQUESTS, MAX_INBOX_RESULT_BYTES, MAX_WATCHED,
    RemoteDevice, RemoteDevices, Scope, Scopes, is_inbox_endpoint, is_remote_chat_path, scope_for,
    scope_names,
};
use brulion_qt::{dir_file_path, eq_ignoring_case, left};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_util::unicode::to_lower;

use crate::acp::api_error;
use crate::host::{ClockHandle, FsHandle};
use crate::http::{Reply, Response};

/// How long a conversation stays in a device's `watch` list after a request (beyond its poll wait).
pub const WATCH_KEEP_MS: i64 = 30 * 1000;

const MAX_PUBLICATION_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// The paired device making a request, together with what this host allows it to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asker {
    pub id: String,
    pub scopes: Scopes,
}

impl Default for Asker {
    fn default() -> Self {
        Self {
            id: String::new(),
            scopes: Scopes::ALL,
        }
    }
}

#[derive(Debug)]
struct ChatsWaiter {
    path: String,
    reply: Reply,
    deadline: u64,
}

#[derive(Debug, Default)]
struct DeviceState {
    last: DevicePublication,
    published: bool,
    last_seen_utc_ms: Option<i64>,
    queued: VecDeque<InboxRequest>,
    poll: Option<(Reply, u64)>,
    waiters: Vec<ChatsWaiter>,
    watched: HashMap<String, i64>,
    watched_path: HashMap<String, String>,
    /// The watch list as this device was last told it (by a publication's answer or an inbox
    /// answer), as [`watch_key`] gives it: a poll finds out at once when the list changed since,
    /// even if it changed while no poll waited to be woken.
    told_watch: Vec<String>,
}

#[derive(Debug)]
struct PendingRelay {
    device: String,
    /// The paired device that asked: its requests end when it is unpaired.
    asker: String,
    /// Relayed endpoint (e.g. `"chats/page"`, `"chats/send"`), used to pick the result size cap.
    endpoint: String,
    reply: Reply,
    deadline: u64,
}

fn intersect_scopes(a: Scopes, b: Scopes) -> Scopes {
    let mut out = Scopes::NONE;
    for scope in [Scope::See, Scope::Steer, Scope::Start] {
        if a.contains(scope) && b.contains(scope) {
            out.insert(Scopes::of(scope));
        }
    }
    out
}

fn chats_for(publication: &DevicePublication, path: &str) -> Object {
    let mut chats = publication.chats.clone();
    chats.detail = None;
    if !path.is_empty() {
        for detail in &publication.details {
            if eq_ignoring_case(&detail.path, path) {
                chats.detail = Some(detail.clone());
            }
        }
    }
    chats.to_json()
}

/// A watch list as compared with what a device was told: its paths in any case and order.
fn watch_key(watch: &[String]) -> Vec<String> {
    let mut key: Vec<String> = watch.iter().map(|p| to_lower(p)).collect();
    key.sort();
    key
}

fn string_array(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| Value::from(s.as_str())).collect())
}

/// Pure R7 paired-devices relay (`AcpDevices` in `src/cli/acpdevices.{h,cpp}`).
pub struct AcpDevices {
    folder: String,
    fs: FsHandle,
    clock: ClockHandle,
    devices: BTreeMap<String, DeviceState>,
    pending: BTreeMap<String, PendingRelay>,
    relay_wait_seconds: i32,
    next_request_id: u64,
    ready: Vec<(Reply, Response)>,
}

impl fmt::Debug for AcpDevices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpDevices")
            .field("folder", &self.folder)
            .field("devices", &self.devices.len())
            .field("pending", &self.pending.len())
            .field("relay_wait_seconds", &self.relay_wait_seconds)
            .finish()
    }
}

impl AcpDevices {
    /// Creates a device relay storing last publications under `state_folder` (empty = in-memory
    /// only) and restores any valid persisted publications.
    pub fn new(state_folder: impl Into<String>, fs: FsHandle, clock: ClockHandle) -> Self {
        let mut relay = Self {
            folder: state_folder.into(),
            fs,
            clock,
            devices: BTreeMap::new(),
            pending: BTreeMap::new(),
            relay_wait_seconds: INBOX_WAIT_SECONDS,
            next_request_id: 1,
            ready: Vec::new(),
        };
        relay.load();
        relay
    }

    /// Configures how long a relayed request waits for the publishing device before `504`.
    pub fn set_relay_wait_seconds(&mut self, seconds: i32) {
        self.relay_wait_seconds = seconds;
    }

    pub fn relay_wait_seconds(&self) -> i32 {
        self.relay_wait_seconds
    }

    /// Whether `device` has published here (either during this run or loaded from disk).
    pub fn knows(&self, device: &str) -> bool {
        self.devices.get(device).is_some_and(|d| d.published)
    }

    /// Drains ready asynchronous HTTP replies produced by inbox polls, chats long-polls, relays,
    /// unpairing, or timeouts.
    pub fn take_replies(&mut self) -> Vec<(Reply, Response)> {
        std::mem::take(&mut self.ready)
    }

    /// Drops waiting replies whose HTTP connections closed early.
    pub fn prune_closed(&mut self, is_alive: impl Fn(Reply) -> bool) {
        for dev in self.devices.values_mut() {
            if let Some((reply, _)) = dev.poll
                && !is_alive(reply)
            {
                dev.poll = None;
            }
            dev.waiters.retain(|w| is_alive(w.reply));
        }
    }

    /// `GET devices`: lists `self_device` and every published device still present in `paired`
    /// (`id -> paired name`), with effective scopes for `asker`.
    pub fn list(
        &self,
        asker: &Asker,
        mut self_device: RemoteDevice,
        paired: &HashMap<String, String>,
    ) -> Response {
        let mut out = RemoteDevices {
            devices: Vec::new(),
            you: asker.id.clone(),
        };
        self_device.scopes = asker.scopes;
        out.devices.push(self_device);
        for (id, d) in &self.devices {
            if out.devices.len() >= MAX_DEVICES {
                break;
            }
            if !d.published {
                continue;
            }
            let Some(name) = paired.get(id) else {
                continue;
            };
            let device = RemoteDevice {
                id: id.clone(),
                name: name.clone(),
                kind: d.last.kind,
                app: true,
                active: d.last.active,
                last_seen: d.last_seen_utc_ms,
                last_active: d.last.last_active,
                features: vec![CHATS_FEATURE.to_owned()],
                scopes: self.allowed(asker, d),
            };
            out.devices.push(device);
        }
        Response::json(200, &out.to_json())
    }

    /// `POST devices/publish` from `id`.
    pub fn publish(&mut self, id: &str, body: &Object) -> Response {
        let Some(publication) = DevicePublication::from_json(body) else {
            return api_error(
                400,
                "bad_request",
                "A publication needs its conversations' revision",
            );
        };
        let now_utc = self.clock.now_utc_ms();
        let changed = {
            let d = self.devices.entry(id.to_owned()).or_default();
            let changed = !d.published || d.last != publication;
            d.last = publication;
            d.published = true;
            d.last_seen_utc_ms = Some(now_utc);
            changed
        };
        if changed {
            self.save(id);
            self.answer_waiters(id);
        }
        let watch = self.watching(id);
        if let Some(d) = self.devices.get_mut(id) {
            d.told_watch = watch_key(&watch);
        }
        let mut out = Object::new();
        out.insert("watch", string_array(&watch));
        Response::json(200, &out)
    }

    /// `GET devices/inbox?wait=` from `id`.
    pub fn inbox(&mut self, id: &str, wait_seconds: i32, reply: Reply) {
        let now_utc = self.clock.now_utc_ms();
        let now_mono = self.clock.monotonic_ms();
        let watch = self.watching(id);
        let prev_poll = {
            let d = self.devices.entry(id.to_owned()).or_default();
            d.last_seen_utc_ms = Some(now_utc);
            let prev = d.poll.take();
            let clamped = wait_seconds.clamp(0, INBOX_WAIT_SECONDS) as u64;
            d.poll = Some((reply, now_mono.saturating_add(clamped * 1000)));
            prev
        };
        // The poll a newer one replaces is let go; the device no longer reads it, so what it says
        // does not count as told.
        if let Some((old_reply, _)) = prev_poll {
            let mut body = Object::new();
            body.insert("requests", Value::Array(Vec::new()));
            body.insert("watch", string_array(&watch));
            self.ready.push((old_reply, Response::json(200, &body)));
        }
        // A watch list that changed while no poll waited (the device was between two polls) is
        // handed over now, not when this poll's wait runs out.
        let told_another = self.watch_changed_since_told(id, &watch);
        let immediate = self
            .devices
            .get(id)
            .is_some_and(|d| !d.queued.is_empty() || wait_seconds <= 0 || told_another);
        if immediate {
            self.answer_poll(id);
        }
    }

    /// `POST devices/done` from `id`: `{id, ok, code?, message?, result?}`.
    pub fn done(&mut self, id: &str, body: &Object) -> Response {
        let request_id = body.value("id").to_qstring();
        let Some(endpoint) = self
            .pending
            .get(&request_id)
            .filter(|p| p.device == id)
            .map(|p| p.endpoint.clone())
        else {
            return api_error(404, "not_found", "No such request waits for this device");
        };
        let now_utc = self.clock.now_utc_ms();
        self.devices
            .entry(id.to_owned())
            .or_default()
            .last_seen_utc_ms = Some(now_utc);

        let max_result_bytes = if endpoint == "chats/page" {
            MAX_INBOX_PAGE_RESULT_BYTES
        } else {
            MAX_INBOX_RESULT_BYTES
        };
        let response = if body.value("ok").to_bool() {
            let mut answer = Object::new();
            if let Some(result_obj) = body.value("result").as_object() {
                let compact = to_json(&Value::Object(result_obj.clone()), JsonFormat::Compact);
                if compact.len() <= max_result_bytes {
                    answer = result_obj.clone();
                }
            }
            answer.insert("done", true);
            Response::json(200, &answer)
        } else {
            let code = left(body.value("code").as_str().unwrap_or("refused"), 64);
            let raw_message = body.value("message").to_qstring();
            let message = left(&raw_message, 500);
            api_error(409, code, message)
        };
        self.finish(&request_id, response);
        Response::json(200, &Object::new())
    }

    /// `GET chats?device=&since=&wait=&path=` from `asker`.
    pub fn chats(
        &mut self,
        asker: &Asker,
        id: &str,
        since: i64,
        wait_seconds: i32,
        path: &str,
        reply: Reply,
    ) {
        let Some(d) = self.devices.get(id).filter(|d| d.published) else {
            self.ready.push((
                reply,
                api_error(404, "no_device", "No such device publishes here"),
            ));
            return;
        };
        if !self.allowed(asker, d).contains(Scope::See) {
            self.ready.push((reply, api_error(403, "scope", "see")));
            return;
        }
        self.follow(id, path, wait_seconds);
        let immediate = self
            .devices
            .get(id)
            .is_some_and(|d| since < d.last.chats.revision || wait_seconds <= 0);
        if immediate {
            if let Some(d) = self.devices.get(id) {
                self.ready
                    .push((reply, Response::json(200, &chats_for(&d.last, path))));
            }
            return;
        }
        let now_mono = self.clock.monotonic_ms();
        let deadline =
            now_mono.saturating_add(u64::try_from(wait_seconds.max(0)).unwrap_or(0) * 1000);
        if let Some(d) = self.devices.get_mut(id) {
            d.waiters.push(ChatsWaiter {
                path: path.to_owned(),
                reply,
                deadline,
            });
        }
    }

    /// Relays `chats/page` (`Scope::See`), `chats/start` (`Scope::Start`), or steering actions
    /// (`chats/send|stop|answer|option|resume|delete|rename`, `Scope::Steer`) for `id` from `asker`.
    pub fn relay(&mut self, asker: &Asker, id: &str, endpoint: &str, body: &Object, reply: Reply) {
        let Some(d) = self.devices.get(id).filter(|d| d.published) else {
            self.ready.push((
                reply,
                api_error(404, "no_device", "No such device publishes here"),
            ));
            return;
        };
        let needed = is_inbox_endpoint(endpoint)
            .then(|| scope_for(endpoint))
            .flatten();
        let Some(needed) = needed else {
            self.ready.push((
                reply,
                api_error(404, "not_found", "No such request for a device"),
            ));
            return;
        };
        if !self.allowed(asker, d).contains(needed) {
            let name = scope_names(Scopes::of(needed))
                .into_iter()
                .next()
                .unwrap_or_default();
            self.ready.push((reply, api_error(403, "scope", &name)));
            return;
        }

        let request_id = format!("req_{}", self.next_request_id);
        self.next_request_id += 1;

        let mut payload = body.clone();
        payload.remove("device");
        payload.insert("from", asker.id.as_str());

        if let Some(d) = self.devices.get_mut(id) {
            d.queued.push_back(InboxRequest {
                id: request_id.clone(),
                endpoint: endpoint.to_owned(),
                body: payload,
            });
        }

        let now_mono = self.clock.monotonic_ms();
        let wait_ms = u64::try_from(self.relay_wait_seconds.max(0)).unwrap_or(0) * 1000;
        self.pending.insert(
            request_id,
            PendingRelay {
                device: id.to_owned(),
                asker: asker.id.clone(),
                endpoint: endpoint.to_owned(),
                reply,
                deadline: now_mono.saturating_add(wait_ms),
            },
        );

        let has_poll = self.devices.get(id).is_some_and(|d| d.poll.is_some());
        if has_poll {
            self.answer_poll(id);
        }
    }

    /// Forgets every device not present in `paired`: answers its inbox poll with `401 unpaired`,
    /// flushes chat waiters, removes its saved file, and fails pending relays with `404 no_device`.
    /// Requests an unpaired device asked for are taken out of their device's inbox and answered
    /// `401 unpaired`.
    pub fn keep_devices(&mut self, paired: &[String]) {
        let to_remove: Vec<String> = self
            .devices
            .keys()
            .filter(|id| !paired.iter().any(|p| p == *id))
            .cloned()
            .collect();

        for id in to_remove {
            if let Some(mut d) = self.devices.remove(&id) {
                if let Some((poll_reply, _)) = d.poll.take() {
                    self.ready.push((
                        poll_reply,
                        api_error(401, "unpaired", "This device is not paired any more"),
                    ));
                }
                for waiter in d.waiters.drain(..) {
                    self.ready.push((
                        waiter.reply,
                        Response::json(200, &chats_for(&d.last, &waiter.path)),
                    ));
                }
                if !self.folder.is_empty() {
                    let path = dir_file_path(&self.folder, &format!("{id}.json"));
                    let _ = self.fs.borrow_mut().remove_file(&path);
                }
            }
        }

        let is_paired = |id: &str| paired.iter().any(|p| p == id);
        let stale_pending: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, p)| !is_paired(&p.device))
            .map(|(req, _)| req.clone())
            .collect();
        for req in stale_pending {
            self.finish(&req, api_error(404, "no_device", "The device was unpaired"));
        }

        // A request of a device unpaired while it waits must not reach the device it was sent to
        // (which would run it for a device no longer trusted here).
        let revoked_askers: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, p)| !is_paired(&p.asker))
            .map(|(req, _)| req.clone())
            .collect();
        for req in revoked_askers {
            self.forget_queued(&req);
            self.finish(
                &req,
                api_error(401, "unpaired", "This device is not paired any more"),
            );
        }
    }

    /// Fires due inbox long-poll, chats long-poll, and relay timeouts.
    pub fn poll(&mut self) {
        let now = self.clock.monotonic_ms();

        let due_polls: Vec<String> = self
            .devices
            .iter()
            .filter(|(_, d)| d.poll.is_some_and(|(_, deadline)| deadline <= now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in due_polls {
            self.answer_poll(&id);
        }

        let device_ids: Vec<String> = self.devices.keys().cloned().collect();
        for id in device_ids {
            let Some(d) = self.devices.get_mut(&id) else {
                continue;
            };
            let mut expired = Vec::new();
            let mut keep = Vec::new();
            for waiter in d.waiters.drain(..) {
                if waiter.deadline <= now {
                    expired.push(waiter);
                } else {
                    keep.push(waiter);
                }
            }
            d.waiters = keep;
            for waiter in expired {
                let body = chats_for(&d.last, &waiter.path);
                self.ready.push((waiter.reply, Response::json(200, &body)));
            }
        }

        let expired_relays: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, p)| p.deadline <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for req in expired_relays {
            // The asker hears that the device did not answer (and may send the message another
            // way): the device must not run the request when it wakes up hours later.
            self.forget_queued(&req);
            self.finish(
                &req,
                api_error(
                    504,
                    "device_asleep",
                    "The device did not answer: it may be asleep",
                ),
            );
        }
    }

    /// Earliest monotonic timestamp at which [`AcpDevices::poll`] has work to do.
    pub fn next_wakeup(&self) -> Option<u64> {
        let poll_min = self
            .devices
            .values()
            .filter_map(|d| d.poll.map(|(_, deadline)| deadline))
            .min();
        let waiter_min = self
            .devices
            .values()
            .flat_map(|d| d.waiters.iter().map(|w| w.deadline))
            .min();
        let pending_min = self.pending.values().map(|p| p.deadline).min();
        [poll_min, waiter_min, pending_min]
            .into_iter()
            .flatten()
            .min()
    }

    fn allowed(&self, asker: &Asker, d: &DeviceState) -> Scopes {
        let granted = d
            .last
            .allow
            .get(&asker.id)
            .or_else(|| d.last.allow.get("*"))
            .copied()
            .unwrap_or(Scopes::NONE);
        intersect_scopes(asker.scopes, granted)
    }

    fn watching(&self, id: &str) -> Vec<String> {
        let Some(d) = self.devices.get(id) else {
            return Vec::new();
        };
        let now_utc = self.clock.now_utc_ms();
        let mut live: Vec<(i64, String)> = d
            .watched
            .iter()
            .filter(|(_, until)| **until > now_utc)
            .map(|(key, &until)| (until, d.watched_path.get(key).cloned().unwrap_or_default()))
            .collect();
        live.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        live.into_iter()
            .take(MAX_WATCHED)
            .map(|(_, path)| path)
            .collect()
    }

    /// `true` when `watch` (the device's watch list now) is another than it was last told.
    fn watch_changed_since_told(&self, id: &str, watch: &[String]) -> bool {
        self.devices
            .get(id)
            .is_some_and(|d| d.told_watch != watch_key(watch))
    }

    fn follow(&mut self, id: &str, path: &str, wait_seconds: i32) {
        if !is_remote_chat_path(path) {
            return;
        }
        let now_utc = self.clock.now_utc_ms();
        let until = now_utc
            .saturating_add(i64::from(wait_seconds.max(0)) * 1000)
            .saturating_add(WATCH_KEEP_MS);
        let key = to_lower(path);
        let has_poll = if let Some(d) = self.devices.get_mut(id) {
            d.watched.insert(key.clone(), until);
            d.watched_path.insert(key, path.to_owned());
            d.poll.is_some()
        } else {
            false
        };
        if has_poll && self.watch_changed_since_told(id, &self.watching(id)) {
            self.answer_poll(id);
        }
    }

    fn answer_poll(&mut self, id: &str) {
        let watch = self.watching(id);
        let Some(d) = self.devices.get_mut(id) else {
            return;
        };
        let Some((reply, _)) = d.poll.take() else {
            return;
        };
        let mut requests = Vec::new();
        while requests.len() < MAX_INBOX_REQUESTS {
            let Some(req) = d.queued.pop_front() else {
                break;
            };
            requests.push(Value::Object(req.to_json()));
        }
        d.told_watch = watch_key(&watch);
        let mut body = Object::new();
        body.insert("requests", Value::Array(requests));
        body.insert("watch", string_array(&watch));
        self.ready.push((reply, Response::json(200, &body)));
    }

    fn answer_waiters(&mut self, id: &str) {
        let Some(d) = self.devices.get_mut(id) else {
            return;
        };
        let waiters = std::mem::take(&mut d.waiters);
        for waiter in waiters {
            let body = chats_for(&d.last, &waiter.path);
            self.ready.push((waiter.reply, Response::json(200, &body)));
        }
    }

    /// Takes a request that still waits for its device out of that device's inbox.
    fn forget_queued(&mut self, request_id: &str) {
        let Some(device) = self.pending.get(request_id).map(|p| p.device.clone()) else {
            return;
        };
        if let Some(d) = self.devices.get_mut(&device) {
            d.queued.retain(|queued| queued.id != request_id);
        }
    }

    fn finish(&mut self, request_id: &str, response: Response) {
        if let Some(pending) = self.pending.remove(request_id) {
            self.ready.push((pending.reply, response));
        }
    }

    fn save(&self, id: &str) {
        if self.folder.is_empty() {
            return;
        }
        let Some(d) = self.devices.get(id) else {
            return;
        };
        let mut obj = d.last.to_json();
        if let Some(ms) = d.last_seen_utc_ms {
            obj.insert("lastSeen", iso_ms(ms));
        }
        let bytes = to_json(&Value::Object(obj), JsonFormat::Compact);
        let path = dir_file_path(&self.folder, &format!("{id}.json"));
        let _ = self
            .fs
            .borrow_mut()
            .write_private_atomic(&path, bytes.as_bytes());
    }

    fn load(&mut self) {
        if self.folder.is_empty() {
            return;
        }
        let files = self.fs.borrow().list_dir(&self.folder);
        for file in files {
            let Some(id) = file.strip_suffix(".json") else {
                continue;
            };
            let full_path = dir_file_path(&self.folder, &file);
            let size = self.fs.borrow().file_size(&full_path);
            if size.is_none_or(|s| s > MAX_PUBLICATION_FILE_BYTES) {
                continue;
            }
            let Ok(bytes) = self.fs.borrow().read(&full_path) else {
                continue;
            };
            let Ok(Value::Object(obj)) = parse(&bytes) else {
                continue;
            };
            let Some(pub_doc) = DevicePublication::from_json(&obj) else {
                continue;
            };
            let mut check = Object::new();
            check.insert("id", id);
            if RemoteDevice::from_json(&check).is_none() {
                continue;
            }
            let last_seen = parse_iso_ms(&obj.value("lastSeen").to_qstring());
            let d = self.devices.entry(id.to_owned()).or_default();
            d.last = pub_doc;
            d.published = true;
            d.last_seen_utc_ms = last_seen;
        }
    }
}
