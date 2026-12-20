//! The user's devices and their threads (`devices.h`, docs/CODE.md "The user's devices and their
//! threads", docs/CLI.md "AI agents for other devices" → "Devices and their threads"): every device
//! of the user lists every other one with its conversations and agents, and acts on them — a
//! computer on a phone's as well as a phone on a computer's.
//!
//! ```text
//! GET  devices                 → {devices: [RemoteDevice], you?}
//! POST devices/publish  DevicePublication → {watch}
//! GET  devices/inbox?wait=S    → {requests: [InboxRequest], watch} — a long poll of the publishing device
//! POST devices/done {id, ok, code?, message?, result?} → {}
//! ```
//!
//! A host without the feature `devices` is one device, asked GET chats as before. The chats/…
//! requests (appchats.rs) name a device with `device` (none: the host's own app).
//!
//! Pure: the types, their JSON (each side bounds what it takes), the rules of a device's connection
//! and of the scope a request needs, and the device's requests over the host's `Http`. A device's
//! times are milliseconds since the epoch (UTC; [`crate::isotime`]).

use std::collections::BTreeMap;

use brulion_host::Http;
use brulion_qt::simplified;
use brulion_qtjson::{Object, Value};
use brulion_qurl::Url;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::to_lower;

use crate::appchats::{
    DoneError, RemoteChatDetail, RemoteChats, is_remote_chat_path, post_remote_chat,
};
use crate::isotime::{iso_ms, parse_iso_ms};
use crate::json::{array, compact, obj, object, string, strings};
use crate::remote::{Done, RemoteError, remote_error_of, remote_request};
use crate::text::left;

/// The feature a host names (GET info's `features`) when it lists devices and relays to them.
pub const DEVICES_FEATURE: &str = "devices";
/// The devices a host lists at most; the requests one inbox answer carries at most.
pub const MAX_DEVICES: usize = 64;
pub const MAX_INBOX_REQUESTS: usize = 16;
/// A device heard of within this is online; within [`ASLEEP_MS`] (or one that said it went to the
/// background) asleep; else offline.
pub const ONLINE_MS: i64 = 2 * 60 * 1000;
pub const ASLEEP_MS: i64 = 24 * 60 * 60 * 1000;
/// How long a request to a publishing device waits for its `done` (then 504 "device_asleep").
pub const INBOX_WAIT_SECONDS: i32 = 25;
/// The conversations of one device others follow at once (their details published), at most.
pub const MAX_WATCHED: usize = 8;
/// The environment variable of `acp serve` that holds the token of the app that started it, a
/// client of its own server.
pub const OWN_APP_TOKEN_VARIABLE: &str = "BRULION_ACP_OWN_TOKEN";
/// What a device's answer to a request may carry back to the device that asked, in bytes of JSON at
/// most.
pub const MAX_INBOX_RESULT_BYTES: usize = 16 * 1024;
/// What a device's answer to a relayed `chats/page` transcript request may carry back, in bytes of
/// JSON at most.
pub const MAX_INBOX_PAGE_RESULT_BYTES: usize = crate::appchats::MAX_REMOTE_PAGE_BYTES + 4096;

const MAX_ID_LENGTH: usize = 64;
const MAX_NAME_LENGTH: usize = 64;
const MAX_FEATURES: usize = 16;

/// The chats/… action requests a publishing device is asked through its inbox (GET chats is
/// answered by the host from the device's last publication; GET chats/page is relayed via the
/// inbox under `Scope::See` as well).
const INBOX_ENDPOINTS: [&str; 8] = [
    "chats/send",
    "chats/start",
    "chats/stop",
    "chats/answer",
    "chats/option",
    "chats/resume",
    "chats/delete",
    "chats/rename",
];

/// Whether `endpoint` may be relayed through a publishing device's inbox (`chats/page` under
/// `Scope::See`, `chats/start` under `Scope::Start`, and steering actions under `Scope::Steer`).
pub fn is_inbox_endpoint(endpoint: &str) -> bool {
    endpoint == "chats/page" || INBOX_ENDPOINTS.contains(&endpoint)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && utf16_len(id) <= MAX_ID_LENGTH
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A device's time of a JSON value: `None` for what is no ISO time.
fn date_from(v: &Value) -> Option<i64> {
    parse_iso_ms(&v.to_qstring())
}

fn strings_from(v: &Value, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for item in v.items() {
        if out.len() >= max {
            break;
        }
        if let Some(s) = item.as_str()
            && !s.is_empty()
        {
            out.push(left(s, MAX_NAME_LENGTH).to_owned());
        }
    }
    out
}

/// What a device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceKind {
    #[default]
    Computer,
    Phone,
    Browser,
}

pub fn device_kind_name(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Phone => "phone",
        DeviceKind::Browser => "browser",
        DeviceKind::Computer => "computer",
    }
}

pub fn device_kind_from(name: &str) -> Option<DeviceKind> {
    [DeviceKind::Computer, DeviceKind::Phone, DeviceKind::Browser]
        .into_iter()
        .find(|k| device_kind_name(*k) == name)
}

/// What a device may do on another device's threads: see them, steer them (answer, approve, stop,
/// send, options, resume), start new ones on its agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    See = 1,
    Steer = 2,
    Start = 4,
}

/// A set of [`Scope`]s (`QFlags<Scope>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Scopes(u8);

impl Scopes {
    pub const NONE: Scopes = Scopes(0);
    pub const ALL: Scopes = Scopes(1 | 2 | 4);

    pub fn of(scope: Scope) -> Scopes {
        Scopes(scope as u8)
    }

    pub fn contains(self, scope: Scope) -> bool {
        self.0 & scope as u8 != 0
    }

    pub fn insert(&mut self, other: Scopes) {
        self.0 |= other.0;
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for Scope {
    type Output = Scopes;

    fn bitor(self, other: Scope) -> Scopes {
        Scopes(self as u8 | other as u8)
    }
}

impl std::ops::BitOr<Scope> for Scopes {
    type Output = Scopes;

    fn bitor(self, other: Scope) -> Scopes {
        Scopes(self.0 | other as u8)
    }
}

impl From<Scope> for Scopes {
    fn from(scope: Scope) -> Scopes {
        Scopes::of(scope)
    }
}

/// "see", "steer", "start" — in that order.
pub fn scope_names(scopes: Scopes) -> Vec<String> {
    let mut out = Vec::new();
    if scopes.contains(Scope::See) {
        out.push("see".to_owned());
    }
    if scopes.contains(Scope::Steer) {
        out.push("steer".to_owned());
    }
    if scopes.contains(Scope::Start) {
        out.push("start".to_owned());
    }
    out
}

/// Read where scopes come in: `Err` (the name) for a name that is none of them.
pub fn scopes_from(names: &[String]) -> Result<Scopes, String> {
    let mut out = Scopes::NONE;
    for name in names {
        match name.as_str() {
            "see" => out.insert(Scopes::of(Scope::See)),
            "steer" => out.insert(Scopes::of(Scope::Steer)),
            "start" => out.insert(Scopes::of(Scope::Start)),
            _ => return Err(name.clone()),
        }
    }
    Ok(out)
}

/// The scope a request needs: GET chats and chats/page See, chats/start Start, the other chats/…
/// Steer; `None` for anything else.
pub fn scope_for(endpoint: &str) -> Option<Scope> {
    if endpoint == "chats" || endpoint == "chats/page" || endpoint == "chats/picture" {
        return Some(Scope::See);
    }
    if endpoint == "chats/start" {
        return Some(Scope::Start);
    }
    if INBOX_ENDPOINTS.contains(&endpoint) {
        return Some(Scope::Steer);
    }
    None
}

/// Unknown names dropped (a newer device's scope), the known ones kept.
fn scopes_of(v: &Value) -> Scopes {
    let mut out = Scopes::NONE;
    for name in strings_from(v, 8) {
        if let Ok(s) = scopes_from(&[name]) {
            out.insert(s);
        }
    }
    out
}

/// A device's connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceConnection {
    Online,
    Asleep,
    Offline,
}

pub fn connection_name(connection: DeviceConnection) -> &'static str {
    match connection {
        DeviceConnection::Online => "online",
        DeviceConnection::Asleep => "asleep",
        DeviceConnection::Offline => "offline",
    }
}

/// A device's connection at `now` (ms): heard of within [`ONLINE_MS`] and not gone to the
/// background online, within [`ASLEEP_MS`] (or gone to the background within it) asleep, else (or
/// never: `None`) offline.
pub fn connection_of(last_seen: Option<i64>, active: bool, now: i64) -> DeviceConnection {
    let Some(last_seen) = last_seen else {
        return DeviceConnection::Offline;
    };
    let since = now - last_seen;
    if since > ASLEEP_MS {
        return DeviceConnection::Offline;
    }
    if active && since <= ONLINE_MS {
        DeviceConnection::Online
    } else {
        DeviceConnection::Asleep
    }
}

/// One device as a host lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteDevice {
    /// The host's own id ("host") or a paired device's ("dev_…").
    pub id: String,
    /// As the device names itself.
    pub name: String,
    pub kind: DeviceKind,
    /// A computer: its app runs (its conversations are there).
    pub app: bool,
    /// It did not say it went to the background.
    pub active: bool,
    /// When the host last heard of it (ms since the epoch, UTC; `None`: never).
    pub last_seen: Option<i64>,
    /// When its user last used it (the device in use notifies).
    pub last_active: Option<i64>,
    pub features: Vec<String>,
    /// What the asking device may do there.
    pub scopes: Scopes,
}

impl Default for RemoteDevice {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: DeviceKind::Computer,
            app: true,
            active: true,
            last_seen: None,
            last_active: None,
            features: Vec::new(),
            scopes: Scopes::ALL,
        }
    }
}

impl RemoteDevice {
    /// Bounded (an id of letters, digits, "_" and "-", at most 64; a name at most 64 characters,
    /// one line); `None` without an id.
    pub fn from_json(o: &Object) -> Option<RemoteDevice> {
        let id = string(o, "id");
        if !valid_id(&id) {
            return None;
        }
        Some(RemoteDevice {
            id,
            name: left(&simplified(&string(o, "name")), MAX_NAME_LENGTH).to_owned(),
            kind: device_kind_from(&string(o, "kind")).unwrap_or(DeviceKind::Computer),
            app: o.value("app").to_bool_or(true),
            active: o.value("active").to_bool_or(true),
            last_seen: date_from(o.value("lastSeen")),
            last_active: date_from(o.value("lastActive")),
            features: strings_from(o.value("features"), MAX_FEATURES),
            scopes: if o.contains_key("scopes") {
                scopes_of(o.value("scopes"))
            } else {
                Scopes::ALL
            },
        })
    }

    pub fn to_json(&self) -> Object {
        let mut o = obj([
            ("id", self.id.as_str().into()),
            ("name", self.name.as_str().into()),
            ("kind", device_kind_name(self.kind).into()),
            ("app", self.app.into()),
            ("active", self.active.into()),
            ("features", strings(&self.features)),
            ("scopes", strings(&scope_names(self.scopes))),
        ]);
        if let Some(ms) = self.last_seen {
            o.insert("lastSeen", iso_ms(ms));
        }
        if let Some(ms) = self.last_active {
            o.insert("lastActive", iso_ms(ms));
        }
        o
    }
}

/// GET devices.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteDevices {
    pub devices: Vec<RemoteDevice>,
    /// The asking device's own id on the host ("" the host's app, or a host that does not say): a
    /// device that publishes there finds itself among the devices by it.
    pub you: String,
}

impl RemoteDevices {
    /// At most [`MAX_DEVICES`], a device listed twice once (the first); `you` an id or "".
    pub fn from_json(o: &Object) -> RemoteDevices {
        let mut out = RemoteDevices::default();
        for v in array(o, "devices") {
            if out.devices.len() >= MAX_DEVICES {
                break;
            }
            let Some(d) = RemoteDevice::from_json(&v.to_object()) else {
                continue;
            };
            if out.devices.iter().any(|k| k.id == d.id) {
                continue;
            }
            out.devices.push(d);
        }
        let you = string(o, "you");
        if valid_id(&you) {
            out.you = you;
        }
        out
    }

    pub fn to_json(&self) -> Object {
        let list: Vec<Value> = self
            .devices
            .iter()
            .map(|d| Value::Object(d.to_json()))
            .collect();
        let mut o = obj([("devices", Value::Array(list))]);
        if !self.you.is_empty() {
            o.insert("you", self.you.as_str());
        }
        o
    }
}

/// POST devices/publish: what a device that cannot serve runs, for the host to list and relay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevicePublication {
    pub chats: RemoteChats,
    /// What the device is (one that cannot serve: a phone, the browser).
    pub kind: DeviceKind,
    pub active: bool,
    pub last_active: Option<i64>,
    /// Which devices (their ids on the host) may see, steer or start on this one's threads; "*"
    /// every device paired with the host that is not named; one not named (and no "*") may do
    /// nothing.
    pub allow: BTreeMap<String, Scopes>,
    /// The details of the conversations others follow (the host's `watch`), the one of a path
    /// given to the device that asks GET chats?path= of it.
    pub details: Vec<RemoteChatDetail>,
}

impl Default for DevicePublication {
    fn default() -> Self {
        Self {
            chats: RemoteChats::default(),
            kind: DeviceKind::Phone,
            active: true,
            last_active: None,
            allow: BTreeMap::new(),
            details: Vec::new(),
        }
    }
}

impl DevicePublication {
    /// `None` without the chats' revision; `allow` bounded to [`MAX_DEVICES`] entries, `details` to
    /// [`MAX_WATCHED`] (one per path, odd ones dropped).
    pub fn from_json(o: &Object) -> Option<DevicePublication> {
        let chats = RemoteChats::from_json(o)?;
        let mut p = DevicePublication {
            chats,
            kind: device_kind_from(&string(o, "kind")).unwrap_or(DeviceKind::Phone),
            active: o.value("active").to_bool_or(true),
            last_active: date_from(o.value("lastActive")),
            ..DevicePublication::default()
        };
        let allow = object(o, "allow");
        for (key, value) in allow.iter() {
            if p.allow.len() >= MAX_DEVICES {
                break;
            }
            let key = key.as_str();
            if valid_id(key) || key == "*" {
                p.allow.insert(key.to_owned(), scopes_of(value));
            }
        }
        let mut paths: Vec<String> = Vec::new();
        for v in array(o, "details") {
            if p.details.len() >= MAX_WATCHED {
                break;
            }
            let Some(d) = RemoteChatDetail::from_json(&v.to_object()) else {
                continue;
            };
            let path = to_lower(&d.path);
            if paths.contains(&path) {
                continue;
            }
            paths.push(path);
            p.details.push(d);
        }
        Some(p)
    }

    pub fn to_json(&self) -> Object {
        let mut o = self.chats.to_json();
        o.insert("kind", device_kind_name(self.kind));
        o.insert("active", self.active);
        if let Some(ms) = self.last_active {
            o.insert("lastActive", iso_ms(ms));
        }
        let mut allow = Object::new();
        for (key, scopes) in &self.allow {
            allow.insert(key.as_str(), strings(&scope_names(*scopes)));
        }
        o.insert("allow", allow);
        if !self.details.is_empty() {
            let list: Vec<Value> = self
                .details
                .iter()
                .map(|d| Value::Object(d.to_json()))
                .collect();
            o.insert("details", Value::Array(list));
        }
        o
    }
}

/// A request for a publishing device, as its inbox gives it: a chats/… request with its body.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InboxRequest {
    pub id: String,
    /// "chats/answer", "chats/send" … ([`scope_for`] knows it, chats and chats/page excepted).
    pub endpoint: String,
    pub body: Object,
}

impl InboxRequest {
    /// `None` without an id or for an endpoint a device is not asked through its inbox.
    pub fn from_json(o: &Object) -> Option<InboxRequest> {
        let r = InboxRequest {
            id: string(o, "id"),
            endpoint: string(o, "endpoint"),
            body: object(o, "body"),
        };
        if !valid_id(&r.id) || !is_inbox_endpoint(&r.endpoint) {
            return None;
        }
        Some(r)
    }

    pub fn to_json(&self) -> Object {
        obj([
            ("id", self.id.as_str().into()),
            ("endpoint", self.endpoint.as_str().into()),
            ("body", self.body.clone().into()),
        ])
    }
}

/// GET devices.
pub fn fetch_remote_devices(http: &dyn Http, base: &Url, token: &str, done: Done<RemoteDevices>) {
    http.send(
        remote_request("GET", base, "devices", token, None),
        Box::new(move |result| {
            let mut o = Object::new();
            let e = remote_error_of(&result, Some(&mut o));
            let devices = if e.failed() {
                RemoteDevices::default()
            } else {
                RemoteDevices::from_json(&o)
            };
            done(devices, e);
        }),
    );
}

/// The conversations a host's answer says others follow (`watch`): paths of conversations, each
/// once, [`MAX_WATCHED`] at most.
pub fn watched_from(answer: &Object) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for v in array(answer, "watch") {
        if out.len() >= MAX_WATCHED {
            break;
        }
        let path = v.to_qstring();
        if !is_remote_chat_path(&path) || seen.contains(&to_lower(&path)) {
            continue;
        }
        seen.push(to_lower(&path));
        out.push(path);
    }
    out
}

/// POST devices/publish: done with the conversations others follow now.
pub fn publish_device(
    http: &dyn Http,
    base: &Url,
    token: &str,
    publication: &DevicePublication,
    done: Done<Vec<String>>,
) {
    let body = publication.to_json();
    http.send(
        remote_request("POST", base, "devices/publish", token, Some(&body)),
        Box::new(move |result| {
            let mut o = Object::new();
            let e = remote_error_of(&result, Some(&mut o));
            let watch = if e.failed() {
                Vec::new()
            } else {
                watched_from(&o)
            };
            done(watch, e);
        }),
    );
}

/// What an inbox poll tells: the requests, the conversations others follow, the error.
pub type InboxDone = Box<dyn FnOnce(Vec<InboxRequest>, Vec<String>, RemoteError)>;

/// GET devices/inbox?wait=: what others ask of this device (a long poll, `wait_seconds` at most
/// [`INBOX_WAIT_SECONDS`]), and the conversations they follow now.
pub fn fetch_inbox(http: &dyn Http, base: &Url, token: &str, wait_seconds: i32, done: InboxDone) {
    let wait = wait_seconds.clamp(0, INBOX_WAIT_SECONDS);
    let mut request = remote_request(
        "GET",
        base,
        &format!("devices/inbox?wait={wait}"),
        token,
        None,
    );
    request.timeout_ms += wait as u32 * 1000; // (the long poll's own wait)
    http.send(
        request,
        Box::new(move |result| {
            let mut o = Object::new();
            let e = remote_error_of(&result, Some(&mut o));
            let mut requests: Vec<InboxRequest> = Vec::new();
            for v in array(&o, "requests") {
                if requests.len() >= MAX_INBOX_REQUESTS {
                    break;
                }
                if let Some(r) = InboxRequest::from_json(&v.to_object()) {
                    requests.push(r);
                }
            }
            if e.failed() {
                done(Vec::new(), Vec::new(), e);
            } else {
                let watch = watched_from(&o);
                done(requests, watch, e);
            }
        }),
    );
}

/// POST devices/done: request `id` done (`error` none; `result` what the method answered, passed
/// on to the device that asked when it is small enough) or refused with the host's words.
pub fn report_inbox_done(
    http: &dyn Http,
    base: &Url,
    token: &str,
    id: &str,
    error: &RemoteError,
    done: DoneError,
    result: &Object,
) {
    let mut body = obj([("id", id.into()), ("ok", (!error.failed()).into())]);
    if error.failed() {
        body.insert("code", error.code.as_str());
        body.insert("message", error.detail.as_str());
    } else if !result.is_empty() && compact(result).len() <= MAX_INBOX_RESULT_BYTES {
        body.insert("result", result.clone());
    }
    post_remote_chat(http, base, token, "devices/done", &body, done);
}
