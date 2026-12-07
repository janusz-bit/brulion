//! An in-memory Nextcloud for the publish module's tests (`fakenextcloud.h`, `fakenextcloud.cpp`):
//! WebDAV files through [`FakeWebDavServer`] and the OCS Share API's public links (GET / POST
//! `/ocs/v2.php/apps/files_sharing/api/v1/shares`, GET / PUT / DELETE `…/shares/<id>`, JSON,
//! Basic auth, password policy), answered asynchronously on the event loop.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use brulion_qt::{date_from_iso, from_utf8, percent_decoded};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::basic_auth;
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::{Callback, Post};
use brulion_util::strings::utf16_len;
use jiff::civil::Date;

use super::EventLoop;
use super::fakeserver::FakeWebDavServer;

const SHARES: &str = "/ocs/v2.php/apps/files_sharing/api/v1/shares";

#[derive(Debug, Clone)]
pub struct FakeShare {
    /// "/Publiczne/Strona".
    pub path: String,
    pub token: String,
    /// As set ("" none).
    pub password: String,
    pub expires: Option<Date>,
    pub share_type: i32,
}

#[derive(Debug, Clone)]
pub struct LoggedOcs {
    pub method: String,
    /// After `…/shares` ("" or "/<id>").
    pub path: String,
    /// Query and form fields, decoded.
    pub fields: BTreeMap<String, String>,
}

fn ocs_answer(status: i32, ocs_status: i32, message: &str, data: Value) -> TransportResponse {
    let mut meta = Object::new();
    meta.insert("status", if ocs_status < 300 { "ok" } else { "failure" });
    meta.insert("statuscode", ocs_status);
    meta.insert("message", message);
    let mut ocs = Object::new();
    ocs.insert("meta", meta);
    ocs.insert("data", data);
    let mut root = Object::new();
    root.insert("ocs", ocs);
    let body = to_json(&Value::Object(root), JsonFormat::Compact).into_bytes();
    TransportResponse::with_headers(
        status,
        &body,
        &[("content-type", "application/json; charset=utf-8")],
    )
}

fn fields_of(encoded: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if encoded.is_empty() {
        return out;
    }
    let text = encoded.replace('+', " ");
    for part in text.split('&') {
        if part.is_empty() {
            continue;
        }
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        out.insert(percent_decoded(k), percent_decoded(v));
    }
    out
}

fn parse_iso_date(text: &str) -> Option<Date> {
    let (y, m, d) = date_from_iso(text)?;
    Date::new(
        i16::try_from(y).ok()?,
        i8::try_from(m).ok()?,
        i8::try_from(d).ok()?,
    )
    .ok()
}

fn format_iso_date(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

pub struct FakeNextcloud {
    pub dav: Rc<FakeWebDavServer>,
    pub shares: RefCell<BTreeMap<String, FakeShare>>,
    pub min_password_length: Cell<usize>,
    pub ocs_log: RefCell<Vec<LoggedOcs>>,
    next_id: Cell<i32>,
    post: Post,
}

impl std::fmt::Debug for FakeNextcloud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakeNextcloud")
    }
}

impl FakeNextcloud {
    pub fn new(event_loop: &Rc<EventLoop>) -> Rc<Self> {
        Rc::new(FakeNextcloud {
            dav: FakeWebDavServer::new(event_loop),
            shares: RefCell::new(BTreeMap::new()),
            min_password_length: Cell::new(0),
            ocs_log: RefCell::new(Vec::new()),
            next_id: Cell::new(16),
            post: event_loop.post(),
        })
    }

    pub fn as_transport(self: &Rc<Self>) -> Rc<dyn HttpTransport> {
        Rc::clone(self) as Rc<dyn HttpTransport>
    }

    pub fn server(&self) -> &'static str {
        "chmura.example.pl"
    }

    pub fn ocs_count(&self, method: &str) -> usize {
        self.ocs_log
            .borrow()
            .iter()
            .filter(|l| l.method == method)
            .count()
    }

    pub fn clear_ocs_log(&self) {
        self.ocs_log.borrow_mut().clear();
    }

    fn share_json(&self, id: &str, s: &FakeShare) -> Value {
        let mut o = Object::new();
        o.insert("id", id);
        o.insert("share_type", s.share_type);
        o.insert("path", s.path.as_str());
        o.insert("permissions", 1);
        o.insert("token", s.token.as_str());
        o.insert("url", format!("https://{}/s/{}", self.server(), s.token));
        match s.expires {
            Some(d) => o.insert("expiration", format!("{} 00:00:00", format_iso_date(d))),
            None => o.insert("expiration", Value::Null),
        }
        if s.password.is_empty() {
            o.insert("password", Value::Null);
        } else {
            o.insert("password", "$2y$10$hash");
        }
        Value::Object(o)
    }

    fn ocs(&self, request: &TransportRequest, logged: &mut LoggedOcs) -> TransportResponse {
        let o = &self.dav.options;
        if request.header("authorization") != basic_auth(&o.username, &o.password) {
            return ocs_answer(401, 997, "Current user is not logged in", Value::Null);
        }
        if request.header("ocs-apirequest") != "true" {
            return ocs_answer(400, 400, "CSRF check failed", Value::Null);
        }
        let url = Url::parse(&request.url, ParsingMode::Tolerant);
        let path = url.path_decoded();
        let Some(rest) = path.strip_prefix(SHARES) else {
            return ocs_answer(404, 404, "Not found", Value::Null);
        };
        logged.path = rest.to_owned();
        let raw_query = request
            .url
            .split_once('?')
            .map(|(_, q)| q.split('#').next().unwrap_or(""))
            .unwrap_or("");
        logged.fields = fields_of(raw_query);
        for (k, v) in fields_of(&from_utf8(&request.body)) {
            logged.fields.insert(k, v);
        }
        let id = logged.path.strip_prefix('/').unwrap_or(&logged.path);
        let method = request.method.as_str();
        let min_len = self.min_password_length.get();
        if logged.path.is_empty() && method == "GET" {
            let wanted = logged.fields.get("path").map(String::as_str).unwrap_or("");
            let rel = wanted.strip_prefix('/').unwrap_or(wanted);
            if !self.dav.is_dir(rel) {
                return ocs_answer(
                    404,
                    404,
                    "Wrong path, file/folder does not exist",
                    Value::Null,
                );
            }
            let list: Vec<Value> = self
                .shares
                .borrow()
                .iter()
                .filter(|(_, s)| s.path == wanted)
                .map(|(k, s)| self.share_json(k, s))
                .collect();
            return ocs_answer(200, 200, "OK", Value::Array(list));
        }
        if logged.path.is_empty() && method == "POST" {
            let wanted = logged.fields.get("path").cloned().unwrap_or_default();
            let rel = wanted.strip_prefix('/').unwrap_or(&wanted);
            if !self.dav.is_dir(rel) {
                return ocs_answer(
                    404,
                    404,
                    "Wrong path, file/folder does not exist",
                    Value::Null,
                );
            }
            let password = logged.fields.get("password").cloned().unwrap_or_default();
            if !password.is_empty() && utf16_len(&password) < min_len {
                return ocs_answer(
                    400,
                    400,
                    &format!("Password needs to be at least {min_len} characters long."),
                    Value::Null,
                );
            }
            let next = self.next_id.get();
            self.next_id.set(next + 1);
            let share = FakeShare {
                path: wanted,
                share_type: logged
                    .fields
                    .get("shareType")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(3),
                password,
                expires: logged
                    .fields
                    .get("expireDate")
                    .map(String::as_str)
                    .and_then(parse_iso_date),
                token: format!("Tok{next}xYz"),
            };
            let new_id = next.to_string();
            let json = self.share_json(&new_id, &share);
            self.shares.borrow_mut().insert(new_id, share);
            return ocs_answer(200, 200, "OK", json);
        }
        if !self.shares.borrow().contains_key(id) {
            return ocs_answer(
                404,
                404,
                "Wrong share ID, share does not exist",
                Value::Null,
            );
        }
        if method == "GET" {
            let shares = self.shares.borrow();
            let s = &shares[id];
            return ocs_answer(200, 200, "OK", Value::Array(vec![self.share_json(id, s)]));
        }
        if method == "PUT" {
            if let Some(password) = logged.fields.get("password")
                && !password.is_empty()
                && utf16_len(password) < min_len
            {
                return ocs_answer(
                    400,
                    400,
                    &format!("Password needs to be at least {min_len} characters long."),
                    Value::Null,
                );
            }
            let json = {
                let mut shares = self.shares.borrow_mut();
                let s = shares.get_mut(id).expect("checked above");
                if let Some(password) = logged.fields.get("password") {
                    s.password = password.clone();
                }
                if let Some(expire) = logged.fields.get("expireDate") {
                    s.expires = parse_iso_date(expire);
                }
                self.share_json(id, s)
            };
            return ocs_answer(200, 200, "OK", json);
        }
        if method == "DELETE" {
            self.shares.borrow_mut().remove(id);
            return ocs_answer(200, 200, "OK", Value::Null);
        }
        ocs_answer(405, 405, "Method not allowed", Value::Null)
    }
}

impl HttpTransport for FakeNextcloud {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let url = Url::parse(&request.url, ParsingMode::Tolerant);
        if !url.path_decoded().starts_with("/ocs/") {
            self.dav.send(request, done);
            return;
        }
        let mut logged = LoggedOcs {
            method: request.method.clone(),
            path: String::new(),
            fields: BTreeMap::new(),
        };
        let answer = self.ocs(&request, &mut logged);
        self.ocs_log.borrow_mut().push(logged);
        (self.post)(Box::new(move || done(answer)));
    }
}
