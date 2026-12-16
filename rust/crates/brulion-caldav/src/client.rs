//! The CalDAV client (RFC 4791, RFC 6578, RFC 6764) over the sync module's [`HttpTransport`]
//! (the host's `Http` through [`brulion_sync::http::HostTransport`]): discovery (the address given,
//! its /.well-known/caldav, current-user-principal, calendar-home-set, the calendars with their
//! names, colours, components, privileges, ctag and sync token), the changes of a calendar since a
//! sync token (sync-collection; a refused token or a server without it: every member's ETag,
//! compared by the caller), calendar-multiget (else GET one by one), and writes with If-Match /
//! If-None-Match. Basic authentication, and Digest when the server asks for it (Baïkal, some Radicale
//! setups). The password travels only to the account's server, or to another host of the same site
//! over https (iCloud keeps calendars on p…-caldav.icloud.com) (`client.h`, `client.cpp`).
//!
//! Single-threaded (R7): the callbacks run on the host's thread, the state is `Rc` / `RefCell`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_log::{ScopedSecret, redact};
use brulion_qt::{base64, percent_decoded, simplified, starts_with_ignoring_case, string_to_i32};
use brulion_qurl::Url;
use brulion_sync::errors::{WebDavError, WebDavErrorCode};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use jiff::Timestamp;
use regex::Regex;

use crate::davxml::{
    DavResponse, Multistatus, NS_APPLE, NS_CALDAV, NS_CALENDAR_SERVER, NS_DAV, PropValue,
    calendar_multiget, parse_multistatus, propfind_calendar_state, propfind_calendars,
    propfind_etags, propfind_home_set, propfind_principal, sync_collection,
};
use crate::digest::{md5_hex, sha256_hex};
use crate::events::{normalized_color, participant_address};
use crate::freebusy::{
    AttendeeBusy, BusyPeriod, free_busy_query_body, free_busy_request, parse_free_busy,
    parse_schedule_response,
};
pub use crate::urls::may_carry_credentials;
use crate::urls::{resolve, with_slash};

/// PCRE's `\s` without Unicode properties: ASCII white space.
const SP: &str = r"[ \t\n\x0B\x0C\r]";

/// A calendar collection of an account.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CalendarInfo {
    /// Absolute address, ending in "/".
    pub url: String,
    /// displayname ("" none).
    pub name: String,
    /// "#rrggbb" ("" none).
    pub color: String,
    pub description: String,
    /// "VEVENT", "VTODO" — empty: the server does not say (both).
    pub components: Vec<String>,
    /// No write privilege.
    pub read_only: bool,
    /// calendarserver getctag ("" none).
    pub ctag: String,
    /// DAV:sync-token ("" none: no sync-collection).
    pub sync_token: String,
    /// apple calendar-order.
    pub order: i32,
}

impl CalendarInfo {
    pub fn holds_events(&self) -> bool {
        self.components.is_empty() || self.components.iter().any(|c| c == "VEVENT")
    }

    pub fn holds_tasks(&self) -> bool {
        self.components.is_empty() || self.components.iter().any(|c| c == "VTODO")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Discovery {
    pub principal_url: String,
    pub home_url: String,
    /// The principal's calendar-user-address-set (RFC 6638): how invitations name the account —
    /// `participant_address()` form ("jan@example.pl"; a URI as written).
    pub addresses: Vec<String>,
    /// The principal's schedule-outbox-URL (RFC 6638; "" none): where free/busy of others is asked.
    pub outbox_url: String,
    /// By order, then name.
    pub calendars: Vec<CalendarInfo>,
    pub error: WebDavError,
}

/// A member of a calendar: its address (an absolute path, decoded), ETag and — fetched — data.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteResource {
    pub path: String,
    pub etag: String,
    pub data: Vec<u8>,
}

/// What changed in a calendar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangeSet {
    /// New or changed members (ETags; no data yet).
    pub changed: Vec<RemoteResource>,
    /// Members gone since the token (sync-collection only).
    pub removed: Vec<String>,
    /// The token to ask with next time ("" none).
    pub sync_token: String,
    /// The server listed every member (no token, a refused one, no sync-collection): `changed`
    /// holds all of them and `removed` is empty — whatever the caller knew and is not listed is gone.
    /// Not set for a listing the server cut short (507 on the calendar itself): then only what is
    /// listed is compared, nothing is taken as gone, and `sync_token` is empty.
    pub complete: bool,
    pub error: WebDavError,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WriteResult {
    /// The new ETag ("" when the server sent none: fetch it).
    pub etag: String,
    /// Where it was written (a server may choose another name: Location).
    pub path: String,
    pub error: WebDavError,
}

type OnceBox<T> = Box<dyn FnOnce(T)>;

/// A callback that runs once and can be handed to several branches of a chain (only one of which
/// runs).
struct Done<T>(Rc<RefCell<Option<OnceBox<T>>>>);

impl<T> Clone for Done<T> {
    fn clone(&self) -> Self {
        Done(Rc::clone(&self.0))
    }
}

impl<T> Done<T> {
    fn new(f: impl FnOnce(T) + 'static) -> Done<T> {
        Done(Rc::new(RefCell::new(Some(Box::new(f)))))
    }

    fn call(&self, value: T) {
        let f = self.0.borrow_mut().take();
        if let Some(f) = f {
            f(value);
        }
    }
}

/// `"W/\"abc\""` / `"\"abc\""` / `"abc"` → `abc`.
pub fn normalize_etag(etag: &str) -> String {
    let mut etag = etag.trim();
    if let Some(rest) = etag.strip_prefix("W/") {
        etag = rest;
    }
    let mut out = if etag.len() >= 2 && etag.starts_with('"') && etag.ends_with('"') {
        etag[1..etag.len() - 1].to_owned()
    } else {
        etag.to_owned()
    };
    out = out.replace("&quot;", "\"");
    out
}

fn quoted_etag(etag: &str) -> String {
    format!("\"{etag}\"")
}

static REFUSED_REDIRECT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^Refused to follow a redirect to ([^ \t\n\x0B\x0C\r]+)\n?$")
        .expect("the redirect pattern is valid")
});

/// "Refused to follow a redirect to <url>" (the host's transport refuses other servers): the
/// target, to follow by hand when it may carry the password.
fn refused_redirect(network_error: &str) -> Option<Url> {
    let m = REFUSED_REDIRECT.captures(network_error)?;
    Some(Url::new(&m[1]))
}

static DIGEST_PARAM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"([A-Za-z0-9_-]+){SP}*={SP}*("((?:[^"\\]|\\.)*)"|[^, \t\n\x0B\x0C\r]+)"#
    ))
    .expect("the digest parameter pattern is valid")
});

/// Digest challenge parameters (RFC 7616), names lower-cased.
fn digest_params(header: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let lower_at = header.to_ascii_lowercase().find("digest");
    let Some(at) = lower_at else {
        return out;
    };
    let rest = &header[(at + 6).min(header.len())..];
    for m in DIGEST_PARAM.captures_iter(rest) {
        // A Basic challenge after the Digest one ends it.
        let quoted = m.get(3).is_some_and(|g| !g.as_str().is_empty()) || m[2].starts_with('"');
        let value = if quoted {
            m.get(3).map_or("", |g| g.as_str())
        } else {
            &m[2]
        };
        out.insert(brulion_util::unicode::to_lower(&m[1]), value.to_owned());
    }
    out
}

fn shown(url: &Url) -> String {
    url.to_string_removing(true, false, false)
}

fn error_for(r: &TransportResponse, what: &str, url: &Url) -> WebDavError {
    let shown = shown(url);
    if r.too_large {
        return WebDavError::make(
            WebDavErrorCode::Oversized,
            format!("{what}: the answer is too large"),
            shown,
        );
    }
    if r.status == 0 {
        return WebDavError::make(
            if r.timed_out {
                WebDavErrorCode::Timeout
            } else {
                WebDavErrorCode::Network
            },
            redact(&format!("{what}: {}", r.network_error)),
            shown,
        );
    }
    WebDavError::from_status(r.status, format!("{what} answered {}", r.status), shown)
}

fn parse_error(what: &str, why: &str, url: &Url) -> WebDavError {
    WebDavError::make(WebDavErrorCode::Parse, format!("{what}: {why}"), shown(url))
}

fn calendar_from(resp: &DavResponse, base: &Url) -> CalendarInfo {
    let mut info = CalendarInfo {
        url: resolve(base, &resp.href).to_encoded(),
        ..CalendarInfo::default()
    };
    if !info.url.ends_with('/') {
        info.url.push('/');
    }
    info.name = simplified(&resp.text(NS_DAV, "displayname"));
    info.color = normalized_color(&resp.text(NS_APPLE, "calendar-color"));
    info.description = resp
        .text(NS_CALDAV, "calendar-description")
        .trim()
        .to_owned();
    if let Some(comps) = resp.prop(NS_CALDAV, "supported-calendar-component-set") {
        info.components = comps.components.clone();
    }
    if let Some(privs) = resp.prop(NS_DAV, "current-user-privilege-set") {
        let c = &privs.children;
        let has = |name: &str| c.iter().any(|x| x == name);
        info.read_only = !(has("write") || has("write-content") || has("all") || has("bind"));
    }
    info.ctag = resp.text(NS_CALENDAR_SERVER, "getctag").trim().to_owned();
    info.sync_token = resp.text(NS_DAV, "sync-token").trim().to_owned();
    info.order = string_to_i32(resp.text(NS_APPLE, "calendar-order").trim()).unwrap_or(0);
    info
}

/// The calendar-user-address-set of a principal's answer, `participant_address()` form, without
/// repeats.
fn addresses_of(ms: &Multistatus) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for resp in &ms.responses {
        let Some(set) = resp.prop(NS_CALDAV, "calendar-user-address-set") else {
            continue;
        };
        for href in &set.hrefs {
            let address = participant_address(&percent_decoded(href));
            if !address.is_empty() && !out.contains(&address) {
                out.push(address);
            }
        }
    }
    out
}

/// The principal's schedule-outbox-URL, absolute ("" none).
fn outbox_of(ms: &Multistatus, principal: &Url) -> String {
    for resp in &ms.responses {
        if let Some(outbox) = resp.prop(NS_CALDAV, "schedule-outbox-URL")
            && let Some(first) = outbox.hrefs.first()
        {
            return resolve(principal, first).to_encoded();
        }
    }
    String::new()
}

fn is_calendar(resp: &DavResponse) -> bool {
    resp.prop(NS_DAV, "resourcetype")
        .is_some_and(|t| t.children.iter().any(|c| c == "calendar"))
}

fn first_href(p: Option<&PropValue>) -> Option<&String> {
    p.and_then(|p| p.hrefs.first())
}

/// The address a request line names: path and query.
fn request_uri(url: &Url) -> String {
    let encoded = url.to_encoded();
    let after = encoded.find("://").map_or(0, |i| i + 3);
    match encoded[after..].find('/') {
        Some(slash) => encoded[after + slash..].to_owned(),
        None => "/".to_owned(),
    }
}

struct ClientState {
    timeout_ms: i32,
    browser: bool,
    requests: i32,
    // Digest (RFC 7616), once the server asked for it.
    digest: bool,
    challenge: HashMap<String, String>,
    nonce_count: u32,
}

struct Private {
    transport: Rc<dyn HttpTransport>,
    server: Url,
    user: String,
    password: String,
    _secret: ScopedSecret<'static>,
    state: RefCell<ClientState>,
}

type Reply = Box<dyn FnOnce(TransportResponse)>;

impl Private {
    fn authorization(&self, method: &str, url: &Url) -> String {
        let mut st = self.state.borrow_mut();
        if !st.digest {
            return format!(
                "Basic {}",
                base64::encode(format!("{}:{}", self.user, self.password).as_bytes())
            );
        }
        let get = |name: &str| st.challenge.get(name).cloned().unwrap_or_default();
        let algorithm = st
            .challenge
            .get("algorithm")
            .cloned()
            .unwrap_or_else(|| "MD5".to_owned());
        let sha256 = starts_with_ignoring_case(&algorithm, "SHA-256");
        let sess = brulion_qt::ends_with_ignoring_case(&algorithm, "-sess");
        let hash = |data: &str| {
            if sha256 {
                sha256_hex(data.as_bytes())
            } else {
                md5_hex(data.as_bytes())
            }
        };
        let realm = get("realm");
        let nonce = get("nonce");
        let uri = request_uri(url);
        let qop = get("qop");
        let qop_auth = qop.split(',').any(|p| p == "auth" || p == " auth");
        let cnonce = brulion_util::strings::random_text("0123456789abcdef", 16);
        st.nonce_count += 1;
        let nc = format!("{:08x}", st.nonce_count);
        let mut ha1 = hash(&format!("{}:{realm}:{}", self.user, self.password));
        if sess {
            ha1 = hash(&format!("{ha1}:{nonce}:{cnonce}"));
        }
        let ha2 = hash(&format!("{method}:{uri}"));
        let response = if qop_auth {
            hash(&format!("{ha1}:{nonce}:{nc}:{cnonce}:auth:{ha2}"))
        } else {
            hash(&format!("{ha1}:{nonce}:{ha2}"))
        };
        let mut h = format!(
            "Digest username=\"{}\", realm=\"{realm}\", nonce=\"{nonce}\", uri=\"{uri}\", response=\"{response}\", algorithm={algorithm}",
            self.user
        );
        if qop_auth {
            h.push_str(&format!(", qop=auth, nc={nc}, cnonce=\"{cnonce}\""));
        }
        if let Some(opaque) = st.challenge.get("opaque") {
            h.push_str(&format!(", opaque=\"{opaque}\""));
        }
        h
    }

    fn send(
        me: &Rc<Private>,
        method: &str,
        url: &Url,
        body: Vec<u8>,
        headers: Vec<(String, String)>,
        done: Reply,
        attempt: u32,
    ) {
        let mut request = TransportRequest::new(method, &url.to_encoded());
        request.body.clone_from(&body);
        request.headers.clone_from(&headers);
        let browser;
        {
            let st = me.state.borrow();
            request.timeout_ms = st.timeout_ms;
            browser = st.browser;
        }
        request.timeout_while_idle = true;
        request.max_body_bytes = MAX_ANSWER_BYTES;
        if !body.is_empty() && !request.has_header("Content-Type") {
            request.headers.push((
                "Content-Type".to_owned(),
                "application/xml; charset=utf-8".to_owned(),
            ));
        }
        if !browser {
            request
                .headers
                .push(("User-Agent".to_owned(), "Brulion".to_owned()));
        }
        if may_carry_credentials(&me.server, url) {
            let authorization = me.authorization(method, url);
            request
                .headers
                .push(("Authorization".to_owned(), authorization));
        }
        me.state.borrow_mut().requests += 1;
        let weak = Rc::downgrade(me);
        let method = method.to_owned();
        let url = url.clone();
        me.transport.send(
            request,
            Box::new(move |response: TransportResponse| {
                let Some(me) = weak.upgrade() else {
                    return;
                };
                if response.status == 401 && attempt < 2 {
                    let params = digest_params(&response.header("www-authenticate"));
                    if let Some(nonce) = params.get("nonce") {
                        let stale = params
                            .get("stale")
                            .is_some_and(|s| brulion_qt::eq_ignoring_case(s, "true"));
                        let fresh = {
                            let st = me.state.borrow();
                            !st.digest || stale || st.challenge.get("nonce") != Some(nonce)
                        };
                        if fresh {
                            {
                                let mut st = me.state.borrow_mut();
                                st.digest = true;
                                st.challenge = params;
                                st.nonce_count = 0;
                            }
                            Private::send(&me, &method, &url, body, headers, done, attempt + 1);
                            return;
                        }
                    }
                }
                // A redirect the transport refused (another server): followed when the password may
                // go there.
                if response.status == 0
                    && attempt < 5
                    && let Some(target) = refused_redirect(&response.network_error)
                    && target.is_valid()
                    && may_carry_credentials(&me.server, &target)
                {
                    Private::send(&me, &method, &target, body, headers, done, attempt + 1);
                    return;
                }
                if matches!(response.status, 301 | 302 | 307 | 308) && attempt < 5 {
                    let location = response.header("location");
                    if !location.is_empty() {
                        let target = resolve(&url, &location);
                        if target.is_valid() && may_carry_credentials(&me.server, &target) {
                            Private::send(&me, &method, &target, body, headers, done, attempt + 1);
                            return;
                        }
                    }
                }
                done(response);
            }),
        );
    }

    fn propfind(
        me: &Rc<Private>,
        url: &Url,
        depth: &str,
        body: Vec<u8>,
        done: Box<dyn FnOnce(Multistatus, TransportResponse)>,
    ) {
        Private::send(
            me,
            "PROPFIND",
            url,
            body,
            vec![("Depth".to_owned(), depth.to_owned())],
            Box::new(move |r: TransportResponse| {
                let ms = if r.status == 207 {
                    parse_multistatus(&r.body, 100_000)
                } else {
                    Multistatus {
                        error: "no multistatus".to_owned(),
                        ..Multistatus::default()
                    }
                };
                done(ms, r);
            }),
            0,
        );
    }
}

pub const DEFAULT_TIMEOUT_MS: i32 = 60_000;
pub const MULTIGET_BATCH: usize = 50;
pub const MAX_ANSWER_BYTES: i64 = 64 * 1024 * 1024;

/// The CalDAV client of one account.
pub struct CalDavClient {
    d: Rc<Private>,
}

impl std::fmt::Debug for CalDavClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CalDavClient")
            .field("user", &self.d.user)
            .finish_non_exhaustive()
    }
}

/// The home's calendars, once a principal is known: PROPFIND of the principal, then of its home.
fn from_principal(me: &Rc<Private>, principal: Url, done: Done<Discovery>) {
    let me2 = Rc::clone(me);
    let asked = principal.clone();
    Private::propfind(
        me,
        &principal,
        "0",
        propfind_home_set(),
        Box::new(move |ms, r| {
            let mut result = Discovery {
                principal_url: asked.to_encoded(),
                ..Discovery::default()
            };
            if r.status != 207 {
                result.error = error_for(&r, "PROPFIND principal", &asked);
                done.call(result);
                return;
            }
            let mut home = asked.clone();
            result.addresses = addresses_of(&ms);
            result.outbox_url = outbox_of(&ms, &asked);
            for resp in &ms.responses {
                if let Some(first) = first_href(resp.prop(NS_CALDAV, "calendar-home-set")) {
                    home = resolve(&asked, first);
                    break;
                }
            }
            result.home_url = home.to_encoded();
            let home_url = home.clone();
            Private::propfind(
                &me2,
                &home,
                "1",
                propfind_calendars(),
                Box::new(move |list, lr| {
                    if lr.status != 207 || !list.ok() {
                        result.error = if lr.status == 207 {
                            parse_error("PROPFIND home", &list.error, &home_url)
                        } else {
                            error_for(&lr, "PROPFIND home", &home_url)
                        };
                        done.call(result);
                        return;
                    }
                    for resp in &list.responses {
                        if is_calendar(resp) {
                            result.calendars.push(calendar_from(resp, &home_url));
                        }
                    }
                    result.calendars.sort_by(|a, b| {
                        a.order
                            .cmp(&b.order)
                            .then_with(|| brulion_text::compare_names(&a.name, &b.name))
                    });
                    done.call(result);
                }),
            );
        }),
    );
}

impl CalDavClient {
    /// `server`: the account's address as given (where the password may go,
    /// [`may_carry_credentials`]).
    pub fn new(
        transport: Rc<dyn HttpTransport>,
        server: &Url,
        user: &str,
        password: &str,
    ) -> CalDavClient {
        CalDavClient {
            d: Rc::new(Private {
                transport,
                server: server.clone(),
                user: user.to_owned(),
                password: password.to_owned(),
                _secret: ScopedSecret::new(password),
                state: RefCell::new(ClientState {
                    timeout_ms: DEFAULT_TIMEOUT_MS,
                    browser: false,
                    requests: 0,
                    digest: false,
                    challenge: HashMap::new(),
                    nonce_count: 0,
                }),
            }),
        }
    }

    pub fn set_timeout(&self, msec: i32) {
        self.d.state.borrow_mut().timeout_ms = msec;
    }

    /// In the browser the page sends no User-Agent of its own.
    pub fn set_browser(&self, browser: bool) {
        self.d.state.borrow_mut().browser = browser;
    }

    pub fn server(&self) -> Url {
        self.d.server.clone()
    }

    pub fn user(&self) -> String {
        self.d.user.clone()
    }

    /// Requests sent so far, answered or not (statistics).
    pub fn request_count(&self) -> i32 {
        self.d.state.borrow().requests
    }

    /// The absolute URL of a member's path on the calendar's server.
    pub fn url_of(&self, calendar: &Url, path: &str) -> Url {
        url_with_path(calendar, path)
    }

    /// A server's href (relative, absolute path or full URL, percent-encoded) as a member path.
    pub fn path_of(base: &Url, href: &str) -> String {
        resolve(base, href.trim()).path_decoded()
    }

    /// Find the account's calendars: the address itself, then its /.well-known/caldav (a server
    /// that redirects is followed), then the principal and its calendar home set.
    pub fn discover(&self, done: impl FnOnce(Discovery) + 'static) {
        let me = Rc::clone(&self.d);
        let server = me.server.clone();
        let done = Done::new(done);
        // 1. The address itself: a principal, a home or a calendar.
        let me2 = Rc::clone(&me);
        let asked = server.clone();
        Private::propfind(
            &me,
            &server,
            "0",
            propfind_principal(),
            Box::new(move |ms, r| {
                if r.status == 401 {
                    done.call(Discovery {
                        error: error_for(&r, "PROPFIND", &asked),
                        ..Discovery::default()
                    });
                    return;
                }
                if r.status == 207 && ms.ok() {
                    for resp in &ms.responses {
                        if is_calendar(resp) {
                            // A calendar's own address: that calendar alone.
                            let server = asked.clone();
                            let done = done.clone();
                            Private::propfind(
                                &me2,
                                &asked,
                                "0",
                                propfind_calendars(),
                                Box::new(move |one, or| {
                                    let mut result = Discovery {
                                        home_url: server.to_encoded(),
                                        ..Discovery::default()
                                    };
                                    if or.status != 207 {
                                        result.error = error_for(&or, "PROPFIND calendar", &server);
                                    } else {
                                        for c in &one.responses {
                                            if is_calendar(c) {
                                                result.calendars.push(calendar_from(c, &server));
                                            }
                                        }
                                    }
                                    done.call(result);
                                }),
                            );
                            return;
                        }
                        if let Some(first) = first_href(resp.prop(NS_DAV, "current-user-principal"))
                        {
                            from_principal(&me2, resolve(&asked, first), done);
                            return;
                        }
                        if first_href(resp.prop(NS_CALDAV, "calendar-home-set")).is_some() {
                            // the principal's own address
                            from_principal(&me2, asked.clone(), done);
                            return;
                        }
                    }
                }
                // 2. The well-known address (RFC 6764).
                let well_known = resolve(&asked, "/.well-known/caldav");
                let me3 = Rc::clone(&me2);
                let server = asked.clone();
                let known = well_known.clone();
                Private::propfind(
                    &me2,
                    &well_known,
                    "0",
                    propfind_principal(),
                    Box::new(move |wk, wr| {
                        if wr.status == 207 && wk.ok() {
                            for resp in &wk.responses {
                                if let Some(first) =
                                    first_href(resp.prop(NS_DAV, "current-user-principal"))
                                {
                                    from_principal(&me3, resolve(&known, first), done);
                                    return;
                                }
                            }
                        }
                        let mut result = Discovery::default();
                        if wr.status == 401 || wr.status == 0 {
                            result.error = error_for(&wr, "PROPFIND /.well-known/caldav", &known);
                        } else {
                            result.error = WebDavError::make(
                                WebDavErrorCode::NotFound,
                                format!(
                                    "No CalDAV account at {} (no current-user-principal)",
                                    shown(&server)
                                ),
                                shown(&server),
                            );
                        }
                        done.call(result);
                    }),
                );
            }),
        );
    }

    /// The calendars of a calendar home.
    pub fn list_calendars(
        &self,
        home: &Url,
        done: impl FnOnce(Vec<CalendarInfo>, WebDavError) + 'static,
    ) {
        let home = home.clone();
        let asked = home.clone();
        Private::propfind(
            &self.d,
            &asked,
            "1",
            propfind_calendars(),
            Box::new(move |ms, r| {
                if r.status != 207 || !ms.ok() {
                    let error = if r.status == 207 {
                        parse_error("PROPFIND home", &ms.error, &home)
                    } else {
                        error_for(&r, "PROPFIND home", &home)
                    };
                    done(Vec::new(), error);
                    return;
                }
                let out: Vec<CalendarInfo> = ms
                    .responses
                    .iter()
                    .filter(|resp| is_calendar(resp))
                    .map(|resp| calendar_from(resp, &home))
                    .collect();
                done(out, WebDavError::default());
            }),
        );
    }

    /// One calendar's ctag and sync token (cheap: Depth 0).
    pub fn calendar_state(
        &self,
        calendar: &Url,
        done: impl FnOnce(CalendarInfo, WebDavError) + 'static,
    ) {
        let calendar = calendar.clone();
        let asked = calendar.clone();
        Private::propfind(
            &self.d,
            &asked,
            "0",
            propfind_calendar_state(),
            Box::new(move |ms, r| {
                if r.status != 207 || !ms.ok() || ms.responses.is_empty() {
                    let error = if r.status == 207 {
                        parse_error("PROPFIND calendar", &ms.error, &calendar)
                    } else {
                        error_for(&r, "PROPFIND calendar", &calendar)
                    };
                    done(CalendarInfo::default(), error);
                    return;
                }
                done(
                    calendar_from(&ms.responses[0], &calendar),
                    WebDavError::default(),
                );
            }),
        );
    }

    /// What changed since `sync_token` ("" or refused: everything, `complete`).
    pub fn changes(
        &self,
        calendar: &Url,
        sync_token: &str,
        done: impl FnOnce(ChangeSet) + 'static,
    ) {
        let me = Rc::clone(&self.d);
        let own = with_slash(&calendar.path_decoded());
        let done = Done::new(done);
        if sync_token.is_empty() {
            list_all(&me, calendar.clone(), own, done);
            return;
        }
        let state = Rc::new(RefCell::new(SyncLoop::default()));
        ask_changes(
            me,
            calendar.clone(),
            own,
            sync_token.to_owned(),
            state,
            done,
        );
    }

    /// The busy periods of `calendar` in [`from`, `to`) as the server tells them (RFC 4791 §7.10
    /// free-busy-query: needs the read-free-busy privilege; 403/501 when the server gives none).
    pub fn free_busy(
        &self,
        calendar: &Url,
        from: Timestamp,
        to: Timestamp,
        done: impl FnOnce(Vec<BusyPeriod>, WebDavError) + 'static,
    ) {
        let calendar = calendar.clone();
        Private::send(
            &self.d,
            "REPORT",
            &calendar.clone(),
            free_busy_query_body(from, to),
            vec![("Depth".to_owned(), "1".to_owned())],
            Box::new(move |r: TransportResponse| {
                if r.status != 200 {
                    done(
                        Vec::new(),
                        error_for(&r, "REPORT free-busy-query", &calendar),
                    );
                    return;
                }
                done(parse_free_busy(&r.body, 10_000), WebDavError::default());
            }),
            0,
        );
    }

    /// The free/busy of `attendees` in [`from`, `to`), asked by `organizer` (one of the account's
    /// addresses) through the account's schedule `outbox` (RFC 6638 §5: a POST their servers
    /// answer). `now` names the request (the C++ reads the clock).
    pub fn attendees_busy(
        &self,
        outbox: &Url,
        organizer: &str,
        attendees: &[String],
        window: (Timestamp, Timestamp),
        now: Timestamp,
        done: impl FnOnce(Vec<AttendeeBusy>, WebDavError) + 'static,
    ) {
        let uid = format!("brulion-fb-{}", now.as_millisecond());
        let outbox = outbox.clone();
        Private::send(
            &self.d,
            "POST",
            &outbox.clone(),
            free_busy_request(organizer, attendees, window.0, window.1, &uid, now),
            vec![(
                "Content-Type".to_owned(),
                "text/calendar; charset=utf-8; method=REQUEST".to_owned(),
            )],
            Box::new(move |r: TransportResponse| {
                if r.status != 200 {
                    done(Vec::new(), error_for(&r, "POST schedule-outbox", &outbox));
                    return;
                }
                done(
                    parse_schedule_response(&r.body, 200),
                    WebDavError::default(),
                );
            }),
            0,
        );
    }

    /// The data of `paths` (members of `calendar`): calendar-multiget in batches, else GET each;
    /// a member a multiget answers neither with its data nor as gone (404, 410) is fetched with a
    /// GET. Members the server no longer has are left out; any other failure is an error.
    pub fn fetch(
        &self,
        calendar: &Url,
        paths: &[String],
        done: impl FnOnce(Vec<RemoteResource>, WebDavError) + 'static,
    ) {
        let state = Rc::new(RefCell::new(FetchState {
            queue: paths.to_vec(),
            retry: Vec::new(),
            out: Vec::new(),
            multiget: true,
        }));
        fetch_next(
            Rc::clone(&self.d),
            calendar.clone(),
            state,
            Done::new(move |(out, error)| done(out, error)),
        );
    }

    /// PUT `data` (text/calendar) at `path`: `if_match` the ETag it must still have; "" = a new
    /// member (If-None-Match: *). 412: changed meanwhile (Precondition).
    pub fn put(
        &self,
        path: &str,
        data: &[u8],
        if_match: &str,
        done: impl FnOnce(WriteResult) + 'static,
    ) {
        let url = url_with_path(&self.d.server, path);
        let mut headers = vec![(
            "Content-Type".to_owned(),
            "text/calendar; charset=utf-8".to_owned(),
        )];
        if if_match.is_empty() {
            headers.push(("If-None-Match".to_owned(), "*".to_owned()));
        } else {
            headers.push(("If-Match".to_owned(), quoted_etag(if_match)));
        }
        let path = path.to_owned();
        let sent = url.clone();
        Private::send(
            &self.d,
            "PUT",
            &sent,
            data.to_vec(),
            headers,
            Box::new(move |r: TransportResponse| {
                let mut result = WriteResult {
                    path: path.clone(),
                    ..WriteResult::default()
                };
                if matches!(r.status, 200 | 201 | 204) {
                    result.etag = normalize_etag(&r.header("etag"));
                    let location = r.header("location");
                    if !location.is_empty() {
                        result.path = CalDavClient::path_of(&url, &location);
                    }
                } else {
                    result.error = error_for(&r, "PUT", &url);
                }
                done(result);
            }),
            0,
        );
    }

    /// DELETE `path` if it still has `if_match` ("" = whatever it is). A member already gone is
    /// fine.
    pub fn remove(&self, path: &str, if_match: &str, done: impl FnOnce(WebDavError) + 'static) {
        let url = url_with_path(&self.d.server, path);
        let mut headers = Vec::new();
        if !if_match.is_empty() {
            headers.push(("If-Match".to_owned(), quoted_etag(if_match)));
        }
        let sent = url.clone();
        Private::send(
            &self.d,
            "DELETE",
            &sent,
            Vec::new(),
            headers,
            Box::new(move |r: TransportResponse| {
                if matches!(r.status, 200 | 204 | 404 | 410) {
                    done(WebDavError::default());
                } else {
                    done(error_for(&r, "DELETE", &url));
                }
            }),
            0,
        );
    }
}

/// `url` with its path replaced by `path` (a decoded one) and no query or fragment.
fn url_with_path(base: &Url, path: &str) -> Url {
    let mut url = base.clone();
    url.set_path_decoded(path);
    let encoded_path = url.path_fully_encoded();
    let origin = base.to_encoded();
    let end = origin
        .find("://")
        .map(|i| {
            let after = i + 3;
            origin[after..]
                .find(['/', '?', '#'])
                .map_or(origin.len(), |p| after + p)
        })
        .unwrap_or(0);
    Url::new(&format!("{}{encoded_path}", &origin[..end]))
}

/// Every member with its ETag (no token, or a server without sync-collection).
fn list_all(me: &Rc<Private>, calendar: Url, own: String, done: Done<ChangeSet>) {
    let me2 = Rc::clone(me);
    let asked = calendar.clone();
    Private::propfind(
        me,
        &asked,
        "1",
        propfind_etags(),
        Box::new(move |ms, r| {
            let mut set = ChangeSet {
                complete: true,
                ..ChangeSet::default()
            };
            if r.status != 207 || !ms.ok() {
                set.error = if r.status == 207 {
                    parse_error("PROPFIND calendar", &ms.error, &calendar)
                } else {
                    error_for(&r, "PROPFIND calendar", &calendar)
                };
                done.call(set);
                return;
            }
            // 507 on the calendar itself: the server cut the listing short (RFC 4918 §11.5;
            // RFC 6578 §3.6), so what it left out is not gone.
            let mut truncated = false;
            for resp in &ms.responses {
                let path = CalDavClient::path_of(&calendar, &resp.href);
                if with_slash(&path) == own {
                    truncated = truncated || resp.status == 507;
                    continue;
                }
                if resp
                    .prop(NS_DAV, "resourcetype")
                    .is_some_and(|t| t.children.iter().any(|c| c == "collection"))
                {
                    continue;
                }
                set.changed.push(RemoteResource {
                    path,
                    etag: normalize_etag(&resp.text(NS_DAV, "getetag")),
                    data: Vec::new(),
                });
            }
            if truncated {
                // Only what was listed is compared; nothing is taken as removed, and no token is
                // kept, so the next run lists everything again.
                set.complete = false;
                done.call(set);
                return;
            }
            // The token for the next run (none: the ETags are compared again).
            Private::propfind(
                &me2,
                &calendar,
                "0",
                propfind_calendar_state(),
                Box::new(move |st, sr| {
                    if sr.status == 207
                        && let Some(first) = st.responses.first()
                    {
                        set.sync_token = first.text(NS_DAV, "sync-token").trim().to_owned();
                    }
                    done.call(set);
                }),
            );
        }),
    );
}

/// How many sync-collection rounds one run asks for before it gives up.
const MAX_SYNC_ROUNDS: u32 = 50;

#[derive(Default)]
struct SyncLoop {
    set: ChangeSet,
    rounds: u32,
}

/// sync-collection, repeated while the server says it cut the answer short (507 on the collection).
fn ask_changes(
    me: Rc<Private>,
    calendar: Url,
    own: String,
    token: String,
    state: Rc<RefCell<SyncLoop>>,
    done: Done<ChangeSet>,
) {
    let me2 = Rc::clone(&me);
    let asked = calendar.clone();
    Private::send(
        &me,
        "REPORT",
        &asked,
        sync_collection(&token),
        Vec::new(),
        Box::new(move |r: TransportResponse| {
            if r.status != 207 {
                // A refused token (403 / 409 valid-sync-token, 400) or no sync-collection.
                if matches!(
                    r.status,
                    400 | 403 | 404 | 405 | 409 | 412 | 415 | 422 | 501
                ) {
                    list_all(&me2, calendar, own, done);
                    return;
                }
                let mut s = state.borrow_mut();
                s.set.error = error_for(&r, "REPORT sync-collection", &calendar);
                let set = std::mem::take(&mut s.set);
                drop(s);
                done.call(set);
                return;
            }
            let ms = parse_multistatus(&r.body, 100_000);
            if !ms.ok() {
                let mut s = state.borrow_mut();
                s.set.error = parse_error("REPORT sync-collection", &ms.error, &calendar);
                let set = std::mem::take(&mut s.set);
                drop(s);
                done.call(set);
                return;
            }
            let mut more = false;
            let mut s = state.borrow_mut();
            for resp in &ms.responses {
                let path = CalDavClient::path_of(&calendar, &resp.href);
                if with_slash(&path) == own {
                    more = more || resp.status == 507;
                    continue;
                }
                s.set.changed.retain(|c| c.path != path);
                if resp.status == 404 || resp.status == 410 {
                    if !s.set.removed.contains(&path) {
                        s.set.removed.push(path);
                    }
                } else {
                    s.set.removed.retain(|p| *p != path);
                    s.set.changed.push(RemoteResource {
                        path,
                        etag: normalize_etag(&resp.text(NS_DAV, "getetag")),
                        data: Vec::new(),
                    });
                }
            }
            s.set.sync_token.clone_from(&ms.sync_token);
            s.rounds += 1;
            if more && !ms.sync_token.is_empty() {
                if s.rounds < MAX_SYNC_ROUNDS {
                    drop(s);
                    ask_changes(me2, calendar, own, ms.sync_token, state, done);
                    return;
                }
                // Still more after the last round: a token saved now would skip the rest for good.
                let set = ChangeSet {
                    error: WebDavError::make(
                        WebDavErrorCode::Http,
                        format!(
                            "REPORT sync-collection: the server still had more changes after \
                             {MAX_SYNC_ROUNDS} rounds"
                        ),
                        shown(&calendar),
                    ),
                    ..ChangeSet::default()
                };
                s.set = ChangeSet::default();
                drop(s);
                done.call(set);
                return;
            }
            let set = std::mem::take(&mut s.set);
            drop(s);
            done.call(set);
        }),
        0,
    );
}

struct FetchState {
    queue: Vec<String>,
    /// Members a multiget answered neither with their data nor as gone: fetched with a GET each.
    retry: Vec<String>,
    out: Vec<RemoteResource>,
    multiget: bool,
}

fn fetch_next(
    me: Rc<Private>,
    calendar: Url,
    state: Rc<RefCell<FetchState>>,
    done: Done<(Vec<RemoteResource>, WebDavError)>,
) {
    let (queue_empty, multiget, retry) = {
        let mut s = state.borrow_mut();
        let retry = (!s.retry.is_empty()).then(|| s.retry.remove(0));
        (s.queue.is_empty(), s.multiget, retry)
    };
    if retry.is_none() && queue_empty {
        let out = std::mem::take(&mut state.borrow_mut().out);
        done.call((out, WebDavError::default()));
        return;
    }
    if retry.is_some() || !multiget {
        let path = retry.unwrap_or_else(|| state.borrow_mut().queue.remove(0));
        let url = url_with_path(&calendar, &path);
        let me2 = Rc::clone(&me);
        let asked = url.clone();
        Private::send(
            &me,
            "GET",
            &asked,
            Vec::new(),
            vec![("Accept".to_owned(), "text/calendar".to_owned())],
            Box::new(move |r: TransportResponse| {
                if r.status == 200 {
                    state.borrow_mut().out.push(RemoteResource {
                        path: url.path_decoded(),
                        etag: normalize_etag(&r.header("etag")),
                        data: r.body,
                    });
                } else if r.status != 404 && r.status != 410 {
                    let out = std::mem::take(&mut state.borrow_mut().out);
                    done.call((out, error_for(&r, "GET", &url)));
                    return;
                }
                fetch_next(me2, calendar, state, done);
            }),
            0,
        );
        return;
    }
    let batch: Vec<String> = state
        .borrow()
        .queue
        .iter()
        .take(MULTIGET_BATCH)
        .cloned()
        .collect();
    let hrefs: Vec<String> = batch
        .iter()
        .map(|p| {
            let mut u = Url::new("");
            u.set_path_decoded(p);
            u.to_encoded()
        })
        .collect();
    let me2 = Rc::clone(&me);
    let asked = calendar.clone();
    Private::send(
        &me,
        "REPORT",
        &asked,
        calendar_multiget(&hrefs),
        vec![("Depth".to_owned(), "1".to_owned())],
        Box::new(move |r: TransportResponse| {
            if matches!(r.status, 400 | 403 | 405 | 415 | 501) {
                // GET them one by one
                state.borrow_mut().multiget = false;
                fetch_next(me2, calendar, state, done);
                return;
            }
            if r.status != 207 {
                let out = std::mem::take(&mut state.borrow_mut().out);
                done.call((out, error_for(&r, "REPORT calendar-multiget", &calendar)));
                return;
            }
            let ms = parse_multistatus(&r.body, 100_000);
            if !ms.ok() {
                let out = std::mem::take(&mut state.borrow_mut().out);
                done.call((
                    out,
                    parse_error("REPORT calendar-multiget", &ms.error, &calendar),
                ));
                return;
            }
            {
                let mut s = state.borrow_mut();
                // Members asked for that the answer settles: with their data, or gone.
                let mut answered: Vec<String> = Vec::new();
                for resp in &ms.responses {
                    let path = CalDavClient::path_of(&calendar, &resp.href);
                    if matches!(resp.status, 404 | 410) {
                        answered.push(path);
                        continue;
                    }
                    let Some(data) = resp.prop(NS_CALDAV, "calendar-data") else {
                        // A failed propstat (403, 500 …): only its successful props are kept.
                        continue;
                    };
                    answered.push(path.clone());
                    s.out.push(RemoteResource {
                        path,
                        etag: normalize_etag(&resp.text(NS_DAV, "getetag")),
                        data: data.text.clone().into_bytes(),
                    });
                }
                // Left out of the answer, or without data: a GET each, or the token saved after
                // this fetch would skip their change for good.
                let missing: Vec<String> = batch
                    .iter()
                    .filter(|p| !answered.contains(p))
                    .cloned()
                    .collect();
                s.retry.extend(missing);
                let taken = batch.len().min(s.queue.len());
                s.queue.drain(..taken);
            }
            fetch_next(me2, calendar, state, done);
        }),
        0,
    );
}
