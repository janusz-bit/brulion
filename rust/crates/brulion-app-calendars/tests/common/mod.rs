//! Shared test harness for `brulion-app-calendars`: in-memory [`FakeCalDav`] server over
//! [`FakeClockTimers`] (matching `tests/core/caldav/fakecaldav.{h,cpp}`) and [`TestWorkspace`]
//! pairing `Vault`, `VaultIndex`, `FakeCalendarsHost`, `FakeFeedTransport`, and
//! [`WorkspaceCalendars`].
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::LazyLock;

use brulion_app_calendars::fake_host::{FakeCalendarsHost, FakeClockTimers, FakeFeedTransport};
use brulion_app_calendars::{
    CalendarsEvent, CalendarsHost, DiscoveredCalendarRow, WorkspaceCalendars,
};
use brulion_caldav::digest::md5_hex;
use brulion_index::VaultIndex;
use brulion_notebook::{dialect_config, follow_events};
use brulion_qt::{base64, string_to_i32, to_html_escaped};
use brulion_qurl::Url;
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::Callback;
use brulion_vault::{ChangeSource, MemFs, Vault, VaultClock, VaultEvent, VaultFs};
use jiff::civil::{date, time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use regex::Regex;

/// Standard ICS feed fixture from `tst_workspace_calendars.cpp`.
pub const FEED: &[u8] = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:\xC5\x9Awi\xC4\x99ta\r\n\
BEGIN:VEVENT\r\nUID:s1\r\nDTSTART;VALUE=DATE:20261111\r\nRRULE:FREQ=YEARLY\r\n\
SUMMARY:\xC5\x9Awi\xC4\x99to Niepodleg\xC5\x82o\xC5\x9Bci\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15H\r\nEND:VALARM\r\n\
BEGIN:VALARM\r\nACTION:AUDIO\r\nTRIGGER:-PT16H\r\nEND:VALARM\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

pub fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw zone bundled")
}

pub fn warsaw_ts(y: i16, m: i8, d: i8, h: i8, min: i8) -> Timestamp {
    date(y, m, d)
        .to_datetime(time(h, min, 0, 0))
        .to_zoned_datetime(warsaw())
        .expect("valid Warsaw time")
        .timestamp()
}

pub fn warsaw_zdt(y: i16, m: i8, d: i8, h: i8, min: i8) -> ZonedDateTime {
    date(y, m, d)
        .to_datetime(time(h, min, 0, 0))
        .to_zoned_datetime(warsaw())
        .expect("valid Warsaw time")
}

pub fn utc_ts(y: i16, m: i8, d: i8, h: i8, min: i8) -> Timestamp {
    date(y, m, d)
        .to_datetime(time(h, min, 0, 0))
        .to_zoned_datetime(TimeZone::UTC)
        .expect("valid UTC time")
        .timestamp()
}

pub fn vevent(uid: &str, lines: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n{lines}\
         END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

pub fn vtodo(uid: &str, lines: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:{uid}\r\n{lines}\
         END:VTODO\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

// ---- FakeCalDav ---------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct FakeOptions {
    pub origin: String,
    pub user: String,
    pub password: String,
    pub root: String,
    pub digest: bool,
    pub well_known: bool,
    pub sync_collection: bool,
    pub multiget: bool,
    pub put_etag: bool,
    pub privileges: bool,
    pub outbox: bool,
    pub prefix: String,
    pub addresses: Vec<String>,
}

impl Default for FakeOptions {
    fn default() -> Self {
        Self {
            origin: "https://dav.example.pl".to_owned(),
            user: "jan".to_owned(),
            password: "hasło-źdźbło 1".to_owned(),
            root: "/dav/".to_owned(),
            digest: false,
            well_known: true,
            sync_collection: true,
            multiget: true,
            put_etag: true,
            privileges: true,
            outbox: true,
            prefix: "d".to_owned(),
            addresses: vec![
                "mailto:Jan.Kowalski@example.pl".to_owned(),
                "MAILTO:jan@example.pl".to_owned(),
                "mailto:JAN@example.pl".to_owned(),
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeMember {
    pub data: Vec<u8>,
    pub etag: String,
}

#[derive(Debug, Clone)]
pub struct FakeCalendar {
    pub name: String,
    pub color: String,
    pub components: Vec<String>,
    pub read_only: bool,
    pub members: BTreeMap<String, FakeMember>,
    pub ctag: i32,
}

impl Default for FakeCalendar {
    fn default() -> Self {
        Self {
            name: String::new(),
            color: String::new(),
            components: vec!["VEVENT".to_owned(), "VTODO".to_owned()],
            read_only: false,
            members: BTreeMap::new(),
            ctag: 1,
        }
    }
}

impl FakeCalendar {
    pub fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LoggedRequest {
    pub method: String,
    pub path: String,
    pub depth: String,
    pub if_match: String,
    pub if_none_match: String,
    pub body: Vec<u8>,
    pub authorized: bool,
}

pub type FakeHook = Rc<dyn Fn(&TransportRequest, &str) -> Option<TransportResponse>>;

struct Change {
    token: i32,
    slug: String,
    name: String,
}

struct FakeState {
    options: FakeOptions,
    calendars: BTreeMap<String, FakeCalendar>,
    changes: Vec<Change>,
    token: i32,
    first_token: i32,
    etag: i32,
    nonce: String,
    requests: Vec<LoggedRequest>,
    hook: Option<FakeHook>,
}

/// In-memory CalDAV server implementing [`HttpTransport`].
pub struct FakeCalDav {
    timers: FakeClockTimers,
    state: RefCell<FakeState>,
}

fn escape(text: &str) -> String {
    to_html_escaped(text).into_owned()
}

fn status(code: i32) -> TransportResponse {
    TransportResponse {
        status: code,
        ..TransportResponse::default()
    }
}

fn normalize_etag(value: &str) -> String {
    let mut v = value.trim();
    if let Some(rest) = v.strip_prefix("W/") {
        v = rest;
    }
    v.replace('"', "")
}

static AUTH_PARAM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([a-zA-Z]+)=("([^"]*)"|[^, \t\n\x0B\x0C\r]+)"#)
        .expect("auth param pattern is valid")
});

static TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<[^>]*sync-token>([^<]*)</[^>]*sync-token>").expect("sync-token pattern is valid")
});

static HREF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[^>]*href>([^<]+)</[^>]*href>").expect("href pattern is valid"));

fn auth_params(header: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for m in AUTH_PARAM.captures_iter(header) {
        let quoted = m.get(3).is_some_and(|g| !g.as_str().is_empty()) || m[2].starts_with('"');
        let value = if quoted {
            m.get(3).map_or("", |g| g.as_str())
        } else {
            &m[2]
        };
        out.insert(m[1].to_ascii_lowercase(), value.to_owned());
    }
    out
}

impl FakeCalDav {
    pub fn new(timers: FakeClockTimers, options: FakeOptions) -> Rc<Self> {
        Rc::new(Self {
            timers,
            state: RefCell::new(FakeState {
                options,
                calendars: BTreeMap::new(),
                changes: Vec::new(),
                token: 100,
                first_token: 100,
                etag: 0,
                nonce: "bm9uY2UtYnJ1bGlvbg".to_owned(),
                requests: Vec::new(),
                hook: None,
            }),
        })
    }

    pub fn with_defaults(timers: FakeClockTimers) -> Rc<Self> {
        Self::new(timers, FakeOptions::default())
    }

    pub fn options(&self) -> FakeOptions {
        self.state.borrow().options.clone()
    }

    pub fn set_options(&self, f: impl FnOnce(&mut FakeOptions)) {
        f(&mut self.state.borrow_mut().options);
    }

    pub fn set_hook(
        &self,
        hook: impl Fn(&TransportRequest, &str) -> Option<TransportResponse> + 'static,
    ) {
        self.state.borrow_mut().hook = Some(Rc::new(hook));
    }

    pub fn clear_hook(&self) {
        self.state.borrow_mut().hook = None;
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.state.borrow().options.origin)
    }

    pub fn add_calendar(&self, slug: &str, calendar: FakeCalendar) {
        self.state
            .borrow_mut()
            .calendars
            .insert(slug.to_owned(), calendar);
    }

    pub fn remove_calendar(&self, slug: &str) {
        self.state.borrow_mut().calendars.remove(slug);
    }

    pub fn put_member(&self, slug: &str, name: &str, data: &[u8]) -> String {
        self.state.borrow_mut().put_member_inner(slug, name, data)
    }

    pub fn remove_member(&self, slug: &str, name: &str) {
        self.state.borrow_mut().remove_member_inner(slug, name);
    }

    pub fn member(&self, slug: &str, name: &str) -> Option<FakeMember> {
        self.state
            .borrow()
            .calendars
            .get(slug)
            .and_then(|c| c.members.get(name))
            .cloned()
    }

    pub fn member_names(&self, slug: &str) -> Vec<String> {
        self.state
            .borrow()
            .calendars
            .get(slug)
            .map(|c| c.members.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn requests(&self) -> Vec<LoggedRequest> {
        self.state.borrow().requests.clone()
    }

    pub fn clear_log(&self) {
        self.state.borrow_mut().requests.clear();
    }
}

impl FakeState {
    fn principal_path(&self) -> String {
        format!("{}principals/{}/", self.options.root, self.options.user)
    }

    fn home_path(&self) -> String {
        format!("{}calendars/{}/", self.options.root, self.options.user)
    }

    fn new_etag(&mut self) -> String {
        self.etag += 1;
        format!("e{}", self.etag)
    }

    fn log_change(&mut self, slug: &str, name: &str) {
        self.token += 1;
        let token = self.token;
        self.changes.push(Change {
            token,
            slug: slug.to_owned(),
            name: name.to_owned(),
        });
        if let Some(c) = self.calendars.get_mut(slug) {
            c.ctag += 1;
        }
    }

    fn put_member_inner(&mut self, slug: &str, name: &str, data: &[u8]) -> String {
        let etag = self.new_etag();
        let cal = self.calendars.entry(slug.to_owned()).or_default();
        cal.members.insert(
            name.to_owned(),
            FakeMember {
                data: data.to_vec(),
                etag: etag.clone(),
            },
        );
        self.log_change(slug, name);
        etag
    }

    fn remove_member_inner(&mut self, slug: &str, name: &str) {
        let removed = self
            .calendars
            .get_mut(slug)
            .and_then(|c| c.members.remove(name))
            .is_some();
        if removed {
            self.log_change(slug, name);
        }
    }

    fn tag(&self, name: &str) -> String {
        if self.options.prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{}:{name}", self.options.prefix)
        }
    }

    fn ns_decl(&self) -> String {
        let dav = if self.options.prefix.is_empty() {
            "xmlns=\"DAV:\"".to_owned()
        } else {
            format!("xmlns:{}=\"DAV:\"", self.options.prefix)
        };
        format!(
            "{dav} xmlns:c=\"urn:ietf:params:xml:ns:caldav\" \
             xmlns:cs=\"http://calendarserver.org/ns/\" \
             xmlns:a=\"http://apple.com/ns/ical/\""
        )
    }

    fn multistatus(&self, inner: &str, extra: &str) -> Vec<u8> {
        let ms = self.tag("multistatus");
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<{ms} {}>{inner}{extra}</{ms}>",
            self.ns_decl()
        )
        .into_bytes()
    }

    fn calendar_props(&self, slug: &str, c: &FakeCalendar) -> String {
        let mut props = format!(
            "<{rt}><{col}/><c:calendar/></{rt}>",
            rt = self.tag("resourcetype"),
            col = self.tag("collection"),
        );
        props.push_str(&format!(
            "<{dn}>{}</{dn}>",
            escape(&c.name),
            dn = self.tag("displayname"),
        ));
        if !c.color.is_empty() {
            props.push_str(&format!(
                "<a:calendar-color>{}FF</a:calendar-color>",
                c.color.to_ascii_uppercase()
            ));
        }
        props.push_str("<c:supported-calendar-component-set>");
        for comp in &c.components {
            props.push_str(&format!("<c:comp name=\"{comp}\"/>"));
        }
        props.push_str("</c:supported-calendar-component-set>");
        props.push_str(&format!("<cs:getctag>ctag-{slug}-{}</cs:getctag>", c.ctag));
        if self.options.sync_collection {
            props.push_str(&format!(
                "<{st}>http://dav.example.pl/sync/{}</{st}>",
                self.token,
                st = self.tag("sync-token"),
            ));
        }
        if self.options.privileges {
            let ps = self.tag("current-user-privilege-set");
            let p = self.tag("privilege");
            let r = self.tag("read");
            let w = self.tag("write");
            props.push_str(&format!("<{ps}><{p}><{r}/></{p}>"));
            if !c.read_only {
                props.push_str(&format!("<{p}><{w}/></{p}>"));
            }
            props.push_str(&format!("</{ps}>"));
        }
        props
    }

    fn authorized(&self, request: &TransportRequest) -> bool {
        let header = request.header("authorization");
        if !self.options.digest {
            let Some(rest) = header.strip_prefix("Basic ") else {
                return false;
            };
            let decoded =
                String::from_utf8(base64::decode_lenient(rest.as_bytes())).unwrap_or_default();
            return decoded == format!("{}:{}", self.options.user, self.options.password);
        }
        let Some(rest) = header.strip_prefix("Digest ") else {
            return false;
        };
        let p = auth_params(rest);
        if p.get("username").map(String::as_str) != Some(self.options.user.as_str())
            || p.get("nonce").map(String::as_str) != Some(self.nonce.as_str())
        {
            return false;
        }
        let ha1 =
            md5_hex(format!("{}:Fake:{}", self.options.user, self.options.password).as_bytes());
        let uri = p.get("uri").map_or("", String::as_str);
        let nc = p.get("nc").map_or("", String::as_str);
        let cnonce = p.get("cnonce").map_or("", String::as_str);
        let ha2 = md5_hex(format!("{}:{uri}", request.method).as_bytes());
        let expected = md5_hex(format!("{ha1}:{}:{nc}:{cnonce}:auth:{ha2}", self.nonce).as_bytes());
        p.get("response").map(String::as_str) == Some(expected.as_str())
    }

    fn unauthorized(&self) -> TransportResponse {
        let mut r = status(401);
        let value = if self.options.digest {
            format!(
                "Digest realm=\"Fake\", nonce=\"{}\", qop=\"auth\", algorithm=MD5",
                self.nonce
            )
        } else {
            "Basic realm=\"Fake\"".to_owned()
        };
        r.headers.insert("www-authenticate".to_owned(), value);
        r
    }

    fn handle(
        &mut self,
        request: &TransportRequest,
        raw_path: &str,
        log: &mut LoggedRequest,
    ) -> TransportResponse {
        if raw_path == "/.well-known/caldav" {
            if !self.options.well_known {
                return status(404);
            }
            let mut r = status(301);
            r.headers
                .insert("location".to_owned(), self.options.root.clone());
            return r;
        }
        log.authorized = self.authorized(request);
        if !log.authorized {
            return self.unauthorized();
        }
        let path = if raw_path.is_empty() { "/" } else { raw_path };
        let with_slash = if path.ends_with('/') {
            path.to_owned()
        } else {
            format!("{path}/")
        };
        let ok = format!("<{s}>HTTP/1.1 200 OK</{s}>", s = self.tag("status"));
        let response_el = |this: &FakeState, href: &str, props: &str| {
            format!(
                "<{r}><{h}>{}</{h}><{ps}><{p}>{props}</{p}>{ok}</{ps}></{r}>",
                escape(href),
                r = this.tag("response"),
                h = this.tag("href"),
                ps = this.tag("propstat"),
                p = this.tag("prop"),
            )
        };
        let home = self.home_path();
        let (slug, name) = if let Some(rest) = path.strip_prefix(&home) {
            let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
            (
                parts.first().copied().unwrap_or("").to_owned(),
                parts.get(1).copied().unwrap_or("").to_owned(),
            )
        } else {
            (String::new(), String::new())
        };
        let calendar_exists = !slug.is_empty() && self.calendars.contains_key(&slug);

        if request.method == "PROPFIND" {
            if with_slash == "/" || with_slash == self.options.root {
                let mut r = status(207);
                let props = format!(
                    "<{cup}><{h}>{}</{h}></{cup}><{rt}><{col}/></{rt}>",
                    self.principal_path(),
                    cup = self.tag("current-user-principal"),
                    h = self.tag("href"),
                    rt = self.tag("resourcetype"),
                    col = self.tag("collection"),
                );
                r.body = self.multistatus(&response_el(self, &with_slash, &props), "");
                return r;
            }
            if with_slash == self.principal_path() {
                let mut r = status(207);
                let mut addresses = String::new();
                let h = self.tag("href");
                for a in &self.options.addresses {
                    addresses.push_str(&format!("<{h}>{a}</{h}>"));
                }
                addresses.push_str(&format!("<{h}>{}</{h}>", self.principal_path()));
                let outbox = if self.options.outbox {
                    format!(
                        "<c:schedule-outbox-URL><{h}>{}outbox/{}/</{h}></c:schedule-outbox-URL>",
                        self.options.root, self.options.user
                    )
                } else {
                    String::new()
                };
                let props = format!(
                    "<c:calendar-home-set><{h}>{home}</{h}></c:calendar-home-set>\
                     <{dn}>{}</{dn}><{rt}><{col}/><{pr}/></{rt}>\
                     <c:calendar-user-address-set>{addresses}</c:calendar-user-address-set>{outbox}",
                    self.options.user,
                    dn = self.tag("displayname"),
                    rt = self.tag("resourcetype"),
                    col = self.tag("collection"),
                    pr = self.tag("principal"),
                );
                r.body = self.multistatus(&response_el(self, &with_slash, &props), "");
                return r;
            }
            if with_slash == home {
                let mut inner = response_el(
                    self,
                    &home,
                    &format!(
                        "<{rt}><{col}/></{rt}>",
                        rt = self.tag("resourcetype"),
                        col = self.tag("collection"),
                    ),
                );
                if log.depth == "1" {
                    for (cal_slug, cal) in &self.calendars {
                        let props = self.calendar_props(cal_slug, cal);
                        inner.push_str(&response_el(self, &format!("{home}{cal_slug}/"), &props));
                    }
                    inner.push_str(&response_el(
                        self,
                        &format!("{home}inbox/"),
                        &format!(
                            "<{rt}><{col}/><c:schedule-inbox/></{rt}>",
                            rt = self.tag("resourcetype"),
                            col = self.tag("collection"),
                        ),
                    ));
                }
                let mut r = status(207);
                r.body = self.multistatus(&inner, "");
                return r;
            }
            if calendar_exists && name.is_empty() {
                let c = &self.calendars[&slug];
                let props = self.calendar_props(&slug, c);
                let mut inner = response_el(self, &format!("{home}{slug}/"), &props);
                if log.depth == "1" {
                    let etag_tag = self.tag("getetag");
                    let rt_tag = self.tag("resourcetype");
                    let ct_tag = self.tag("getcontenttype");
                    for (m_name, m) in &c.members {
                        inner.push_str(&response_el(
                            self,
                            &format!("{home}{slug}/{m_name}"),
                            &format!(
                                "<{etag_tag}>\"{}\"</{etag_tag}><{rt_tag}/><{ct_tag}>text/calendar; charset=utf-8</{ct_tag}>",
                                m.etag
                            ),
                        ));
                    }
                }
                let mut r = status(207);
                r.body = self.multistatus(&inner, "");
                return r;
            }
            return status(404);
        }

        if request.method == "REPORT" {
            if !calendar_exists || !name.is_empty() {
                return status(404);
            }
            let body = String::from_utf8_lossy(&request.body);
            if body.contains("sync-collection") {
                if !self.options.sync_collection {
                    return status(501);
                }
                let token = TOKEN_RE
                    .captures(&body)
                    .map_or("", |m| m.get(1).map_or("", |g| g.as_str()).trim());
                let since = if token.is_empty() {
                    -1
                } else {
                    string_to_i32(token.rsplit('/').next().unwrap_or("")).unwrap_or(0)
                };
                if !token.is_empty() && since < self.first_token {
                    let mut r = status(403);
                    r.body = b"<?xml version=\"1.0\"?><d:error xmlns:d=\"DAV:\"><d:valid-sync-token/></d:error>".to_vec();
                    return r;
                }
                let c = &self.calendars[&slug];
                let mut names: Vec<String> = Vec::new();
                if since < 0 {
                    names = c.members.keys().cloned().collect();
                } else {
                    for ch in &self.changes {
                        if ch.token > since && ch.slug == slug && !names.contains(&ch.name) {
                            names.push(ch.name.clone());
                        }
                    }
                }
                let mut inner = String::new();
                let etag_tag = self.tag("getetag");
                let resp_tag = self.tag("response");
                let href_tag = self.tag("href");
                let stat_tag = self.tag("status");
                for n in &names {
                    let href = format!("{home}{slug}/{n}");
                    if let Some(m) = c.members.get(n) {
                        inner.push_str(&response_el(
                            self,
                            &href,
                            &format!("<{etag_tag}>\"{}\"</{etag_tag}>", m.etag),
                        ));
                    } else {
                        inner.push_str(&format!(
                            "<{resp_tag}><{href_tag}>{}</{href_tag}><{stat_tag}>HTTP/1.1 404 Not Found</{stat_tag}></{resp_tag}>",
                            escape(&href)
                        ));
                    }
                }
                let mut r = status(207);
                let extra = format!(
                    "<{st}>http://dav.example.pl/sync/{}</{st}>",
                    self.token,
                    st = self.tag("sync-token"),
                );
                r.body = self.multistatus(&inner, &extra);
                return r;
            }
            if body.contains("calendar-multiget") {
                if !self.options.multiget {
                    return status(501);
                }
                let c = &self.calendars[&slug];
                let mut inner = String::new();
                let etag_tag = self.tag("getetag");
                let resp_tag = self.tag("response");
                let href_tag = self.tag("href");
                let stat_tag = self.tag("status");
                for m in HREF_RE.captures_iter(&body) {
                    let href = Url::new(&m[1]).path_decoded();
                    let n = href.rsplit('/').next().unwrap_or("");
                    if let Some(member) = c.members.get(n) {
                        let data = String::from_utf8_lossy(&member.data);
                        inner.push_str(&response_el(
                            self,
                            &href,
                            &format!(
                                "<{etag_tag}>\"{}\"</{etag_tag}><c:calendar-data>{}</c:calendar-data>",
                                member.etag,
                                escape(&data)
                            ),
                        ));
                    } else {
                        inner.push_str(&format!(
                            "<{resp_tag}><{href_tag}>{}</{href_tag}><{stat_tag}>HTTP/1.1 404 Not Found</{stat_tag}></{resp_tag}>",
                            escape(&href)
                        ));
                    }
                }
                let mut r = status(207);
                r.body = self.multistatus(&inner, "");
                return r;
            }
            return status(400);
        }

        if !calendar_exists || name.is_empty() {
            return status(if request.method == "PUT" { 409 } else { 404 });
        }
        if request.method == "GET" {
            let Some(m) = self.calendars[&slug].members.get(&name) else {
                return status(404);
            };
            let mut r = status(200);
            r.body = m.data.clone();
            r.headers
                .insert("etag".to_owned(), format!("\"{}\"", m.etag));
            r.headers.insert(
                "content-type".to_owned(),
                "text/calendar; charset=utf-8".to_owned(),
            );
            return r;
        }
        if request.method == "PUT" {
            let read_only = self.calendars[&slug].read_only;
            if read_only {
                return status(403);
            }
            let existing = self.calendars[&slug]
                .members
                .get(&name)
                .map(|m| m.etag.clone());
            let exists = existing.is_some();
            if !log.if_none_match.is_empty() && exists {
                return status(412);
            }
            if !log.if_match.is_empty()
                && existing
                    .as_deref()
                    .is_none_or(|e| normalize_etag(&log.if_match) != e)
            {
                return status(412);
            }
            let etag = self.put_member_inner(&slug, &name, &request.body);
            let mut r = status(if exists { 204 } else { 201 });
            if self.options.put_etag {
                r.headers.insert("etag".to_owned(), format!("\"{etag}\""));
            }
            return r;
        }
        if request.method == "DELETE" {
            let read_only = self.calendars[&slug].read_only;
            if read_only {
                return status(403);
            }
            let Some(existing) = self.calendars[&slug]
                .members
                .get(&name)
                .map(|m| m.etag.clone())
            else {
                return status(404);
            };
            if !log.if_match.is_empty() && normalize_etag(&log.if_match) != existing {
                return status(412);
            }
            self.remove_member_inner(&slug, &name);
            return status(204);
        }
        status(405)
    }
}

impl HttpTransport for FakeCalDav {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let url = Url::new(&request.url);
        let mut log = LoggedRequest {
            method: request.method.clone(),
            path: url.path_decoded(),
            depth: request.header("depth"),
            if_match: request.header("if-match"),
            if_none_match: request.header("if-none-match"),
            body: request.body.clone(),
            authorized: false,
        };
        let (expected_host, hook) = {
            let st = self.state.borrow();
            (Url::new(&st.options.origin).host(), st.hook.clone())
        };
        let response = if expected_host != url.host() {
            TransportResponse {
                network_error: format!("Host {} not found", url.host()),
                ..TransportResponse::default()
            }
        } else if let Some(r) = hook.and_then(|h| h(&request, &log.path)) {
            r
        } else {
            let path = log.path.clone();
            self.state.borrow_mut().handle(&request, &path, &mut log)
        };
        self.state.borrow_mut().requests.push(log);
        self.timers.post(move || done(response));
    }
}

// ---- TestWorkspace ------------------------------------------------------------------------------

struct FixedVaultClock {
    ms: i64,
    zone: TimeZone,
}

impl VaultClock for FixedVaultClock {
    fn now_ms(&self) -> i64 {
        self.ms
    }

    fn time_zone(&self) -> TimeZone {
        self.zone.clone()
    }
}

/// Test fixture mirroring `TestWorkspaceCalendars` in `tst_workspace_calendars.cpp`.
pub struct TestWorkspace {
    pub fs: Arc<MemFs>,
    pub host: Rc<FakeCalendarsHost>,
    pub server: Rc<FakeCalDav>,
    pub feeds: Rc<FakeFeedTransport>,
    pub cal: WorkspaceCalendars,
    pub vault: Option<Rc<RefCell<Vault>>>,
    pub index: Option<Rc<RefCell<VaultIndex>>>,
}

impl Default for TestWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl TestWorkspace {
    pub fn new() -> Self {
        let now = warsaw_ts(2026, 11, 20, 10, 0);
        let host = FakeCalendarsHost::new(now, Some(warsaw()));
        host.set_fixed_wall_clock(Some(now));
        let server = FakeCalDav::with_defaults(host.timers_wheel().clone());
        let feeds = Rc::new(FakeFeedTransport::new(host.timers_wheel().clone()));
        let cal = WorkspaceCalendars::new(Rc::clone(&host) as Rc<dyn CalendarsHost>);
        cal.set_transports(
            Some(Rc::clone(&server) as Rc<dyn HttpTransport>),
            Some(Rc::clone(&feeds) as Rc<dyn HttpTransport>),
        );
        cal.set_secrets_folder("/secrets");
        cal.set_automatic(false);
        cal.set_online_check(|| true);
        cal.set_zone(Some(warsaw()));
        cal.set_language("pl");
        let fs = Arc::new(MemFs::new());
        let mut ws = Self {
            fs,
            host,
            server,
            feeds,
            cal,
            vault: None,
            index: None,
        };
        ws.open("/notes", "/state");
        assert!(ws.cal.available());
        ws.cal.take_events();
        ws
    }

    /// Opens (or switches to) a notebook at `(notes_dir, state_dir)`.
    pub fn open(&mut self, notes_dir: &str, state_dir: &str) {
        self.fs.mkdir_p(notes_dir);
        self.fs.mkdir_p(state_dir);
        let now = warsaw_ts(2026, 11, 20, 10, 0);
        let clock: Arc<dyn VaultClock> = Arc::new(FixedVaultClock {
            ms: now.as_millisecond(),
            zone: warsaw(),
        });
        let fs_dyn: Arc<dyn VaultFs> = Arc::clone(&self.fs) as Arc<dyn VaultFs>;
        let mut vault = Vault::new(notes_dir, state_dir, fs_dyn, clock);
        vault.open().expect("vault opens");
        let dialect = dialect_config(vault.config());
        let mut index = VaultIndex::new(dialect);
        for f in vault.markdown_files() {
            if let Some(text) = vault.read_text(&f.path) {
                index.update(&f.path, &text);
            }
        }
        let vault_rc = Rc::new(RefCell::new(vault));
        let index_rc = Rc::new(RefCell::new(index));
        self.cal.attach(&vault_rc, Some(&index_rc));
        self.vault = Some(vault_rc);
        self.index = Some(index_rc);
    }

    /// Drains all posted tasks, 0 ms coalesce timers, and keeps `VaultIndex` in sync with `Vault`.
    pub fn wait_idle(&self) {
        for _ in 0..8 {
            self.host.drain();
            self.sync_vault_events();
            if !self.cal.running() {
                break;
            }
        }
        self.host.drain();
        self.sync_vault_events();
        assert!(!self.cal.running(), "calendars did not become idle");
    }

    /// Advances virtual timers by `delta_ms` and keeps `VaultIndex` in sync with `Vault`.
    pub fn advance(&self, delta_ms: i64) {
        self.host.advance(delta_ms);
        self.sync_vault_events();
    }

    /// Replays `Vault::take_events()` into `VaultIndex` and `WorkspaceCalendars::notify_changes`.
    pub fn sync_vault_events(&self) {
        let (Some(vault), Some(index)) = (&self.vault, &self.index) else {
            return;
        };
        let events = vault.borrow_mut().take_events();
        if events.is_empty() {
            return;
        }
        let mut changes = Vec::new();
        for ev in &events {
            if let VaultEvent::Changed { changes: list, .. } = ev {
                changes.extend(list.iter().cloned());
            }
        }
        {
            let mut v = vault.borrow_mut();
            let mut i = index.borrow_mut();
            follow_events(&mut v, &mut i, events);
        }
        if !changes.is_empty() {
            self.cal.notify_changes(&changes);
        }
    }

    pub fn read_note(&self, path: &str) -> String {
        let Some(vault) = &self.vault else {
            return String::new();
        };
        vault.borrow_mut().read_text(path).unwrap_or_default()
    }

    pub fn note_exists(&self, path: &str) -> bool {
        let Some(vault) = &self.vault else {
            return false;
        };
        vault.borrow_mut().exists(path)
    }

    pub fn write_note(&self, path: &str, text: &str, source: ChangeSource) {
        let Some(vault) = &self.vault else {
            return;
        };
        if let Some(slash) = path.rfind('/') {
            let folder = &path[..slash];
            if !folder.is_empty() {
                vault.borrow_mut().create_folder(folder);
            }
        }
        assert!(vault.borrow_mut().write_text(path, text, source));
        self.sync_vault_events();
    }

    /// Runs `discover()` and returns `(ok, message, calendars)` from the emitted `Discovered` event.
    pub fn discover_sync(
        &self,
        server: &str,
        user: &str,
        password: &str,
    ) -> (bool, String, Vec<DiscoveredCalendarRow>) {
        self.cal.take_events();
        self.cal.discover(server, user, password);
        self.host.drain();
        for ev in self.cal.take_events() {
            if let CalendarsEvent::Discovered {
                ok,
                message,
                calendars,
            } = ev
            {
                return (ok, message, calendars);
            }
        }
        panic!("expected CalendarsEvent::Discovered");
    }

    /// Adds the server's `"praca"` calendar containing `member` as `stand.ics` and returns its id.
    pub fn add_praca(&self, member: &[u8]) -> String {
        self.server
            .add_calendar("praca", FakeCalendar::named("Praca"));
        self.server.put_member("praca", "stand.ics", member);
        let password = self.server.options().password;
        let (ok, msg, found) = self.discover_sync(&self.server.url("/"), "jan", &password);
        assert!(ok, "discovery failed: {msg}");
        let url = found[0].url.clone();
        let account = self
            .cal
            .add_account(&self.server.url("/"), "jan", &password, &[url], &[]);
        assert!(!account.is_empty());
        self.wait_idle();
        self.cal.writable_calendars()[0].id.clone()
    }
}
