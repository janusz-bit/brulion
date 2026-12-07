//! Nextcloud's OCS Share API (files_sharing v1,
//! <https://docs.nextcloud.com/server/latest/developer_manual/client_apis/OCS/ocs-share-api.html>)
//! as publishing uses it: the public link of a folder — found, made (read-only, optionally with a
//! password and an expiry date), changed and removed. HTTP through [`HttpTransport`] with Basic
//! auth (an app password); the password is masked in every log line (`ocs.h`, `ocs.cpp`).
//!
//! Answers come once, from the event loop, and only while the client lives (a dropped client
//! answers nothing, as a destroyed `QObject`).

use std::cell::Cell;
use std::rc::Rc;

use brulion_log::{ScopedSecret, redact};
use brulion_qt::{left, percent_encoded, string_to_i32};
use brulion_qtjson::{Value, parse};
use brulion_qurl::Url;
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::{basic_auth, nextcloud_dav_url, trim_trailing_slashes};
use jiff::civil::Date;

use crate::target::{iso_date_from_text, iso_date_text};

const SHARES_PATH: &str = "/ocs/v2.php/apps/files_sharing/api/v1/shares";
/// OCS's share type of a public link.
const PUBLIC_LINK: i32 = 3;
/// Read-only (OCS permission "read").
const READ_ONLY: i32 = 1;

/// A public link share.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Share {
    pub id: String,
    /// "https://cloud.example.com/s/AbCdEf".
    pub url: String,
    pub token: String,
    /// The shared folder, from the user's root ("/Publiczne/Przepisy").
    pub path: String,
    /// `None`: none.
    pub expires: Option<Date>,
    pub has_password: bool,
}

/// A failed OCS call: the HTTP status (0: no answer), OCS's status code and message.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OcsError {
    pub status: i32,
    pub ocs_status: i32,
    /// Technical (redacted): Nextcloud's own words or the transport's.
    pub message: String,
    pub timed_out: bool,
}

impl OcsError {
    pub fn is_error(&self) -> bool {
        self.status == 0 || self.status >= 400 || (self.ocs_status != 0 && self.ocs_status >= 400)
    }

    /// "auth" | "forbidden" | "not-found" | "share" (refused: a weak password, a policy) |
    /// "server" | "network" | "timeout" | "parse".
    pub fn code(&self) -> &'static str {
        if self.status == 0 {
            return if self.timed_out { "timeout" } else { "network" };
        }
        if self.status == 401 {
            return "auth";
        }
        if self.status == 403 && self.ocs_status != 403 {
            return "forbidden";
        }
        if self.status == 404 || self.ocs_status == 404 {
            return "not-found";
        }
        if self.status >= 500 {
            return "server";
        }
        if self.status == 200 && self.ocs_status == 0 {
            return "parse";
        }
        "share"
    }
}

/// An answer: the error (if any) and the value.
pub type Done<T> = Box<dyn FnOnce(Option<OcsError>, T)>;
pub type Finished = Box<dyn FnOnce(Option<OcsError>)>;

/// The server's address from what the user typed ([`nextcloud_dav_url`]'s rules: a scheme when
/// none, the web UI's and DAV's parts dropped).
fn server_base(server: &str) -> String {
    let dav = nextcloud_dav_url(server, "x", "");
    match dav.find("/remote.php/dav/files/") {
        Some(at) => dav[..at].to_owned(),
        None => trim_trailing_slashes(&dav).to_owned(),
    }
}

/// "2026-12-31 00:00:00" (Nextcloud) or "2026-12-31".
fn date_of(value: &Value) -> Option<Date> {
    iso_date_from_text(left(&value.to_qstring(), 10))
}

fn share_of(o: &Value) -> Share {
    let id = o.get("id");
    let named = |key: &str| o.get(key).as_str().is_some_and(|s| !s.is_empty());
    Share {
        id: if id.is_double() {
            id.to_integer().to_string()
        } else {
            id.to_qstring()
        },
        url: o.get("url").to_qstring(),
        token: o.get("token").to_qstring(),
        path: o.get("path").to_qstring(),
        expires: date_of(o.get("expiration")),
        // A link with a password names it (hashed) in `password` or `share_with`.
        has_password: named("password") || named("share_with"),
    }
}

fn share_type(o: &Value) -> i32 {
    let v = o.get("share_type");
    if v.is_double() {
        v.to_int()
    } else {
        string_to_i32(&v.to_qstring()).unwrap_or(0)
    }
}

/// The shared folder's path as OCS names it: "/" + the folder ("Publiczne/Przepisy" →
/// "/Publiczne/Przepisy").
pub fn share_path(folder: &str) -> String {
    let path = folder.trim().trim_start_matches('/').trim_end_matches('/');
    format!("/{path}")
}

struct Inner {
    server: String,
    authorization: String,
    _secret_password: ScopedSecret<'static>,
    _secret_token: ScopedSecret<'static>,
    transport: Rc<dyn HttpTransport>,
    timeout_ms: Cell<i32>,
}

pub struct OcsShareClient {
    inner: Rc<Inner>,
}

impl std::fmt::Debug for OcsShareClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OcsShareClient")
            .field("server", &self.inner.server)
            .finish_non_exhaustive()
    }
}

type Answer = Box<dyn FnOnce(Option<OcsError>, Value)>;

impl OcsShareClient {
    /// `server`: as the user typed it ([`nextcloud_dav_url`]'s rules).
    pub fn new(
        server: &str,
        username: &str,
        password: &str,
        transport: Rc<dyn HttpTransport>,
    ) -> Self {
        let authorization = basic_auth(username, password);
        let token = authorization
            .split_once(' ')
            .map_or(String::new(), |(_, t)| t.to_owned());
        OcsShareClient {
            inner: Rc::new(Inner {
                server: server_base(server),
                authorization,
                _secret_password: ScopedSecret::new(password),
                _secret_token: ScopedSecret::new(token),
                transport,
                timeout_ms: Cell::new(60_000),
            }),
        }
    }

    /// "https://cloud.example.com" (sub-path kept, no trailing slash).
    pub fn server_url(&self) -> &str {
        &self.inner.server
    }

    pub fn set_timeout_ms(&self, ms: i32) {
        self.inner.timeout_ms.set(ms);
    }

    fn call(&self, method: &str, path: &str, form: &[(&str, String)], done: Answer) {
        let inner = &self.inner;
        // (The values are percent-encoded here: a form's '+', '&' and '=' stay in their value.)
        let items: Vec<String> = form
            .iter()
            .map(|(key, value)| format!("{key}={}", percent_encoded(value)))
            .collect();
        let (mut query, body) = if method == "GET" {
            (items.join("&"), String::new())
        } else {
            (String::new(), items.join("&"))
        };
        if !query.is_empty() {
            query.push('&');
        }
        query.push_str("format=json");
        let mut url = Url::new(&format!("{}{SHARES_PATH}{path}", inner.server));
        url.set_query(&query);
        let mut request = TransportRequest::new(method, &url.to_encoded());
        request.timeout_ms = inner.timeout_ms.get();
        request.headers = vec![
            ("Authorization".to_owned(), inner.authorization.clone()),
            ("OCS-APIRequest".to_owned(), "true".to_owned()),
            ("Accept".to_owned(), "application/json".to_owned()),
            ("X-Requested-With".to_owned(), "XMLHttpRequest".to_owned()),
        ];
        if method != "GET" && method != "DELETE" {
            request.headers.push((
                "Content-Type".to_owned(),
                "application/x-www-form-urlencoded".to_owned(),
            ));
            request.body = body.into_bytes();
        }
        let weak = Rc::downgrade(inner);
        inner.transport.send(
            request,
            Box::new(move |response: TransportResponse| {
                if weak.upgrade().is_none() {
                    return;
                }
                let document = parse(&response.body).unwrap_or(Value::Undefined);
                let ocs = document.get("ocs");
                let meta = ocs.get("meta");
                let mut error = OcsError {
                    status: response.status,
                    timed_out: response.timed_out,
                    ocs_status: meta.get("statuscode").to_int(),
                    message: String::new(),
                };
                error.message = redact(&if response.status == 0 {
                    response.network_error.clone()
                } else {
                    meta.get("message").to_qstring()
                });
                let empty = ocs.as_object().is_none_or(|o| o.is_empty());
                if response.status == 0
                    || response.status >= 400
                    || error.ocs_status >= 400
                    || empty
                {
                    if error.message.is_empty() {
                        error.message = format!("HTTP {}", response.status);
                    }
                    done(Some(error), Value::Undefined);
                    return;
                }
                done(None, ocs.get("data").clone());
            }),
        );
    }

    /// The public link of `path` (`None`: none).
    pub fn find(&self, path: &str, done: Done<Option<Share>>) {
        self.call(
            "GET",
            "",
            &[("path", path.to_owned()), ("reshares", "false".to_owned())],
            Box::new(move |error, data| {
                // A folder that is not shared at all: 404 from older servers.
                if let Some(e) = &error {
                    if e.code() == "not-found" {
                        done(None, None);
                    } else {
                        done(error, None);
                    }
                    return;
                }
                if let Some(shares) = data.as_array() {
                    for o in shares {
                        if share_type(o) == PUBLIC_LINK {
                            done(None, Some(share_of(o)));
                            return;
                        }
                    }
                }
                done(None, None);
            }),
        );
    }

    /// A share by id (`None`: gone).
    pub fn get(&self, id: &str, done: Done<Option<Share>>) {
        self.call(
            "GET",
            &format!("/{}", percent_encoded(id)),
            &[],
            Box::new(move |error, data| {
                if let Some(e) = &error {
                    if e.code() == "not-found" {
                        done(None, None);
                    } else {
                        done(error, None);
                    }
                    return;
                }
                let o = match data.as_array() {
                    Some(list) => list.first().cloned().unwrap_or(Value::Undefined),
                    None => data,
                };
                let empty = o.as_object().is_none_or(|object| object.is_empty());
                if empty || share_type(&o) != PUBLIC_LINK {
                    done(None, None);
                    return;
                }
                done(None, Some(share_of(&o)));
            }),
        );
    }

    /// A read-only public link to the folder `path`; `password` "" for none, `expires` `None` for
    /// none.
    pub fn create(&self, path: &str, password: &str, expires: Option<Date>, done: Done<Share>) {
        let mut form: Vec<(&str, String)> = vec![
            ("path", path.to_owned()),
            ("shareType", PUBLIC_LINK.to_string()),
            ("permissions", READ_ONLY.to_string()),
        ];
        if !password.is_empty() {
            form.push(("password", password.to_owned()));
        }
        if expires.is_some() {
            form.push(("expireDate", iso_date_text(&expires)));
        }
        self.call(
            "POST",
            "",
            &form,
            Box::new(move |error, data| {
                if error.is_some() {
                    done(error, Share::default());
                    return;
                }
                let share = share_of(&data);
                if share.id.is_empty() || share.url.is_empty() {
                    let parse = OcsError {
                        status: 200,
                        message: "No share in the answer".to_owned(),
                        ..OcsError::default()
                    };
                    done(Some(parse), share);
                    return;
                }
                done(None, share);
            }),
        );
    }

    /// Set the link's password ("" removes it).
    pub fn set_password(&self, id: &str, password: &str, done: Finished) {
        self.call(
            "PUT",
            &format!("/{}", percent_encoded(id)),
            &[("password", password.to_owned())],
            Box::new(move |error, _| done(error)),
        );
    }

    /// Set its expiry date (`None` removes it).
    pub fn set_expires(&self, id: &str, expires: Option<Date>, done: Finished) {
        self.call(
            "PUT",
            &format!("/{}", percent_encoded(id)),
            &[("expireDate", iso_date_text(&expires))],
            Box::new(move |error, _| done(error)),
        );
    }

    pub fn remove(&self, id: &str, done: Finished) {
        self.call(
            "DELETE",
            &format!("/{}", percent_encoded(id)),
            &[],
            Box::new(move |error, _| {
                done(match error {
                    Some(e) if e.code() == "not-found" => None,
                    other => other,
                })
            }),
        );
    }
}
