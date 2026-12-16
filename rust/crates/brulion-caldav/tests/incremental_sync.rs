//! Incremental sync of a CalDAV calendar at its edges, against [`FakeCalDav`]: an event changed in
//! `sync-collection` that is gone by the time it is fetched (404 / 410 in the calendar-multiget or
//! its GET), a multiget failing halfway through its batches (the token never advances past them),
//! a refused sync token (403 / 409 `valid-sync-token`) falling back to a full listing with nothing
//! removed before that listing completes, the deletion guards of events (only an empty calendar)
//! and of task lines (more than `5.max(tracked / 2)`), and a sync token with XML-special characters
//! carried through the `sync-collection` body.

mod common;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_caldav::calendarsync::{CalendarRunReport, CalendarSync};
use brulion_caldav::davxml::sync_collection;
use brulion_caldav::files::MemFiles;
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarState, CalendarStore, ConflictPolicy,
};
use brulion_index::VaultIndex;
use brulion_notebook::dialect_config;
use brulion_qurl::Url;
use brulion_qxml::{Reader, TokenType};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_vault::{MemFs, Vault, VaultClock};
use common::{FakeCalDav, FakeCalendar, FakeOptions, Loop};
use jiff::Timestamp;
use jiff::civil::{date, time};
use jiff::tz::TimeZone;

const PAGE: &str = "Kalendarze/Praca.md";
const SPOTKANIE: &str = "spotkanie-ąćęłńóśźż.ics";

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw zone bundled")
}

fn warsaw_ts(y: i16, m: i8, d: i8, h: i8, min: i8) -> Timestamp {
    date(y, m, d)
        .to_datetime(time(h, min, 0, 0))
        .to_zoned_datetime(warsaw())
        .unwrap()
        .timestamp()
}

fn vevent(uid: &str, summary: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
         DTSTART:20261201T090000Z\r\nDTEND:20261201T100000Z\r\nSUMMARY:{summary}\r\n\
         END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

fn vtodo(uid: &str, summary: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:{uid}\r\nSUMMARY:{summary}\r\n\
         END:VTODO\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

fn praca() -> FakeCalendar {
    FakeCalendar::named("Praca", "#1e88e5", &[])
}

/// `path` (decoded) as a client writes it in an href.
fn encoded(path: &str) -> String {
    let mut u = Url::new("");
    u.set_path_decoded(path);
    u.to_encoded()
}

fn multistatus(inner: &str) -> TransportResponse {
    let body = format!(
        "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\" \
         xmlns:c=\"urn:ietf:params:xml:ns:caldav\">{inner}</d:multistatus>"
    );
    TransportResponse::with_status(207, body.as_bytes())
}

fn network_error() -> TransportResponse {
    TransportResponse {
        network_error: "Connection reset by peer".to_owned(),
        ..TransportResponse::default()
    }
}

fn is_report(request: &TransportRequest, kind: &str) -> bool {
    request.method == "REPORT" && String::from_utf8_lossy(&request.body).contains(kind)
}

struct FixedClock {
    ms: i64,
    zone: TimeZone,
}

impl VaultClock for FixedClock {
    fn now_ms(&self) -> i64 {
        self.ms
    }

    fn time_zone(&self) -> TimeZone {
        self.zone.clone()
    }
}

/// A notebook on a device with one calendar, the fake server's "praca" (its tasks synced with
/// [`PAGE`] when `sync_tasks`).
struct Device {
    loop_: Loop,
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    store: Rc<RefCell<CalendarStore>>,
    sync: CalendarSync,
}

impl Device {
    fn new(loop_: Loop, server: &Rc<FakeCalDav>, sync_tasks: bool) -> Self {
        let fs = MemFs::default();
        fs.mkdir_p("/notes");
        fs.mkdir_p("/state");
        let now = warsaw_ts(2026, 11, 20, 10, 0);
        let vault_clock: Arc<dyn VaultClock> = Arc::new(FixedClock {
            ms: now.as_millisecond(),
            zone: warsaw(),
        });
        let mut vault_raw = Vault::new("/notes", "/state", Arc::new(fs), vault_clock);
        vault_raw.open().expect("vault opens");
        let dialect = dialect_config(vault_raw.config());
        let vault = Rc::new(RefCell::new(vault_raw));
        let index = Rc::new(RefCell::new(VaultIndex::new(dialect)));
        let store = Rc::new(RefCell::new(CalendarStore::new(
            "/state/calendars",
            Rc::new(MemFiles::new()),
        )));
        let opts = server.options();
        let mut settings = CalendarSettings::default();
        settings.accounts.push(Account {
            id: "a-1".to_owned(),
            server: server.url(&opts.root),
            user: opts.user.clone(),
            home_url: server.url(&server.home_path()),
            conflicts: ConflictPolicy::Newer,
            ..Account::default()
        });
        settings.calendars.push(CalendarEntry {
            id: "c-1".to_owned(),
            account: "a-1".to_owned(),
            url: server.calendar_url("praca"),
            name: "Praca".to_owned(),
            sync_tasks,
            task_page: PAGE.to_owned(),
            ..CalendarEntry::default()
        });
        store.borrow_mut().save_settings(&settings);

        let sync = CalendarSync::new(Rc::clone(&store), loop_.post_fn());
        sync.set_vault(Some(&vault), Some(&index));
        let transport: Rc<dyn HttpTransport> = Rc::clone(server) as Rc<dyn HttpTransport>;
        sync.set_transports(Some(transport), None);
        let password = opts.password;
        sync.set_passwords(move |_| password.clone());
        sync.set_zone(Some(warsaw()));
        sync.set_clock(move || now);
        Self {
            loop_,
            vault,
            index,
            store,
            sync,
        }
    }

    fn reindex(&self) {
        let mut v = self.vault.borrow_mut();
        v.rescan();
        let md = v.markdown_files();
        let mut idx = self.index.borrow_mut();
        for f in md {
            if let Some(text) = v.read_text(&f.path) {
                idx.update(&f.path, &text);
            }
        }
    }

    fn run(&self, confirm: bool) -> CalendarRunReport {
        let out = Rc::new(RefCell::new(None));
        let out2 = Rc::clone(&out);
        self.sync.run(true, confirm, move |r| {
            *out2.borrow_mut() = Some(r.clone());
        });
        self.loop_.drain();
        let report = out
            .borrow_mut()
            .take()
            .expect("calendar sync did not finish");
        self.reindex();
        report
    }

    fn ok_run(&self) -> CalendarRunReport {
        let report = self.run(false);
        assert!(!report.error.is_error(), "{}", report.error.message);
        report
    }

    fn page(&self) -> String {
        self.vault.borrow_mut().read_text(PAGE).unwrap_or_default()
    }

    fn state(&self) -> CalendarState {
        self.store.borrow().state("c-1")
    }

    fn set_token(&self, token: &str) {
        let mut st = self.state();
        st.sync_token = token.to_owned();
        self.store.borrow_mut().save_state("c-1", &st);
    }

    /// Path -> ETag of the resources this device keeps.
    fn etags(&self) -> BTreeMap<String, String> {
        self.state()
            .resources
            .into_iter()
            .map(|(p, r)| (p, r.etag))
            .collect()
    }

    /// How many kept resources' data contain `needle`.
    fn count_data(&self, needle: &str) -> usize {
        self.state()
            .resources
            .values()
            .filter(|r| String::from_utf8_lossy(&r.data).contains(needle))
            .count()
    }
}

fn has_member(dev: &Device, name: &str) -> bool {
    dev.state().resources.keys().any(|p| p.ends_with(name))
}

// ---- an event gone by the time it is fetched ---------------------------------------------------

/// An event of an event calendar, listed as changed by `sync-collection`, that the
/// calendar-multiget answers 404 / 410 for (or leaves out and a GET finds gone): no panic, no
/// error, the stale local copy is dropped, the other events stay and the token advances.
#[test]
fn changed_event_gone_in_multiget_is_dropped_and_the_token_advances() {
    for (label, in_multiget, get, gets) in [
        ("multiget 404", Some(404), 500, 0),
        ("multiget 410", Some(410), 500, 0),
        ("omitted, GET 404", None, 404, 1),
        ("omitted, GET 410", None, 410, 1),
    ] {
        let loop_ = Loop::new();
        let server = FakeCalDav::with_defaults(loop_.clone());
        server.add_calendar("praca", praca());
        server.put_member("praca", SPOTKANIE, &vevent("s", "Spotkanie z Łucją"));
        server.put_member("praca", "a.ics", &vevent("a", "Przegląd żółwi"));
        server.put_member("praca", "b.ics", &vevent("b", "Źdźbło trawy"));
        let dev = Device::new(loop_, &server, false);
        dev.ok_run();
        let token = dev.state().sync_token;
        assert!(!token.is_empty(), "{label}");
        assert_eq!(dev.state().resources.len(), 3, "{label}");
        assert!(dev.count_data("Spotkanie z Łucją") == 1, "{label}");

        // Changed on the server, then gone before the multiget asks for it.
        server.put_member("praca", SPOTKANIE, &vevent("s", "Spotkanie przeniesione"));
        let member = format!("{}praca/{SPOTKANIE}", server.home_path());
        let href = encoded(&member);
        let member2 = member.clone();
        server.set_hook(move |request: &TransportRequest, path: &str| {
            if request.method == "GET" && path == member2 {
                return Some(TransportResponse::with_status(get, b""));
            }
            if !is_report(request, "calendar-multiget") {
                return None;
            }
            Some(multistatus(&in_multiget.map_or(String::new(), |s| {
                format!(
                    "<d:response><d:href>{href}</d:href>\
                     <d:status>HTTP/1.1 {s} Gone</d:status></d:response>"
                )
            })))
        });
        server.clear_log();
        let report = dev.run(false);
        assert!(
            !report.error.is_error(),
            "{label}: {}",
            report.error.message
        );
        assert!(!has_member(&dev, SPOTKANIE), "{label}");
        assert_eq!(dev.state().resources.len(), 2, "{label}");
        assert_eq!(dev.count_data("Przegląd żółwi"), 1, "{label}");
        assert_eq!(dev.count_data("Źdźbło trawy"), 1, "{label}");
        assert_ne!(dev.state().sync_token, token, "{label}");
        assert!(dev.state().error.is_empty(), "{label}");
        assert_eq!(report.changed_calendars, vec!["c-1".to_owned()], "{label}");
        assert_eq!(server.count("GET"), gets, "{label}");

        // The next run has nothing to do.
        server.clear_hook();
        server.clear_log();
        let quiet = dev.ok_run();
        assert!(quiet.changed_calendars.is_empty(), "{label}");
        assert_eq!(server.count("GET"), 0, "{label}");
        assert_eq!(dev.state().resources.len(), 2, "{label}");
    }
}

// ---- a multiget failing halfway ----------------------------------------------------------------

const MANY: usize = 60;

fn wydarzenie(i: usize) -> String {
    format!("wydarzenie-{i:02}-żółw.ics")
}

/// 60 events (two multiget batches of at most 50), all changed on the server and one removed;
/// the second multiget fails (`failure`). What the first batch brought is kept, the removal the
/// server listed is applied, but the token is not advanced past the incomplete fetch: the next run
/// lists the changes again and fetches only the ones still stale.
#[test]
fn multiget_failing_halfway_keeps_the_token() {
    type Failure = fn() -> TransportResponse;
    let failures: [(&str, Failure); 4] = [
        ("500", || TransportResponse::with_status(500, b"")),
        ("503", || TransportResponse::with_status(503, b"")),
        ("network", network_error),
        ("malformed", || {
            TransportResponse::with_status(207, b"<d:multistatus xmlns:d=\"DAV:\"><d:resp")
        }),
    ];
    for (label, failure) in failures {
        let loop_ = Loop::new();
        let server = FakeCalDav::with_defaults(loop_.clone());
        server.add_calendar("praca", praca());
        for i in 0..MANY {
            server.put_member(
                "praca",
                &wydarzenie(i),
                &vevent(&format!("w{i}"), &format!("Stare wydarzenie {i} ąćę")),
            );
        }
        let dev = Device::new(loop_, &server, false);
        dev.ok_run();
        let token = dev.state().sync_token;
        assert_eq!(dev.state().resources.len(), MANY, "{label}");
        assert_eq!(dev.count_data("Stare wydarzenie"), MANY, "{label}");

        server.remove_member("praca", &wydarzenie(MANY - 1));
        for i in 0..MANY - 1 {
            server.put_member(
                "praca",
                &wydarzenie(i),
                &vevent(&format!("w{i}"), &format!("Nowe wydarzenie {i} śźż")),
            );
        }
        let multigets = Rc::new(Cell::new(0));
        let multigets2 = Rc::clone(&multigets);
        server.set_hook(move |request: &TransportRequest, _| {
            if !is_report(request, "calendar-multiget") {
                return None;
            }
            multigets2.set(multigets2.get() + 1);
            (multigets2.get() == 2).then(failure)
        });
        server.clear_log();
        let report = dev.run(false);
        assert!(report.error.is_error(), "{label}: no error");
        assert_eq!(report.failed, vec!["c-1".to_owned()], "{label}");
        assert_eq!(multigets.get(), 2, "{label}");
        assert_eq!(server.count("GET"), 0, "{label}");
        let st = dev.state();
        assert_eq!(st.sync_token, token, "{label}: the token advanced");
        assert!(!st.error.is_empty(), "{label}");
        // The first batch's 50 arrived and are kept; the second batch's 9 are still stale.
        assert_eq!(dev.count_data("Nowe wydarzenie"), 50, "{label}");
        assert_eq!(dev.count_data("Stare wydarzenie"), MANY - 1 - 50, "{label}");
        // The server listed the removal itself: applied, and applied again harmlessly next time.
        assert!(!has_member(&dev, &wydarzenie(MANY - 1)), "{label}");
        assert_eq!(st.resources.len(), MANY - 1, "{label}");
        assert!(
            report.changed_calendars.contains(&"c-1".to_owned()),
            "{label}"
        );

        // Healed: the same changes listed again; only the 9 stale ones fetched, in one multiget.
        server.clear_hook();
        server.clear_log();
        dev.ok_run();
        let multiget_bodies: Vec<String> = server
            .requests()
            .iter()
            .filter(|r| r.method == "REPORT")
            .map(|r| String::from_utf8_lossy(&r.body).into_owned())
            .filter(|b| b.contains("calendar-multiget"))
            .collect();
        assert_eq!(multiget_bodies.len(), 1, "{label}");
        assert_eq!(
            multiget_bodies[0].matches("<d:href>").count(),
            MANY - 1 - 50,
            "{label}"
        );
        assert_ne!(dev.state().sync_token, token, "{label}");
        assert_eq!(dev.count_data("Nowe wydarzenie"), MANY - 1, "{label}");
        assert_eq!(dev.count_data("Stare wydarzenie"), 0, "{label}");
        assert!(dev.state().error.is_empty(), "{label}");
    }
}

// ---- a refused sync token ----------------------------------------------------------------------

/// How the full listing after a refused token answers.
#[derive(Clone, Copy, Debug)]
enum Listing {
    /// The server's own listing.
    Served,
    Status(i32),
    Network,
    Malformed,
}

/// 5 events synced (not more: the empty-calendar guard must not be what keeps them), then on the
/// server two removed and one changed; the next `sync-collection`
/// is refused (`refusal`: 403 or 409 with `valid-sync-token`) and the full listing that replaces it
/// answers `listing`. Returns the device, the server, the resources and token before the run, and
/// the run's report.
fn refused_token_run(
    refusal: i32,
    listing: Listing,
) -> (
    Device,
    Rc<FakeCalDav>,
    BTreeMap<String, String>,
    String,
    CalendarRunReport,
) {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member("praca", SPOTKANIE, &vevent("s", "Spotkanie z Łucją"));
    for i in 0..4 {
        server.put_member(
            "praca",
            &format!("e{i}-źdźbło.ics"),
            &vevent(&format!("e{i}"), &format!("Wydarzenie {i} żółć")),
        );
    }
    let dev = Device::new(loop_, &server, false);
    dev.ok_run();
    let before = dev.etags();
    let token = dev.state().sync_token;
    assert_eq!(before.len(), 5);
    assert!(!token.is_empty());

    server.remove_member("praca", "e0-źdźbło.ics");
    server.remove_member("praca", "e1-źdźbło.ics");
    server.put_member("praca", SPOTKANIE, &vevent("s", "Spotkanie przeniesione"));
    server.set_hook(move |request: &TransportRequest, _| {
        if is_report(request, "sync-collection") {
            return Some(TransportResponse::with_status(
                refusal,
                b"<?xml version=\"1.0\"?><d:error xmlns:d=\"DAV:\"><d:valid-sync-token/></d:error>",
            ));
        }
        if request.method != "PROPFIND" || request.header("depth") != "1" {
            return None;
        }
        match listing {
            Listing::Served => None,
            Listing::Status(s) => Some(TransportResponse::with_status(s, b"")),
            Listing::Network => Some(network_error()),
            Listing::Malformed => Some(TransportResponse::with_status(
                207,
                b"<d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>",
            )),
        }
    });
    server.clear_log();
    let report = dev.run(false);
    (dev, server, before, token, report)
}

/// A refused token (403, 409 `valid-sync-token`) is answered with a full listing; whatever it
/// does not list is removed here — but only once it completed.
#[test]
fn refused_token_falls_back_to_a_full_listing() {
    for refusal in [403, 409] {
        let (dev, server, before, token, report) = refused_token_run(refusal, Listing::Served);
        assert!(
            !report.error.is_error(),
            "{refusal}: {}",
            report.error.message
        );
        let methods: Vec<(String, String)> = server
            .requests()
            .iter()
            .map(|r| (r.method.clone(), r.depth.clone()))
            .collect();
        let report_at = methods.iter().position(|(m, _)| m == "REPORT");
        let listing_at = methods
            .iter()
            .position(|(m, d)| m == "PROPFIND" && d == "1");
        assert!(
            report_at.is_some() && listing_at > report_at,
            "{refusal}: {methods:?}"
        );
        assert_eq!(server.count("DELETE"), 0, "{refusal}");
        let st = dev.state();
        assert_eq!(st.resources.len(), 3, "{refusal}");
        assert!(!has_member(&dev, "e0-źdźbło.ics"), "{refusal}");
        assert!(!has_member(&dev, "e1-źdźbło.ics"), "{refusal}");
        assert_eq!(dev.count_data("Spotkanie przeniesione"), 1, "{refusal}");
        assert_ne!(st.sync_token, token, "{refusal}");
        assert!(!st.sync_token.is_empty(), "{refusal}");
        assert_ne!(dev.etags(), before, "{refusal}");
        // The new token is taken: the next run is incremental again.
        server.clear_hook();
        server.clear_log();
        dev.ok_run();
        assert_eq!(
            server
                .requests()
                .iter()
                .filter(|r| r.method == "PROPFIND" && r.depth == "1")
                .count(),
            0,
            "{refusal}"
        );
    }
}

/// The full listing after a refused token fails: nothing at all is removed or changed here, and
/// the old token stays (the next run tries again).
#[test]
fn refused_token_with_a_failing_listing_removes_nothing() {
    for refusal in [403, 409] {
        for listing in [
            Listing::Status(500),
            Listing::Status(404),
            Listing::Network,
            Listing::Malformed,
        ] {
            let label = format!("{refusal}, {listing:?}");
            let (dev, server, before, token, report) = refused_token_run(refusal, listing);
            assert!(report.error.is_error(), "{label}: no error");
            assert_eq!(report.failed, vec!["c-1".to_owned()], "{label}");
            assert_eq!(dev.etags(), before, "{label}");
            assert_eq!(dev.count_data("Spotkanie z Łucją"), 1, "{label}");
            assert_eq!(dev.state().sync_token, token, "{label}");
            assert!(report.changed_calendars.is_empty(), "{label}");
            assert!(
                !server
                    .requests()
                    .iter()
                    .any(|r| r.method == "DELETE" || is_multiget(r)),
                "{label}"
            );
        }
    }
}

fn is_multiget(r: &common::LoggedRequest) -> bool {
    r.method == "REPORT" && String::from_utf8_lossy(&r.body).contains("calendar-multiget")
}

/// The full listing after a refused token completes, but fetching the changed event fails: the
/// listing was complete, so the events it no longer lists are removed; the old token is kept, so
/// the changed one is fetched next time.
#[test]
fn refused_token_then_failing_fetch_keeps_the_token() {
    for refusal in [403, 409] {
        let loop_ = Loop::new();
        let server = FakeCalDav::with_defaults(loop_.clone());
        server.add_calendar("praca", praca());
        server.put_member("praca", SPOTKANIE, &vevent("s", "Spotkanie z Łucją"));
        server.put_member("praca", "gone-ź.ics", &vevent("g", "Usunięte"));
        let dev = Device::new(loop_, &server, false);
        dev.ok_run();
        let token = dev.state().sync_token;
        server.remove_member("praca", "gone-ź.ics");
        server.put_member("praca", SPOTKANIE, &vevent("s", "Spotkanie przeniesione"));
        server.set_hook(move |request: &TransportRequest, _| {
            if is_report(request, "sync-collection") {
                return Some(TransportResponse::with_status(
                    refusal,
                    b"<?xml version=\"1.0\"?><d:error xmlns:d=\"DAV:\"><d:valid-sync-token/></d:error>",
                ));
            }
            is_report(request, "calendar-multiget")
                .then(|| TransportResponse::with_status(500, b""))
        });
        let report = dev.run(false);
        assert!(report.error.is_error(), "{refusal}: no error");
        assert_eq!(dev.state().sync_token, token, "{refusal}");
        assert!(!has_member(&dev, "gone-ź.ics"), "{refusal}");
        assert_eq!(dev.count_data("Spotkanie z Łucją"), 1, "{refusal}");

        server.clear_hook();
        dev.ok_run();
        assert_ne!(dev.state().sync_token, token, "{refusal}");
        assert_eq!(dev.count_data("Spotkanie przeniesione"), 1, "{refusal}");
        assert_eq!(dev.state().resources.len(), 1, "{refusal}");
    }
}

// ---- the deletion guards -----------------------------------------------------------------------

fn listing_server(loop_: &Loop) -> Rc<FakeCalDav> {
    let server = FakeCalDav::new(
        loop_.clone(),
        FakeOptions {
            sync_collection: false, // a full listing every run
            ..FakeOptions::default()
        },
    );
    server.add_calendar("praca", praca());
    server
}

fn zdarzenie(i: usize) -> String {
    format!("zdarzenie-{i:03}-ąćęłńóśźż.ics")
}

/// Events are the server's: what this device keeps of them is a copy that the next listing
/// brings back. A full listing that keeps 1 of 500 known events therefore drops the other 499 from
/// that copy (no confirmation: the server is the source of truth), and a listing that has them
/// again restores them. Only a calendar that is suddenly *empty* (more than 5 known) is held back
/// as a wrong address or a broken server — see `fetch_changes`'s `empty_guard`.
#[test]
fn full_listing_with_one_of_many_events_left_replaces_the_copy() {
    const KNOWN: usize = 500;
    let loop_ = Loop::new();
    let server = listing_server(&loop_);
    for i in 0..KNOWN {
        server.put_member(
            "praca",
            &zdarzenie(i),
            &vevent(&format!("z{i}"), &format!("Zdarzenie {i} żółć")),
        );
    }
    let dev = Device::new(loop_, &server, false);
    dev.ok_run();
    assert_eq!(dev.state().resources.len(), KNOWN);

    for i in 1..KNOWN {
        server.remove_member("praca", &zdarzenie(i));
    }
    let report = dev.ok_run();
    assert!(!report.needs_confirmation);
    assert_eq!(dev.state().resources.len(), 1);
    assert!(has_member(&dev, &zdarzenie(0)));
    assert!(report.changed_calendars.contains(&"c-1".to_owned()));

    // The server has them again: so does this device.
    for i in 1..KNOWN {
        server.put_member(
            "praca",
            &zdarzenie(i),
            &vevent(&format!("z{i}"), &format!("Zdarzenie {i} żółć")),
        );
    }
    dev.ok_run();
    assert_eq!(dev.state().resources.len(), KNOWN);
    assert_eq!(dev.count_data("żółć"), KNOWN);
}

/// The events' guard is about an empty listing only: more than 5 known and none listed is held
/// for a confirmation — reported as `needs_confirmation` with the held events' summaries, no
/// error, nothing removed and the token kept — and a confirmed run believes it; 5 known and none
/// listed is believed at once.
#[test]
fn empty_listing_is_held_back_above_five_events() {
    for (known, held) in [(5, false), (6, true), (500, true)] {
        let loop_ = Loop::new();
        let server = listing_server(&loop_);
        for i in 0..known {
            server.put_member(
                "praca",
                &zdarzenie(i),
                &vevent(&format!("z{i}"), &format!("Zdarzenie {i} ąćęłńóśźż")),
            );
        }
        let dev = Device::new(loop_, &server, false);
        dev.ok_run();
        let before = dev.etags();
        let token = dev.state().sync_token;
        assert_eq!(before.len(), known);
        for i in 0..known {
            server.remove_member("praca", &zdarzenie(i));
        }
        let report = dev.run(false);
        assert!(
            !report.error.is_error(),
            "{known}: {}",
            report.error.message
        );
        assert!(report.failed.is_empty(), "{known}");
        if held {
            assert!(report.needs_confirmation, "{known}: not held");
            let mut expected: Vec<String> = (0..known)
                .map(|i| format!("Zdarzenie {i} ąćęłńóśźż"))
                .collect();
            expected.sort();
            let mut pending = report.pending_deletions.clone();
            pending.sort();
            assert_eq!(pending, expected, "{known}");
            assert_eq!(report.deleted_local, 0, "{known}");
            assert!(report.changed_calendars.is_empty(), "{known}");
            assert_eq!(dev.etags(), before, "{known}");
            assert_eq!(dev.count_data("ąćęłńóśźż"), known, "{known}");
            let st = dev.state();
            assert_eq!(st.sync_token, token, "{known}");
            assert!(st.error.is_empty(), "{known}: {}", st.error);
            // Held again, unchanged, until confirmed.
            let again = dev.run(false);
            assert!(again.needs_confirmation, "{known}");
            assert_eq!(dev.etags(), before, "{known}");
            // Confirmed by hand: believed.
            let confirmed = dev.run(true);
            assert!(
                !confirmed.error.is_error(),
                "{known}: {}",
                confirmed.error.message
            );
            assert!(!confirmed.needs_confirmation, "{known}");
            assert!(confirmed.pending_deletions.is_empty(), "{known}");
            assert!(
                confirmed.changed_calendars.contains(&"c-1".to_owned()),
                "{known}"
            );
        } else {
            assert!(!report.needs_confirmation, "{known}");
            assert!(report.pending_deletions.is_empty(), "{known}");
        }
        assert!(dev.state().resources.is_empty(), "{known}");
        // An empty calendar stays quiet afterwards.
        let quiet = dev.ok_run();
        assert!(!quiet.needs_confirmation, "{known}");
    }
}

/// Tasks are the notes' too: a full listing that keeps 1 of 20 tracked tasks drops the 19 from
/// the server's copy, but their task lines are held back by the task guard
/// (`> 5.max(tracked / 2)` deletions wait for a confirmation) — and a listing that has them again
/// brings everything back with nothing lost.
#[test]
fn full_listing_with_one_of_many_tasks_left_holds_the_task_lines() {
    const KNOWN: usize = 20;
    let loop_ = Loop::new();
    let server = listing_server(&loop_);
    for i in 0..KNOWN {
        server.put_member(
            "praca",
            &format!("t{i:02}.ics"),
            &vtodo(&format!("t{i}"), &format!("Zadanie {i} źdźbło")),
        );
    }
    let dev = Device::new(loop_, &server, true);
    dev.ok_run();
    let page = dev.page();
    assert_eq!(page.matches("źdźbło").count(), KNOWN, "{page}");

    let mut kept = BTreeMap::new();
    for i in 1..KNOWN {
        let name = format!("t{i:02}.ics");
        kept.insert(name.clone(), server.member("praca", &name).unwrap().data);
        server.remove_member("praca", &name);
    }
    let report = dev.ok_run();
    assert!(report.needs_confirmation);
    assert_eq!(report.pending_deletions.len(), KNOWN - 1);
    assert_eq!(report.deleted_local, 0);
    assert_eq!(dev.page(), page);
    assert_eq!(dev.state().tasks.len(), KNOWN);

    for (name, data) in &kept {
        server.put_member("praca", name, data);
    }
    let healed = dev.ok_run();
    assert!(!healed.needs_confirmation);
    assert_eq!(healed.deleted_local, 0);
    assert_eq!(healed.deleted_remote, 0);
    assert_eq!(dev.page(), page);
    assert_eq!(dev.state().resources.len(), KNOWN);
    assert_eq!(server.member_names("praca").len(), KNOWN);
}

// ---- a sync token with XML-special characters --------------------------------------------------

/// The text of every `sync-token` element in `xml`, read with `brulion-qxml`; panics on XML that
/// is not well-formed.
fn sync_tokens_in(xml: &[u8]) -> Vec<String> {
    let mut r = Reader::from_bytes(xml);
    r.set_namespace_processing(true);
    let mut out = Vec::new();
    let mut inside = false;
    let mut text: Vec<u16> = Vec::new();
    while !r.at_end() {
        match r.read_next() {
            TokenType::StartElement => {
                inside = r.name() == "sync-token".encode_utf16().collect::<Vec<_>>();
                text.clear();
            }
            TokenType::Characters if inside => text.extend_from_slice(r.text()),
            TokenType::EndElement if inside => {
                out.push(String::from_utf16(&text).expect("UTF-16"));
                inside = false;
            }
            _ => {}
        }
    }
    assert!(
        !r.has_error(),
        "not well-formed: {}",
        String::from_utf8_lossy(xml)
    );
    out
}

const NASTY_TOKENS: [&str; 6] = [
    "<&]]>",
    "https://dav.example.pl/tok?a=1&b=<żółw>]]>",
    "\"quoted\" & 'apostrophes'",
    "data:,<d:sync-token>x</d:sync-token>",
    "<![CDATA[ąćęłńóśźż]]>",
    "http://dav.example.pl/sync/42",
];

/// `sync_collection` escapes its token: the body is well-formed XML and gives the token back
/// unchanged, and nothing of it leaks as markup.
#[test]
fn sync_collection_body_escapes_the_token() {
    for token in NASTY_TOKENS {
        let body = sync_collection(token);
        assert_eq!(sync_tokens_in(&body), vec![token.to_owned()], "{token}");
        let text = String::from_utf8(body).expect("UTF-8");
        assert!(!text.contains("]]>"), "{token}: {text}");
        assert_eq!(text.matches('<').count(), 10, "{token}: {text}");
    }
}

/// A server's sync token with XML-special characters and Polish letters (escaped in its answer)
/// is kept as the text it stands for and sent back escaped in the next `sync-collection`,
/// round after round.
#[test]
fn nasty_sync_token_round_trips() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member("praca", SPOTKANIE, &vevent("s", "Spotkanie z Łucją"));
    let dev = Device::new(loop_, &server, false);
    dev.ok_run();
    dev.set_token(NASTY_TOKENS[0]);

    let seen = Rc::new(RefCell::new(Vec::<Vec<u8>>::new()));
    let seen2 = Rc::clone(&seen);
    let round = Rc::new(Cell::new(0usize));
    let round2 = Rc::clone(&round);
    server.set_hook(move |request: &TransportRequest, _| {
        if !is_report(request, "sync-collection") {
            return None;
        }
        seen2.borrow_mut().push(request.body.clone());
        let next = NASTY_TOKENS[(round2.get() + 1) % NASTY_TOKENS.len()];
        round2.set(round2.get() + 1);
        let escaped = next
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        Some(multistatus(&format!(
            "<d:sync-token>{escaped}</d:sync-token>"
        )))
    });
    for (i, token) in NASTY_TOKENS.iter().enumerate() {
        assert_eq!(dev.state().sync_token, *token, "before round {i}");
        dev.ok_run();
        let body = seen.borrow()[i].clone();
        assert_eq!(
            sync_tokens_in(&body),
            vec![(*token).to_owned()],
            "round {i}"
        );
        let next = NASTY_TOKENS[(i + 1) % NASTY_TOKENS.len()];
        assert_eq!(dev.state().sync_token, next, "after round {i}");
    }
    assert_eq!(dev.state().resources.len(), 1);
}
