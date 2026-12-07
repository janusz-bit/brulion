//! End-to-end integration tests for [`VaultCalendarFiles`], [`CaldavAlarmProvider`], and
//! [`CaldavSyncProvider`] backed directly by `brulion-caldav` over [`MemFs`] and an in-memory
//! CalDAV [`HttpTransport`].

mod common;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_background::{
    BackgroundCheckHost, BackgroundCheckSession, BackgroundTimer, CaldavAlarmProvider,
    CaldavSyncProvider, CalendarAlarmProvider, CalendarSyncProvider, CalendarSyncReport, Check,
    CheckEnv, Target, VaultCalendarFiles, caldav_password_path, clock_zoned,
};
use brulion_caldav::eventalarms::EventAlarmLimits;
use brulion_caldav::files::CalendarFiles;
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarState, CalendarStore, FeedMeta, Resource,
    Subscription,
};
use brulion_dates::UiLocale;
use brulion_index::VaultIndex;
use brulion_notebook::dialect_config;
use brulion_qt::{string_to_i32, to_html_escaped};
use brulion_qtjson::Object;
use brulion_qurl::Url;
use brulion_reminders::local;
use brulion_sync::basic_auth;
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::{Callback, LockAttempt, Post, StoreLocker};
use brulion_vault::{MemFs, Vault, VaultClock, VaultFs};
use common::{EventLoop, FakeTimer, FixedClock};
use jiff::civil::date;
use jiff::tz::TimeZone;

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw zone bundled")
}

fn warsaw_zoned(y: i16, m: i8, d: i8, h: i8, min: i8) -> jiff::ZonedDateTime {
    local(date(y, m, d).at(h, min, 0, 0), &warsaw()).expect("valid local wall time")
}

fn warsaw_ms(y: i16, m: i8, d: i8, h: i8, min: i8) -> i64 {
    warsaw_zoned(y, m, d, h, min).timestamp().as_millisecond()
}

fn journal() -> &'static str {
    "- [ ] Odebrać paczkę z paczkomatu ⏰ 2026-10-14 17:30\n\
     - ⏰! 2026-10-15 06:30 Pobudka — pociąg do Łodzi\n\
     - [x] Już zrobione ⏰ 2026-10-14 12:00 ✅ 2026-10-14\n"
}

fn notebook_in_mem(fs: &MemFs, root: &str, state_dir: &str, now_ms: i64) -> Target {
    fs.mkdir_p(root);
    fs.write_file(
        &format!("{root}/journals/2026-10-14.md"),
        journal().as_bytes(),
        Some(now_ms),
    );
    Target {
        root: root.to_owned(),
        state_dir: state_dir.to_owned(),
        vault: "notatnik-dom".to_owned(),
        ring_minutes: 7,
        ..Target::default()
    }
}

fn mem_env(fs: &MemFs, clock: &FixedClock, event_loop: &Rc<EventLoop>) -> CheckEnv {
    let c = clock.clone();
    CheckEnv::new(
        Arc::new(fs.clone()),
        Arc::new(clock.clone()),
        Rc::new(move || c.now_ms()),
        event_loop.post(),
    )
}

fn run_check(check: &Check, event_loop: &EventLoop) -> Object {
    let finished: Rc<RefCell<Option<Object>>> = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&finished);
    check.on_finished(Box::new(move |result| {
        *slot.borrow_mut() = Some(result.clone());
    }));
    check.start();
    assert!(
        !check.is_finished(),
        "finished must be queued, not synchronous"
    );
    assert!(
        event_loop.run_until(|| finished.borrow().is_some()),
        "check did not finish"
    );
    assert!(check.is_finished());
    finished.borrow_mut().take().expect("result")
}

fn titles(result: &Object) -> Vec<String> {
    result
        .value("reminders")
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|item| item.get("title").to_qstring())
                .collect()
        })
        .unwrap_or_default()
}

fn open_store(fs: &MemFs, calendars_dir: &str) -> CalendarStore {
    let files: Rc<dyn CalendarFiles> = Rc::new(VaultCalendarFiles::new(Arc::new(fs.clone())));
    CalendarStore::new(calendars_dir, files)
}

fn ical(body: &str) -> Vec<u8> {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n{body}END:VCALENDAR\r\n")
        .into_bytes()
}

fn vevent(uid: &str, lines: &str) -> String {
    format!("BEGIN:VEVENT\r\nUID:{uid}\r\n{lines}END:VEVENT\r\n")
}

fn vtodo(uid: &str, lines: &str) -> Vec<u8> {
    ical(&format!("BEGIN:VTODO\r\nUID:{uid}\r\n{lines}END:VTODO\r\n"))
}

// ---- Minimal in-memory CalDAV server over HttpTransport -----------------------------------------

#[derive(Debug, Clone)]
struct FakeMember {
    data: Vec<u8>,
    etag: String,
}

#[derive(Debug, Clone)]
struct LoggedRequest {
    method: String,
    path: String,
}

struct ChangeRecord {
    token: i32,
    slug: String,
    name: String,
}

struct FakeCalDavState {
    origin: String,
    root: String,
    user: String,
    password: String,
    calendars: BTreeMap<String, BTreeMap<String, FakeMember>>,
    changes: Vec<ChangeRecord>,
    token: i32,
    etag_seq: i32,
    requests: Vec<LoggedRequest>,
}

struct FakeCalDavServer {
    event_loop: Rc<EventLoop>,
    state: RefCell<FakeCalDavState>,
    paused: Cell<bool>,
    pending: RefCell<Vec<Box<dyn FnOnce()>>>,
}

fn escape_xml(text: &str) -> String {
    to_html_escaped(text).into_owned()
}

fn normalize_etag(value: &str) -> String {
    let mut v = value.trim();
    if let Some(rest) = v.strip_prefix("W/") {
        v = rest;
    }
    v.replace('"', "")
}

/// Extracts the inner text of every element matching `local_name` (ignoring namespace prefix).
fn extract_xml_tag_texts<'a>(xml: &'a str, local_name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        let Some(gt) = rest.find('>') else {
            break;
        };
        let tag = &rest[..gt];
        rest = &rest[gt + 1..];
        if tag.starts_with('/') || tag.ends_with('/') || tag.starts_with('?') {
            continue;
        }
        let qname = tag.split_whitespace().next().unwrap_or("");
        let local = qname.rsplit(':').next().unwrap_or(qname);
        if local != local_name {
            continue;
        }
        let close = format!("</{qname}>");
        if let Some(end) = rest.find(&close) {
            out.push(&rest[..end]);
            rest = &rest[end + close.len()..];
        }
    }
    out
}

fn status_resp(code: i32) -> TransportResponse {
    TransportResponse {
        status: code,
        ..TransportResponse::default()
    }
}

fn multistatus(inner: &str, extra: &str) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <d:multistatus xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\" \
         xmlns:cs=\"http://calendarserver.org/ns/\">{inner}{extra}</d:multistatus>"
    )
    .into_bytes()
}

fn ok_response(href: &str, props: &str) -> String {
    format!(
        "<d:response><d:href>{}</d:href><d:propstat><d:prop>{props}</d:prop>\
         <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>",
        escape_xml(href)
    )
}

impl FakeCalDavServer {
    fn new(event_loop: Rc<EventLoop>) -> Rc<Self> {
        Rc::new(Self {
            event_loop,
            state: RefCell::new(FakeCalDavState {
                origin: "https://dav.example.pl".to_owned(),
                root: "/dav/".to_owned(),
                user: "jan".to_owned(),
                password: "hasło-źdźbło".to_owned(),
                calendars: BTreeMap::new(),
                changes: Vec::new(),
                token: 100,
                etag_seq: 0,
                requests: Vec::new(),
            }),
            paused: Cell::new(false),
            pending: RefCell::new(Vec::new()),
        })
    }

    fn user(&self) -> String {
        self.state.borrow().user.clone()
    }

    fn password(&self) -> String {
        self.state.borrow().password.clone()
    }

    fn server_url(&self) -> String {
        let st = self.state.borrow();
        format!("{}{}", st.origin, st.root)
    }

    fn home_url(&self) -> String {
        let st = self.state.borrow();
        format!("{}{}calendars/{}/", st.origin, st.root, st.user)
    }

    fn calendar_url(&self, slug: &str) -> String {
        let st = self.state.borrow();
        let mut u = Url::new(&st.origin);
        u.set_path_decoded(&format!("{}calendars/{}/{slug}/", st.root, st.user));
        u.to_encoded()
    }

    fn add_calendar(&self, slug: &str) {
        self.state
            .borrow_mut()
            .calendars
            .entry(slug.to_owned())
            .or_default();
    }

    fn put_member(&self, slug: &str, name: &str, data: &[u8]) -> String {
        self.state.borrow_mut().put_member_inner(slug, name, data)
    }

    fn member_names(&self, slug: &str) -> Vec<String> {
        self.state
            .borrow()
            .calendars
            .get(slug)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    fn set_paused(&self, paused: bool) {
        self.paused.set(paused);
    }

    fn release_all(&self) {
        let tasks = std::mem::take(&mut *self.pending.borrow_mut());
        let post = self.event_loop.post();
        for task in tasks {
            post(task);
        }
    }

    fn requests(&self) -> Vec<LoggedRequest> {
        self.state.borrow().requests.clone()
    }

    fn clear_requests(&self) {
        self.state.borrow_mut().requests.clear();
    }
}

impl FakeCalDavState {
    fn home_path(&self) -> String {
        format!("{}calendars/{}/", self.root, self.user)
    }

    fn put_member_inner(&mut self, slug: &str, name: &str, data: &[u8]) -> String {
        self.etag_seq += 1;
        let etag = format!("e{}", self.etag_seq);
        self.calendars.entry(slug.to_owned()).or_default().insert(
            name.to_owned(),
            FakeMember {
                data: data.to_vec(),
                etag: etag.clone(),
            },
        );
        self.token += 1;
        self.changes.push(ChangeRecord {
            token: self.token,
            slug: slug.to_owned(),
            name: name.to_owned(),
        });
        etag
    }

    fn handle(&mut self, req: &TransportRequest, path: &str) -> TransportResponse {
        self.requests.push(LoggedRequest {
            method: req.method.clone(),
            path: path.to_owned(),
        });

        let expected = basic_auth(&self.user, &self.password);
        if req.header("authorization") != expected {
            let mut r = status_resp(401);
            r.headers.insert(
                "www-authenticate".to_owned(),
                "Basic realm=\"Fake\"".to_owned(),
            );
            return r;
        }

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

        if slug.is_empty() || !self.calendars.contains_key(&slug) {
            return status_resp(404);
        }

        match req.method.as_str() {
            "PROPFIND" if name.is_empty() => {
                let cal_href = format!("{home}{slug}/");
                let col_props = format!(
                    "<d:resourcetype><d:collection/><c:calendar/></d:resourcetype>\
                     <d:sync-token>http://dav.example.pl/sync/{}</d:sync-token>",
                    self.token
                );
                let mut inner = ok_response(&cal_href, &col_props);
                if req.header("depth").trim() == "1" {
                    for (m_name, m) in &self.calendars[&slug] {
                        let props = format!(
                            "<d:getetag>\"{}\"</d:getetag><d:resourcetype/>\
                             <d:getcontenttype>text/calendar; charset=utf-8</d:getcontenttype>",
                            m.etag
                        );
                        inner.push_str(&ok_response(&format!("{home}{slug}/{m_name}"), &props));
                    }
                }
                let mut r = status_resp(207);
                r.body = multistatus(&inner, "");
                r
            }
            "REPORT" if name.is_empty() => {
                let body = String::from_utf8_lossy(&req.body);
                if body.contains("calendar-multiget") {
                    let members = &self.calendars[&slug];
                    let mut inner = String::new();
                    for raw_href in extract_xml_tag_texts(&body, "href") {
                        let href = Url::new(raw_href).path_decoded();
                        let m_name = href.rsplit('/').next().unwrap_or("");
                        if let Some(m) = members.get(m_name) {
                            let ics = String::from_utf8_lossy(&m.data);
                            let props = format!(
                                "<d:getetag>\"{}\"</d:getetag><c:calendar-data>{}</c:calendar-data>",
                                m.etag,
                                escape_xml(&ics)
                            );
                            inner.push_str(&ok_response(&href, &props));
                        } else {
                            inner.push_str(&format!(
                                "<d:response><d:href>{}</d:href>\
                                 <d:status>HTTP/1.1 404 Not Found</d:status></d:response>",
                                escape_xml(&href)
                            ));
                        }
                    }
                    let mut r = status_resp(207);
                    r.body = multistatus(&inner, "");
                    return r;
                }
                if body.contains("sync-collection") {
                    let token = extract_xml_tag_texts(&body, "sync-token")
                        .first()
                        .copied()
                        .unwrap_or("")
                        .trim();
                    let since = if token.is_empty() {
                        -1
                    } else {
                        string_to_i32(token.rsplit('/').next().unwrap_or("")).unwrap_or(0)
                    };
                    let members = &self.calendars[&slug];
                    let mut names: Vec<String> = Vec::new();
                    if since < 0 {
                        names.extend(members.keys().cloned());
                    } else {
                        for ch in &self.changes {
                            if ch.token > since && ch.slug == slug && !names.contains(&ch.name) {
                                names.push(ch.name.clone());
                            }
                        }
                    }
                    let mut inner = String::new();
                    for m_name in &names {
                        let href = format!("{home}{slug}/{m_name}");
                        if let Some(m) = members.get(m_name) {
                            inner.push_str(&ok_response(
                                &href,
                                &format!("<d:getetag>\"{}\"</d:getetag>", m.etag),
                            ));
                        } else {
                            inner.push_str(&format!(
                                "<d:response><d:href>{}</d:href>\
                                 <d:status>HTTP/1.1 404 Not Found</d:status></d:response>",
                                escape_xml(&href)
                            ));
                        }
                    }
                    let extra = format!(
                        "<d:sync-token>http://dav.example.pl/sync/{}</d:sync-token>",
                        self.token
                    );
                    let mut r = status_resp(207);
                    r.body = multistatus(&inner, &extra);
                    return r;
                }
                status_resp(400)
            }
            "PUT" if !name.is_empty() => {
                let existing = self.calendars[&slug].get(&name).map(|m| m.etag.clone());
                let existed = existing.is_some();
                let if_none_match = req.header("if-none-match");
                let if_match = req.header("if-match");
                if !if_none_match.is_empty() && existed {
                    return status_resp(412);
                }
                if !if_match.is_empty()
                    && existing
                        .as_deref()
                        .is_none_or(|e| normalize_etag(&if_match) != e)
                {
                    return status_resp(412);
                }
                let etag = self.put_member_inner(&slug, &name, &req.body);
                let mut r = status_resp(if existed { 204 } else { 201 });
                r.headers.insert("etag".to_owned(), format!("\"{etag}\""));
                r
            }
            "GET" if !name.is_empty() => {
                let Some(m) = self.calendars[&slug].get(&name) else {
                    return status_resp(404);
                };
                let mut r = status_resp(200);
                r.body = m.data.clone();
                r.headers
                    .insert("etag".to_owned(), format!("\"{}\"", m.etag));
                r
            }
            _ => status_resp(405),
        }
    }
}

impl HttpTransport for FakeCalDavServer {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let path = Url::new(&request.url).path_decoded();
        let response = self.state.borrow_mut().handle(&request, &path);
        let deliver: Box<dyn FnOnce()> = Box::new(move || done(response));
        if self.paused.get() {
            self.pending.borrow_mut().push(deliver);
        } else {
            self.event_loop.post()(deliver);
        }
    }
}

fn configure_single_task_calendar(
    fs: &MemFs,
    calendars_dir: &str,
    server: &FakeCalDavServer,
    slug: &str,
) {
    let mut store = open_store(fs, calendars_dir);
    let mut settings = CalendarSettings::default();
    settings.accounts.push(Account {
        id: "a-1".to_owned(),
        server: server.server_url(),
        user: server.user(),
        home_url: server.home_url(),
        ..Account::default()
    });
    settings.calendars.push(CalendarEntry {
        id: "c-1".to_owned(),
        account: "a-1".to_owned(),
        url: server.calendar_url(slug),
        name: "Praca".to_owned(),
        sync_tasks: true,
        task_page: "Kalendarze/Praca.md".to_owned(),
        ..CalendarEntry::default()
    });
    assert!(store.save_settings(&settings));
}

// ---- 1. VaultCalendarFiles ----------------------------------------------------------------------

#[test]
fn vault_calendar_files_reads_writes_lists_and_removes_through_memfs() {
    let fs = MemFs::new();
    let files = VaultCalendarFiles::new(Arc::new(fs.clone()));

    assert!(files.make_private_folder("/state/calendars"));
    assert!(files.exists("/state/calendars"));
    assert_eq!(files.size("/state/calendars"), None);

    assert!(files.write_private("/state/calendars/b.json", b"{\"v\":1}"));
    assert!(files.write_private("/state/calendars/a.json", b"{\"v\":2}"));
    assert!(files.write_private("/state/calendars/feed.ics", b"BEGIN:VCALENDAR\r\n"));
    assert!(files.make_private_folder("/state/calendars/dir.json"));

    assert_eq!(
        files.read("/state/calendars/a.json"),
        Some(b"{\"v\":2}".to_vec())
    );
    assert_eq!(files.size("/state/calendars/a.json"), Some(7));
    assert_eq!(
        files.list_json("/state/calendars"),
        vec!["a.json".to_owned(), "b.json".to_owned()]
    );

    // Atomic overwrite leaves no temporary files behind.
    assert!(files.write_private("/state/calendars/a.json", b"{\"v\":33}"));
    assert_eq!(
        files.read("/state/calendars/a.json"),
        Some(b"{\"v\":33}".to_vec())
    );
    assert_eq!(
        fs.files_below("/state/calendars"),
        vec!["a.json", "b.json", "feed.ics"]
    );

    files.remove("/state/calendars/b.json");
    assert!(!files.exists("/state/calendars/b.json"));
    assert_eq!(
        files.list_json("/state/calendars"),
        vec!["a.json".to_owned()]
    );
    assert!(files.list_json("/state/missing").is_empty());
}

// ---- 2. CaldavAlarmProvider direct tests --------------------------------------------------------

#[test]
fn caldav_alarm_provider_reads_cached_caldav_and_ics_respects_toggles_window_and_locale() {
    let fs = MemFs::new();
    let dir = "/vault/stan/calendars";
    let mut store = open_store(&fs, dir);

    let mut settings = CalendarSettings::default();
    settings.accounts.push(Account {
        id: "a-1".to_owned(),
        ..Account::default()
    });
    settings.calendars.push(CalendarEntry {
        id: "c-1".to_owned(),
        account: "a-1".to_owned(),
        name: "Praca".to_owned(),
        show_events: true,
        alarms: true,
        ..CalendarEntry::default()
    });
    settings.calendars.push(CalendarEntry {
        id: "c-2".to_owned(),
        account: "a-1".to_owned(),
        name: "Wyłączony".to_owned(),
        show_events: true,
        alarms: false,
        ..CalendarEntry::default()
    });
    settings.calendars.push(CalendarEntry {
        id: "c-3".to_owned(),
        account: "a-1".to_owned(),
        name: "Ukryty".to_owned(),
        show_events: false,
        alarms: true,
        ..CalendarEntry::default()
    });
    settings.subscriptions.push(Subscription {
        id: "s-1".to_owned(),
        url: "https://example.pl/plan.ics".to_owned(),
        name: "Plan zajęć".to_owned(),
        alarms: true,
        ..Subscription::default()
    });
    settings.subscriptions.push(Subscription {
        id: "s-2".to_owned(),
        url: "https://example.pl/cichy.ics".to_owned(),
        name: "Cichy".to_owned(),
        alarms: false,
        ..Subscription::default()
    });
    assert!(store.save_settings(&settings));

    // c-1: in-window DISPLAY, untitled DISPLAY, in-window AUDIO, out-of-window DISPLAY, and VTODO.
    let mut state_c1 = CalendarState::default();
    state_c1.resources.insert(
        "/cal/meeting.ics".to_owned(),
        Resource {
            etag: "1".to_owned(),
            uid: "meeting".to_owned(),
            kind: "VEVENT".to_owned(),
            data: ical(&vevent(
                "meeting",
                "DTSTART;TZID=Europe/Warsaw:20261014T180000\r\n\
                 SUMMARY:Zebranie zespołu\r\n\
                 LOCATION:Sala 4\r\n\
                 BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n",
            )),
        },
    );
    state_c1.resources.insert(
        "/cal/untitled.ics".to_owned(),
        Resource {
            etag: "2".to_owned(),
            uid: "untitled".to_owned(),
            kind: "VEVENT".to_owned(),
            data: ical(&vevent(
                "untitled",
                "DTSTART;TZID=Europe/Warsaw:20261014T190000\r\n\
                 BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n",
            )),
        },
    );
    state_c1.resources.insert(
        "/cal/flight.ics".to_owned(),
        Resource {
            etag: "3".to_owned(),
            uid: "flight".to_owned(),
            kind: "VEVENT".to_owned(),
            data: ical(&vevent(
                "flight",
                "DTSTART;TZID=Europe/Warsaw:20261015T090000\r\n\
                 SUMMARY:Lot do Gdańska\r\n\
                 BEGIN:VALARM\r\nACTION:AUDIO\r\nTRIGGER:-PT30M\r\nEND:VALARM\r\n",
            )),
        },
    );
    state_c1.resources.insert(
        "/cal/far.ics".to_owned(),
        Resource {
            etag: "4".to_owned(),
            uid: "far".to_owned(),
            kind: "VEVENT".to_owned(),
            data: ical(&vevent(
                "far",
                "DTSTART;TZID=Europe/Warsaw:20261130T100000\r\n\
                 SUMMARY:Za daleko\r\n\
                 BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n",
            )),
        },
    );
    state_c1.resources.insert(
        "/cal/todo.ics".to_owned(),
        Resource {
            etag: "5".to_owned(),
            uid: "todo".to_owned(),
            kind: "VTODO".to_owned(),
            data: vtodo("todo", "SUMMARY:Zadanie\r\n"),
        },
    );
    assert!(store.save_state("c-1", &state_c1));

    // c-2 (alarms=false) and c-3 (show_events=false): identical in-window events that must not ring.
    let mut suppressed = CalendarState::default();
    suppressed.resources.insert(
        "/cal/suppressed.ics".to_owned(),
        Resource {
            etag: "1".to_owned(),
            uid: "suppressed".to_owned(),
            kind: "VEVENT".to_owned(),
            data: ical(&vevent(
                "suppressed",
                "DTSTART;TZID=Europe/Warsaw:20261014T180000\r\n\
                 SUMMARY:Nie powinno dzwonić\r\n\
                 BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n",
            )),
        },
    );
    assert!(store.save_state("c-2", &suppressed));
    assert!(store.save_state("c-3", &suppressed));

    // Cached ICS feeds: s-1 rings, s-2 is suppressed.
    let feed_s1 = ical(&vevent(
        "lacina",
        "DTSTART;TZID=Europe/Warsaw:20261014T160000\r\n\
         SUMMARY:Łacina\r\n\
         BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\n",
    ));
    let feed_s2 = ical(&vevent(
        "cichy",
        "DTSTART;TZID=Europe/Warsaw:20261014T163000\r\n\
         SUMMARY:Cichy wykład\r\n\
         BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\n",
    ));
    assert!(store.save_feed("s-1", Some(&feed_s1), &FeedMeta::default()));
    assert!(store.save_feed("s-2", Some(&feed_s2), &FeedMeta::default()));

    let provider = CaldavAlarmProvider::new(Arc::new(fs));
    assert_eq!(provider.limits(), EventAlarmLimits::default());

    let from = warsaw_zoned(2026, 10, 14, 9, 59);
    let to = warsaw_zoned(2026, 10, 28, 23, 59);

    // Polish locale.
    let pl = provider.event_notifications(dir, &from, &to, UiLocale::Polish);
    let pl_titles: Vec<&str> = pl.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(
        pl_titles,
        vec![
            "Łacina",
            "Zebranie zespołu",
            "(bez tytułu)",
            "Lot do Gdańska",
        ]
    );
    assert_eq!(pl[0].body, "Plan zajęć · dziś 16:00");
    assert_eq!(pl[0].path, "calendar:2026-10-14");
    assert!(!pl[0].alarm);

    assert_eq!(pl[1].body, "Praca · dziś 18:00 · Sala 4");
    assert_eq!(pl[1].at, warsaw_zoned(2026, 10, 14, 17, 45));
    assert!(!pl[1].alarm);

    assert_eq!(pl[2].body, "Praca · dziś 19:00");
    assert_eq!(pl[2].at, warsaw_zoned(2026, 10, 14, 18, 45));

    assert_eq!(pl[3].body, "Praca · dziś 09:00");
    assert_eq!(pl[3].path, "calendar:2026-10-15");
    assert_eq!(pl[3].at, warsaw_zoned(2026, 10, 15, 8, 30));
    assert!(pl[3].alarm);

    // English locale.
    let en = provider.event_notifications(dir, &from, &to, UiLocale::English);
    let en_titles: Vec<&str> = en.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(
        en_titles,
        vec!["Łacina", "Zebranie zespołu", "(no title)", "Lot do Gdańska"]
    );
    assert_eq!(en[0].body, "Plan zajęć · today 16:00");
    assert_eq!(en[1].body, "Praca · today 18:00 · Sala 4");

    // Empty or missing calendars_dir yields no alarms.
    assert!(
        provider
            .event_notifications("", &from, &to, UiLocale::Polish)
            .is_empty()
    );
    assert!(
        provider
            .event_notifications("/vault/missing/calendars", &from, &to, UiLocale::Polish)
            .is_empty()
    );
}

// ---- 3. End-to-end Check with CaldavAlarmProvider -----------------------------------------------

#[test]
fn check_with_caldav_providers_arms_cached_caldav_and_ics_alarms_in_android_payload() {
    let fs = MemFs::new();
    let now_ms = warsaw_ms(2026, 10, 14, 10, 0);
    let clock = FixedClock::in_zone(now_ms, warsaw());
    let event_loop = EventLoop::new();
    let target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan", now_ms);

    let calendars_dir = format!("{}/calendars", target.state_dir);
    let mut store = open_store(&fs, &calendars_dir);
    let mut settings = CalendarSettings::default();
    settings.accounts.push(Account {
        id: "a-1".to_owned(),
        ..Account::default()
    });
    for id in ["c-1", "c-2"] {
        settings.calendars.push(CalendarEntry {
            id: id.to_owned(),
            account: "a-1".to_owned(),
            name: format!("Praca {id}"),
            alarms: id == "c-1",
            ..CalendarEntry::default()
        });
        let mut state = CalendarState::default();
        state.resources.insert(
            "/cal/z.ics".to_owned(),
            Resource {
                etag: "\"1\"".to_owned(),
                uid: "z".to_owned(),
                kind: "VEVENT".to_owned(),
                data: ical(&vevent(
                    "z",
                    "DTSTART:20261014T180000\r\n\
                     SUMMARY:Zebranie zespołu\r\n\
                     BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n",
                )),
            },
        );
        assert!(store.save_state(id, &state));
    }
    settings.subscriptions.push(Subscription {
        id: "s-1".to_owned(),
        url: "https://example.pl/plan.ics".to_owned(),
        name: "Plan".to_owned(),
        alarms: true,
        ..Subscription::default()
    });
    let feed = ical(&vevent(
        "lacina",
        "DTSTART;TZID=Europe/Warsaw:20261014T160000\r\n\
         SUMMARY:Łacina\r\n\
         BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\n",
    ));
    assert!(store.save_feed("s-1", Some(&feed), &FeedMeta::default()));
    assert!(store.save_settings(&settings));

    // Polish target.
    let env = mem_env(&fs, &clock, &event_loop).with_caldav_providers();
    let check = Check::new(target.clone(), "", env);
    let result = run_check(&check, &event_loop);
    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(result.value("calendars").to_qstring(), "off");

    let got_titles = titles(&result);
    assert_eq!(
        got_titles
            .iter()
            .filter(|t| t.as_str() == "Zebranie zespołu")
            .count(),
        1
    );
    assert!(got_titles.iter().any(|t| t == "Łacina"));
    assert!(got_titles.iter().any(|t| t == "Pobudka — pociąg do Łodzi"));

    let reminders = result.value("reminders").as_array().expect("reminders");
    let meeting = reminders
        .iter()
        .find(|item| item.get("title").to_qstring() == "Zebranie zespołu")
        .expect("meeting alarm in payload");
    assert_eq!(meeting.get("local").to_qstring(), "2026-10-14T17:45");
    assert_eq!(meeting.get("path").to_qstring(), "calendar:2026-10-14");
    assert_eq!(meeting.get("body").to_qstring(), "Praca c-1 · dziś 18:00");
    assert_eq!(meeting.get("vault").to_qstring(), "notatnik-dom");
    assert_eq!(meeting.get("ringMinutes").to_int(), 7);
    assert!(meeting.get("id").to_int() > 0);
    assert!(!meeting.get("alarm").to_bool());

    let latin = reminders
        .iter()
        .find(|item| item.get("title").to_qstring() == "Łacina")
        .expect("ICS subscription alarm in payload");
    assert_eq!(latin.get("local").to_qstring(), "2026-10-14T15:50");
    assert_eq!(latin.get("path").to_qstring(), "calendar:2026-10-14");

    // English target produces English relative day text.
    let mut en_target = target.clone();
    en_target.language = "en".to_owned();
    let en_env = mem_env(&fs, &clock, &event_loop).with_caldav_providers();
    let en_check = Check::new(en_target, "", en_env);
    let en_result = run_check(&en_check, &event_loop);
    assert!(en_result.value("ok").to_bool(), "{en_result:?}");
    let en_meeting = en_result
        .value("reminders")
        .as_array()
        .expect("reminders")
        .iter()
        .find(|item| item.get("title").to_qstring() == "Zebranie zespołu")
        .expect("English meeting alarm");
    assert_eq!(
        en_meeting.get("body").to_qstring(),
        "Praca c-1 · today 18:00"
    );

    // hide_text redacts calendar event alarms just like note reminders.
    let mut hidden_target = target;
    hidden_target.hide_text = true;
    let hidden_env = mem_env(&fs, &clock, &event_loop).with_caldav_providers();
    let hidden_check = Check::new(hidden_target, "", hidden_env);
    let hidden_result = run_check(&hidden_check, &event_loop);
    assert!(hidden_result.value("ok").to_bool());
    assert!(
        !titles(&hidden_result)
            .iter()
            .any(|t| t == "Zebranie zespołu" || t == "Łacina")
    );
}

// ---- 4. End-to-end CaldavSyncProvider task sync -------------------------------------------------

#[test]
fn caldav_sync_provider_syncs_vtodo_into_vault_and_arms_reminder_end_to_end() {
    let fs = MemFs::new();
    let now_ms = warsaw_ms(2026, 10, 14, 10, 0);
    let clock = FixedClock::in_zone(now_ms, warsaw());
    let event_loop = EventLoop::new();
    let server = FakeCalDavServer::new(Rc::clone(&event_loop));
    server.add_calendar("praca");
    server.put_member(
        "praca",
        "lekarz.ics",
        &vtodo(
            "lekarz",
            "SUMMARY:Zadzwonić do lekarza\r\n\
             DUE;VALUE=DATE:20261015\r\n\
             BEGIN:VALARM\r\nACTION:DISPLAY\r\n\
             TRIGGER;VALUE=DATE-TIME:20261014T150000Z\r\nEND:VALARM\r\n",
        ),
    );

    let target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan", now_ms);
    let calendars_dir = format!("{}/calendars", target.state_dir);
    configure_single_task_calendar(&fs, &calendars_dir, &server, "praca");

    let mut env = mem_env(&fs, &clock, &event_loop).with_caldav_providers();
    env.transport = Some(Rc::clone(&server) as Rc<dyn HttpTransport>);
    let check = Check::new(target.clone(), "", env);
    let password = server.password();
    check.set_calendar_passwords(Some(Rc::new(move |_| password.clone())));

    let result = run_check(&check, &event_loop);
    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(result.value("calendars").to_qstring(), "ok");
    assert_eq!(result.value("calendarsDownloaded").to_int(), 1);
    assert_eq!(result.value("calendarsUploaded").to_int(), 0);
    assert!(
        titles(&result).iter().any(|t| t == "Zadzwonić do lekarza"),
        "synced VTODO reminder missing: {:?}",
        titles(&result)
    );

    // 15:00Z in Europe/Warsaw (CEST = UTC+2) is 17:00 local wall-clock time.
    let task_item = result
        .value("reminders")
        .as_array()
        .expect("reminders")
        .iter()
        .find(|item| item.get("title").to_qstring() == "Zadzwonić do lekarza")
        .expect("task reminder in payload");
    assert_eq!(task_item.get("local").to_qstring(), "2026-10-14T17:00");
    assert_eq!(task_item.get("path").to_qstring(), "Kalendarze/Praca.md");
    assert!(task_item.get("task").to_bool());

    let page = String::from_utf8(
        fs.file(&format!("{}/Kalendarze/Praca.md", target.root))
            .expect("synced task page written to MemFs"),
    )
    .expect("utf8");
    assert!(
        page.starts_with("- [ ] Zadzwonić do lekarza 📅 2026-10-15 ⏰ 2026-10-14 17:00 ^c"),
        "unexpected synced task page: {page}"
    );
    // Calendar state was persisted strictly through VaultFs.
    assert!(
        fs.file(&format!("{calendars_dir}/c-1.state.json"))
            .is_some(),
        "calendar state should be persisted in MemFs"
    );

    // Adding a local task to the task page uploads it on the next background check.
    let sep = if page.ends_with('\n') { "" } else { "\n" };
    let updated_page = format!("{page}{sep}- [ ] Kupić mleko 📅 2026-10-16\n");
    fs.write_file(
        &format!("{}/Kalendarze/Praca.md", target.root),
        updated_page.as_bytes(),
        Some(now_ms + 1_000),
    );
    server.clear_requests();
    let mut env2 = mem_env(&fs, &clock, &event_loop).with_caldav_providers();
    env2.transport = Some(Rc::clone(&server) as Rc<dyn HttpTransport>);
    let check2 = Check::new(target.clone(), "", env2);
    let password = server.password();
    check2.set_calendar_passwords(Some(Rc::new(move |_| password.clone())));
    let result2 = run_check(&check2, &event_loop);
    assert!(result2.value("ok").to_bool(), "{result2:?}");
    assert_eq!(result2.value("calendars").to_qstring(), "ok");
    assert_eq!(result2.value("calendarsUploaded").to_int(), 1);
    assert_eq!(server.member_names("praca").len(), 2);

    // Without passwords, CalDAV sync is skipped and no requests are sent.
    server.clear_requests();
    let mut quiet_env = mem_env(&fs, &clock, &event_loop).with_caldav_providers();
    quiet_env.transport = Some(Rc::clone(&server) as Rc<dyn HttpTransport>);
    let quiet = Check::new(target.clone(), "", quiet_env);
    let quiet_result = run_check(&quiet, &event_loop);
    assert_eq!(quiet_result.value("calendars").to_qstring(), "off");
    assert!(server.requests().is_empty());

    // Wrong password reports calendars="failed" while still arming notebook reminders.
    let mut bad_env = mem_env(&fs, &clock, &event_loop).with_caldav_providers();
    bad_env.transport = Some(server as Rc<dyn HttpTransport>);
    let bad = Check::new(target, "", bad_env);
    bad.set_calendar_passwords(Some(Rc::new(|_| "złe-hasło".to_owned())));
    let bad_result = run_check(&bad, &event_loop);
    assert!(bad_result.value("ok").to_bool(), "{bad_result:?}");
    assert_eq!(bad_result.value("calendars").to_qstring(), "failed");
    assert!(
        titles(&bad_result)
            .iter()
            .any(|t| t == "Pobudka — pociąg do Łodzi")
    );
}

// ---- 5. Cancel and timeout handling -------------------------------------------------------------

#[test]
fn caldav_sync_provider_cancel_before_start_and_check_sync_timeout() {
    let fs = MemFs::new();
    let now_ms = warsaw_ms(2026, 10, 14, 10, 0);
    let clock = FixedClock::in_zone(now_ms, warsaw());
    let event_loop = EventLoop::new();
    let server = FakeCalDavServer::new(Rc::clone(&event_loop));
    server.add_calendar("praca");
    server.add_calendar("dom");
    server.put_member(
        "praca",
        "t1.ics",
        &vtodo("t1", "SUMMARY:Zadanie z pracy\r\n"),
    );
    server.put_member("dom", "t2.ics", &vtodo("t2", "SUMMARY:Zadanie domowe\r\n"));

    let target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan", now_ms);
    let calendars_dir = format!("{}/calendars", target.state_dir);
    {
        let mut store = open_store(&fs, &calendars_dir);
        let mut settings = CalendarSettings::default();
        settings.accounts.push(Account {
            id: "a-1".to_owned(),
            server: server.server_url(),
            user: server.user(),
            home_url: server.home_url(),
            ..Account::default()
        });
        settings.calendars.push(CalendarEntry {
            id: "c-1".to_owned(),
            account: "a-1".to_owned(),
            url: server.calendar_url("praca"),
            name: "Praca".to_owned(),
            sync_tasks: true,
            task_page: "Kalendarze/Praca.md".to_owned(),
            ..CalendarEntry::default()
        });
        settings.calendars.push(CalendarEntry {
            id: "c-2".to_owned(),
            account: "a-1".to_owned(),
            url: server.calendar_url("dom"),
            name: "Dom".to_owned(),
            sync_tasks: true,
            task_page: "Kalendarze/Dom.md".to_owned(),
            ..CalendarEntry::default()
        });
        assert!(store.save_settings(&settings));
    }

    // Part A: cancelling the handle immediately after sync_tasks() stops before any HTTP call.
    {
        let mut vault = Vault::new(
            &target.root,
            &target.state_dir,
            Arc::new(fs.clone()),
            Arc::new(clock.clone()),
        );
        vault.open().expect("vault opens");
        let index = Rc::new(RefCell::new(VaultIndex::new(dialect_config(
            vault.config(),
        ))));
        let vault = Rc::new(RefCell::new(vault));

        let provider = CaldavSyncProvider::new(
            Arc::new(fs.clone()),
            Arc::new(clock.clone()),
            event_loop.post(),
        );
        let report_slot: Rc<RefCell<Option<CalendarSyncReport>>> = Rc::new(RefCell::new(None));
        let slot = Rc::clone(&report_slot);
        let password = server.password();
        let now = clock_zoned(&clock);
        let handle = provider.sync_tasks(
            &calendars_dir,
            &vault,
            &index,
            Rc::clone(&server) as Rc<dyn HttpTransport>,
            Rc::new(move |_| password.clone()),
            &now,
            Box::new(move |report| {
                *slot.borrow_mut() = Some(report);
            }),
        );
        handle.cancel();
        event_loop.run_all();
        drop(handle);

        let report = report_slot
            .borrow_mut()
            .take()
            .expect("cancelled sync must still report completion");
        assert!(report.cancelled);
        assert!(!report.failed);
        assert_eq!(report.downloaded, 0);
        assert_eq!(report.uploaded, 0);
        assert!(server.requests().is_empty());
    }

    // Part B: Check's sync timeout cancels an in-flight CalDAV sync, skips remaining calendars,
    // reports calendars="busy", and still computes existing notebook reminders.
    let timer = FakeTimer::new();
    server.set_paused(true);

    let mut env = mem_env(&fs, &clock, &event_loop).with_caldav_providers();
    env.transport = Some(Rc::clone(&server) as Rc<dyn HttpTransport>);
    env.timer = Some(Rc::clone(&timer) as Rc<dyn BackgroundTimer>);
    let check = Check::new(target.clone(), "", env);
    check.set_sync_timeout(500);
    let password = server.password();
    check.set_calendar_passwords(Some(Rc::new(move |_| password.clone())));
    check.start();

    event_loop.run_all();
    assert!(!check.is_finished());
    assert_eq!(timer.active_count(), 1);
    assert_eq!(timer.recorded_delays(), vec![500]);
    let in_flight = server.requests();
    assert_eq!(in_flight.len(), 1);
    assert_eq!(in_flight[0].method, "PROPFIND");

    // Timeout fires while c-1's PROPFIND is in flight.
    assert!(timer.fire_next());
    server.set_paused(false);
    server.release_all();
    event_loop.run_all();
    assert!(check.is_finished());

    let result = check.result();
    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(result.value("calendars").to_qstring(), "busy");
    // Second calendar ("dom") was never touched after cancellation.
    assert!(
        server
            .requests()
            .iter()
            .all(|req| !req.path.contains("/dom/")),
        "unexpected request for second calendar: {:?}",
        server.requests()
    );
    assert!(
        fs.file(&format!("{}/Kalendarze/Dom.md", target.root))
            .is_none()
    );
    assert!(
        titles(&result)
            .iter()
            .any(|t| t == "Pobudka — pociąg do Łodzi")
    );
}

// ---- 6. Busy StoreLocker + Check::use_caldav_providers ------------------------------------------

#[test]
fn caldav_sync_provider_busy_lock_reports_busy_without_network() {
    let fs = MemFs::new();
    let now_ms = warsaw_ms(2026, 10, 14, 10, 0);
    let clock = FixedClock::in_zone(now_ms, warsaw());
    let event_loop = EventLoop::new();
    let server = FakeCalDavServer::new(Rc::clone(&event_loop));
    server.add_calendar("praca");
    server.put_member(
        "praca",
        "lekarz.ics",
        &vtodo("lekarz", "SUMMARY:Zadzwonić\r\n"),
    );

    let target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan", now_ms);
    let calendars_dir = format!("{}/calendars", target.state_dir);
    configure_single_task_calendar(&fs, &calendars_dir, &server, "praca");

    let locked_paths: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let lp = Rc::clone(&locked_paths);
    let locker: StoreLocker = Rc::new(move |path: &str| {
        lp.borrow_mut().push(path.to_owned());
        LockAttempt::Busy
    });

    let mut env = mem_env(&fs, &clock, &event_loop);
    env.transport = Some(Rc::clone(&server) as Rc<dyn HttpTransport>);
    let check = Check::new(target, "", env);
    check.set_store_locker(Some(locker));
    check.use_caldav_providers();
    let password = server.password();
    check.set_calendar_passwords(Some(Rc::new(move |_| password.clone())));

    let result = run_check(&check, &event_loop);
    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(result.value("calendars").to_qstring(), "busy");
    assert!(server.requests().is_empty());
    assert_eq!(
        *locked_paths.borrow(),
        vec![format!("{calendars_dir}/sync.lock")]
    );
    assert!(
        titles(&result)
            .iter()
            .any(|t| t == "Odebrać paczkę z paczkomatu")
    );
}

// ---- 7. BackgroundCheckSession uses CaldavSyncProvider & CaldavAlarmProvider by default ---------

struct DefaultCaldavCheckHost {
    target: Object,
    app_data_dir: String,
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn VaultClock>,
    event_loop: Rc<EventLoop>,
    transport: Rc<dyn HttpTransport>,
    finished: RefCell<Vec<Object>>,
}

impl BackgroundCheckHost for DefaultCaldavCheckHost {
    fn target_json(&self) -> Object {
        self.target.clone()
    }

    fn on_finished(&self, result: Object) {
        self.finished.borrow_mut().push(result);
    }

    fn app_data_dir(&self) -> String {
        self.app_data_dir.clone()
    }

    fn fs(&self) -> Arc<dyn VaultFs> {
        Arc::clone(&self.fs)
    }

    fn clock(&self) -> Arc<dyn VaultClock> {
        Arc::clone(&self.clock)
    }

    fn monotonic_ms(&self) -> Rc<dyn Fn() -> i64> {
        let clock = Arc::clone(&self.clock);
        Rc::new(move || clock.now_ms())
    }

    fn post(&self) -> Post {
        self.event_loop.post()
    }

    fn http_transport(&self) -> Option<Rc<dyn HttpTransport>> {
        Some(Rc::clone(&self.transport))
    }
}

#[test]
fn background_check_session_uses_caldav_providers_by_default() {
    let fs = MemFs::new();
    let now_ms = warsaw_ms(2026, 10, 14, 10, 0);
    let clock = FixedClock::in_zone(now_ms, warsaw());
    let event_loop = EventLoop::new();
    let server = FakeCalDavServer::new(Rc::clone(&event_loop));
    server.add_calendar("praca");
    server.put_member(
        "praca",
        "lekarz.ics",
        &vtodo(
            "lekarz",
            "SUMMARY:Zadzwonić do lekarza\r\n\
             DUE;VALUE=DATE:20261015\r\n\
             BEGIN:VALARM\r\nACTION:DISPLAY\r\n\
             TRIGGER;VALUE=DATE-TIME:20261014T150000Z\r\nEND:VALARM\r\n",
        ),
    );
    server.put_member(
        "praca",
        "zebranie.ics",
        &ical(&vevent(
            "zebranie",
            "DTSTART;TZID=Europe/Warsaw:20261014T180000\r\n\
             SUMMARY:Zebranie zespołu\r\n\
             BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n",
        )),
    );

    let target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan", now_ms);
    let calendars_dir = format!("{}/calendars", target.state_dir);
    configure_single_task_calendar(&fs, &calendars_dir, &server, "praca");

    // Store CalDAV account password in <appDataDir>/secrets/caldav-a-1.
    fs.write_file(
        &caldav_password_path("/app", "a-1"),
        server.password().as_bytes(),
        Some(now_ms),
    );

    let host = Rc::new(DefaultCaldavCheckHost {
        target: target.to_json(),
        app_data_dir: "/app".to_owned(),
        fs: Arc::new(fs.clone()),
        clock: Arc::new(clock),
        event_loop: Rc::clone(&event_loop),
        transport: Rc::clone(&server) as Rc<dyn HttpTransport>,
        finished: RefCell::new(Vec::new()),
    });

    let session = BackgroundCheckSession::start(Rc::clone(&host) as Rc<dyn BackgroundCheckHost>);
    event_loop.run_all();
    assert!(session.is_finished());
    assert_eq!(host.finished.borrow().len(), 1);

    let result = &host.finished.borrow()[0];
    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(result.value("calendars").to_qstring(), "ok");
    // 1 synced VEVENT + 1 synced VTODO.
    assert_eq!(result.value("calendarsDownloaded").to_int(), 2);

    let got = titles(result);
    assert!(got.iter().any(|t| t == "Zadzwonić do lekarza"), "{got:?}");
    assert!(got.iter().any(|t| t == "Zebranie zespołu"), "{got:?}");
    assert!(
        got.iter().any(|t| t == "Pobudka — pociąg do Łodzi"),
        "{got:?}"
    );

    // Ensure the task page was written to MemFs and is readable through a fresh Vault.
    let mut vault = Vault::new(
        &target.root,
        &target.state_dir,
        Arc::new(fs),
        Arc::new(FixedClock::in_zone(now_ms, warsaw())),
    );
    vault.open().expect("reopen vault");
    assert!(vault.exists("Kalendarze/Praca.md"));
    let text = vault.read_text("Kalendarze/Praca.md").expect("task page");
    assert!(text.contains("Zadzwonić do lekarza"));
}
