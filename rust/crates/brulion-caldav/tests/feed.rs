//! ICS subscriptions: addresses as people paste them, fetches with validators (304), redirects
//! by hand (never down to http), answers that are no calendar, too large or refused (CORS in the
//! browser), scheduled/manual runs, device lock contention and the store's files (`tst_caldav_feed`).

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_caldav::calendarsync::{CalendarRunReport, CalendarSync};
use brulion_caldav::events::{ParseLimits, occurrences, parse_calendar_data};
use brulion_caldav::feed::{
    DEFAULT_MAX_BYTES, FeedFetcher, FeedResult, feed_url, looks_like_calendar,
};
use brulion_caldav::files::{CalendarFiles, MemFiles};
use brulion_caldav::rrule::ExpandLimits;
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarState, CalendarStore, ConflictPolicy,
    LogEntry, LogKind, Resource, Subscription, TrackedTask,
};
use brulion_qurl::Url;
use brulion_sync::errors::WebDavErrorCode;
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::Callback;
use common::{Loop, TestLocker};
use jiff::SignedDuration;
use jiff::civil::{date, time};
use jiff::tz::TimeZone;
use proptest::prelude::*;

type AnswerFn = Rc<dyn Fn(&TransportRequest) -> TransportResponse>;

struct Answers {
    loop_: Loop,
    answer: RefCell<AnswerFn>,
    seen: RefCell<Vec<TransportRequest>>,
}

impl Answers {
    fn new(loop_: Loop, f: impl Fn(&TransportRequest) -> TransportResponse + 'static) -> Rc<Self> {
        Rc::new(Self {
            loop_,
            answer: RefCell::new(Rc::new(f)),
            seen: RefCell::new(Vec::new()),
        })
    }

    fn set(&self, f: impl Fn(&TransportRequest) -> TransportResponse + 'static) {
        *self.answer.borrow_mut() = Rc::new(f);
    }

    fn last_request(&self) -> TransportRequest {
        let seen = self.seen.borrow();
        let last = seen.last().expect("at least one request");
        TransportRequest {
            method: last.method.clone(),
            url: last.url.clone(),
            headers: last.headers.clone(),
            body: last.body.clone(),
            timeout_ms: last.timeout_ms,
            timeout_while_idle: last.timeout_while_idle,
            max_body_bytes: last.max_body_bytes,
            ..TransportRequest::default()
        }
    }
}

impl HttpTransport for Answers {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let answer = self.answer.borrow().clone();
        let mut r = answer(&request);
        if r.body.len() as i64 > request.body_limit() {
            r = TransportResponse::oversized(&request.method, &request.url, request.max_body_bytes);
        }
        self.seen.borrow_mut().push(request);
        self.loop_.post(move || done(r));
    }
}

fn ok(body: &[u8], etag: &str) -> TransportResponse {
    let mut r = TransportResponse::with_status(200, body);
    if !etag.is_empty() {
        r.headers.insert("etag".to_owned(), etag.to_owned());
    }
    r.headers.insert(
        "last-modified".to_owned(),
        "Fri, 20 Nov 2026 08:00:00 GMT".to_owned(),
    );
    r
}

const FEED: &[u8] = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:\xc5\x9awi\xc4\x99ta w Polsce\r\n\
    X-APPLE-CALENDAR-COLOR:#E91E63\r\nBEGIN:VEVENT\r\nUID:swieto-1\r\nDTSTART;VALUE=DATE:20261111\r\n\
    SUMMARY:Narodowe \xc5\x9awi\xc4\x99to Niepodleg\xc5\x82o\xc5\x9bci\r\nRRULE:FREQ=YEARLY\r\n\
    END:VEVENT\r\nEND:VCALENDAR\r\n";

fn run_fetch(
    loop_: &Loop,
    fetcher: &FeedFetcher,
    url: &Url,
    etag: &str,
    modified: &str,
) -> FeedResult {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    fetcher.fetch(url, etag, modified, move |r| {
        *out2.borrow_mut() = Some(r);
    });
    loop_.drain();
    out.borrow_mut().take().expect("fetch answered")
}

#[test]
fn addresses() {
    let rows = [
        (
            "webcal",
            "webcal://p01-calendars.icloud.com/published/2/abc",
            "https://p01-calendars.icloud.com/published/2/abc",
        ),
        (
            "webcals",
            "WEBCALS://example.pl/kalendarz.ics",
            "https://example.pl/kalendarz.ics",
        ),
        (
            "https with query",
            " https://calendar.google.com/calendar/ical/x%40group/private-ab/basic.ics ",
            "https://calendar.google.com/calendar/ical/x%40group/private-ab/basic.ics",
        ),
        (
            "no scheme",
            "example.pl/swieta.ics",
            "https://example.pl/swieta.ics",
        ),
        (
            "http",
            "http://intranet.firma.pl/plan.ics",
            "http://intranet.firma.pl/plan.ics",
        ),
        (
            "user info dropped",
            "https://jan:haslo@example.pl/k.ics",
            "https://example.pl/k.ics",
        ),
        (
            "polish host",
            "https://kalendarz.zażółć.pl/a.ics",
            "https://kalendarz.xn--za-6ja4f8n1l.pl/a.ics",
        ),
        ("ftp", "ftp://example.pl/a.ics", ""),
        ("spaces", "https://example.pl/moje święta.ics", ""),
        ("empty", "  ", ""),
        ("no host", "https:///a.ics", ""),
        ("file", "file:///etc/passwd", ""),
    ];
    for (label, typed, want) in rows {
        let got = feed_url(typed);
        if want.is_empty() {
            let err = got.expect_err(label);
            assert!(!err.is_empty(), "{label}");
        } else {
            let url = got.unwrap_or_else(|e| panic!("{label}: {e}"));
            assert!(url.is_valid(), "{label}");
            assert_eq!(url.to_encoded(), want, "{label}");
        }
    }
}

#[test]
fn conditional_fetch() {
    let loop_ = Loop::new();
    let net = Answers::new(loop_.clone(), |r| {
        if r.header("if-none-match") == "\"v1\"" {
            return TransportResponse::with_status(304, b"");
        }
        ok(FEED, "\"v1\"")
    });
    let transport: Rc<dyn HttpTransport> = net.clone();
    let fetcher = FeedFetcher::new(transport);
    let url = Url::new("https://example.pl/swieta.ics");
    let first = run_fetch(&loop_, &fetcher, &url, "", "");
    assert!(first.ok());
    assert_eq!(first.data, FEED);
    assert_eq!(first.etag, "\"v1\"");
    assert_eq!(first.last_modified, "Fri, 20 Nov 2026 08:00:00 GMT");
    assert_eq!(net.last_request().header("user-agent"), "Brulion");
    assert!(net.last_request().header("authorization").is_empty());

    let second = run_fetch(&loop_, &fetcher, &url, &first.etag, &first.last_modified);
    assert!(second.ok());
    assert!(second.not_modified);
    assert_eq!(
        net.last_request().header("if-modified-since"),
        "Fri, 20 Nov 2026 08:00:00 GMT"
    );

    // In the browser: no User-Agent of the page's own.
    fetcher.set_browser(true);
    run_fetch(&loop_, &fetcher, &url, "", "");
    assert!(!net.last_request().has_header("user-agent"));
}

#[test]
fn redirects() {
    let loop_ = Loop::new();
    let net = Answers::new(loop_.clone(), |r| {
        let host = Url::new(&r.url).host();
        if host == "stary.example.pl" {
            return TransportResponse::with_headers(
                302,
                b"",
                &[("location", "https://nowy.example.com/kalendarz.ics")],
            );
        }
        if host == "pętla.example.pl" {
            return TransportResponse::with_headers(302, b"", &[("location", "/znowu")]);
        }
        if host == "dol.example.pl" {
            return TransportResponse::with_headers(
                302,
                b"",
                &[("location", "http://dol.example.pl/k.ics")],
            );
        }
        ok(FEED, "")
    });
    let transport: Rc<dyn HttpTransport> = net.clone();
    let fetcher = FeedFetcher::new(transport);
    let r = run_fetch(
        &loop_,
        &fetcher,
        &Url::new("https://stary.example.pl/k.ics"),
        "",
        "",
    );
    assert!(r.ok(), "{}", r.error.message);
    assert_eq!(r.url.host(), "nowy.example.com"); // another server: fine, no credentials travel
    assert!(
        !run_fetch(
            &loop_,
            &fetcher,
            &Url::new("https://pętla.example.pl/k.ics"),
            "",
            ""
        )
        .ok()
    );
    assert!(
        !run_fetch(
            &loop_,
            &fetcher,
            &Url::new("https://dol.example.pl/k.ics"),
            "",
            ""
        )
        .ok()
    );
}

#[test]
fn redirects_block_ssrf_to_private_loopback_and_link_local() {
    let loop_ = Loop::new();
    let targets = [
        "https://127.0.0.1/secret.ics",
        "https://localhost/secret.ics",
        "https://sub.localhost/secret.ics",
        "https://169.254.169.254/latest/meta-data/",
        "https://10.0.0.1/internal.ics",
        "https://172.16.0.5/internal.ics",
        "https://192.168.1.1/router.ics",
        "https://0.0.0.0/local.ics",
        "https://[::1]/secret.ics",
        "https://[::ffff:127.0.0.1]/secret.ics",
        "https://[fe80::1]/link.ics",
        "https://[fc00::1]/ula.ics",
        "https://metadata.google.internal/computeMetadata/v1/",
        "https://printer.local/cal.ics",
    ];
    for target in targets {
        let target_owned = target.to_owned();
        let net = Answers::new(loop_.clone(), move |r| {
            let host = Url::new(&r.url).host();
            if host == "public.example.pl" {
                return TransportResponse::with_headers(302, b"", &[("location", &target_owned)]);
            }
            ok(FEED, "")
        });
        let transport: Rc<dyn HttpTransport> = net.clone();
        let fetcher = FeedFetcher::new(transport);
        let res = run_fetch(
            &loop_,
            &fetcher,
            &Url::new("https://public.example.pl/cal.ics"),
            "",
            "",
        );
        assert!(!res.ok(), "redirect to {target} should have been refused");
        assert!(res.error.is(WebDavErrorCode::Http), "{target}");
        assert_eq!(net.seen.borrow().len(), 1, "must not contact {target}");
    }

    // An initial loopback URL may follow a loopback redirect (e.g., local test/dev server),
    // but must still refuse redirecting to non-loopback private/link-local addresses.
    let net_local = Answers::new(loop_.clone(), |r| {
        if r.url.ends_with("/start.ics") {
            return TransportResponse::with_headers(
                302,
                b"",
                &[("location", "http://127.0.0.1:8080/final.ics")],
            );
        }
        if r.url.ends_with("/evil.ics") {
            return TransportResponse::with_headers(
                302,
                b"",
                &[("location", "http://169.254.169.254/latest/meta-data/")],
            );
        }
        ok(FEED, "")
    });
    let transport: Rc<dyn HttpTransport> = net_local.clone();
    let fetcher = FeedFetcher::new(transport);
    let ok_local = run_fetch(
        &loop_,
        &fetcher,
        &Url::new("http://127.0.0.1:8080/start.ics"),
        "",
        "",
    );
    assert!(ok_local.ok(), "{}", ok_local.error.message);
    assert!(ok_local.url.to_encoded().ends_with("/final.ics"));

    let blocked_meta = run_fetch(
        &loop_,
        &fetcher,
        &Url::new("http://127.0.0.1:8080/evil.ics"),
        "",
        "",
    );
    assert!(!blocked_meta.ok());
}

#[test]
fn refused() {
    let loop_ = Loop::new();
    let body = Rc::new(RefCell::new(Vec::<u8>::new()));
    let status = Rc::new(RefCell::new(200));
    let network_error = Rc::new(RefCell::new(String::new()));
    let (b2, s2, n2) = (
        Rc::clone(&body),
        Rc::clone(&status),
        Rc::clone(&network_error),
    );
    let net = Answers::new(loop_.clone(), move |_| TransportResponse {
        status: *s2.borrow(),
        body: b2.borrow().clone(),
        network_error: n2.borrow().clone(),
        ..TransportResponse::default()
    });
    let transport: Rc<dyn HttpTransport> = net.clone();
    let fetcher = FeedFetcher::new(transport);
    let url = Url::new("https://example.pl/k.ics");

    *body.borrow_mut() = b"<!DOCTYPE html><html><body>Zaloguj si\xc4\x99</body></html>".to_vec();
    assert!(
        run_fetch(&loop_, &fetcher, &url, "", "")
            .error
            .is(WebDavErrorCode::Parse)
    );

    *status.borrow_mut() = 404;
    assert!(
        run_fetch(&loop_, &fetcher, &url, "", "")
            .error
            .is(WebDavErrorCode::NotFound)
    );

    *status.borrow_mut() = 401;
    assert!(
        run_fetch(&loop_, &fetcher, &url, "", "")
            .error
            .is(WebDavErrorCode::Auth)
    );

    *status.borrow_mut() = 200;
    fetcher.set_max_bytes(100);
    *body.borrow_mut() = FEED.to_vec();
    assert!(
        run_fetch(&loop_, &fetcher, &url, "", "")
            .error
            .is(WebDavErrorCode::Oversized)
    );

    fetcher.set_max_bytes(DEFAULT_MAX_BYTES);
    *status.borrow_mut() = 0;
    *network_error.borrow_mut() = "Network error".to_owned();
    let r = run_fetch(&loop_, &fetcher, &url, "", "");
    assert!(r.error.is(WebDavErrorCode::Network));
    assert!(!r.maybe_cors);

    fetcher.set_browser(true);
    assert!(run_fetch(&loop_, &fetcher, &url, "", "").maybe_cors);

    // A BOM and blank lines before the calendar are fine.
    *status.borrow_mut() = 200;
    network_error.borrow_mut().clear();
    let mut with_bom = b"\xEF\xBB\xBF\r\n\r\n".to_vec();
    with_bom.extend_from_slice(FEED);
    *body.borrow_mut() = with_bom;
    assert!(run_fetch(&loop_, &fetcher, &url, "", "").ok());
    assert!(looks_like_calendar(b"begin:vcalendar\r\n"));
    assert!(!looks_like_calendar(b"BEGIN:VCARD\r\n"));
    assert!(!looks_like_calendar(b""));
}

#[test]
fn subscription_run() {
    let loop_ = Loop::new();
    let files = Rc::new(MemFiles::new());
    let store = Rc::new(RefCell::new(CalendarStore::new("/state/calendars", files)));
    let mut settings = CalendarSettings::default();
    settings.subscriptions.push(Subscription {
        id: "s-1".to_owned(),
        url: "https://example.pl/swieta.ics".to_owned(),
        refresh_minutes: 60,
        ..Subscription::default()
    });
    store.borrow_mut().save_settings(&settings);

    let answers = Rc::new(Cell::new(0i32));
    let answers2 = Rc::clone(&answers);
    let net = Answers::new(loop_.clone(), move |r| {
        answers2.set(answers2.get() + 1);
        if !r.header("if-none-match").is_empty() {
            return TransportResponse::with_status(304, b"");
        }
        ok(FEED, "\"v1\"")
    });

    let sync = CalendarSync::new(Rc::clone(&store), loop_.post_fn());
    let transport: Rc<dyn HttpTransport> = net.clone();
    sync.set_transports(None, Some(transport));
    let now = Rc::new(Cell::new(
        date(2026, 11, 20)
            .to_datetime(time(10, 0, 0, 0))
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
            .timestamp(),
    ));
    let now2 = Rc::clone(&now);
    sync.set_clock(move || now2.get());

    let run = |manual: bool| -> CalendarRunReport {
        let out = Rc::new(RefCell::new(None));
        let out2 = Rc::clone(&out);
        sync.run(manual, false, move |r| {
            *out2.borrow_mut() = Some(r.clone());
        });
        loop_.drain();
        out.borrow_mut().take().expect("run finished")
    };

    let report = run(false);
    assert_eq!(report.refreshed, 1);
    assert_eq!(store.borrow().feed_data("s-1"), FEED);
    {
        let st = store.borrow();
        let s = st.settings();
        let named = s.subscription("s-1").expect("subscription exists");
        assert_eq!(named.name, "Święta w Polsce");
        assert_eq!(named.color, "#e91e63");
        assert_eq!(st.feed_meta("s-1").events, 1);
    }

    // Not due yet: nothing is asked.
    now.set(
        now.get()
            .checked_add(SignedDuration::from_secs(30 * 60))
            .unwrap(),
    );
    run(false);
    assert_eq!(answers.get(), 1);

    // Due: asked with the validators, unchanged (304).
    now.set(
        now.get()
            .checked_add(SignedDuration::from_secs(31 * 60))
            .unwrap(),
    );
    let report = run(false);
    assert_eq!(answers.get(), 2);
    assert_eq!(report.refreshed, 1);
    assert_eq!(store.borrow().feed_data("s-1"), FEED);

    // By hand: always asked.
    run(true);
    assert_eq!(answers.get(), 3);

    // A failure: the copy stays, the error is kept and logged once.
    net.set(|_| TransportResponse::with_status(503, b""));
    let report = run(true);
    assert_eq!(report.failed, vec!["s-1".to_owned()]);
    assert_eq!(store.borrow().feed_meta("s-1").error, "server");
    assert_eq!(store.borrow().feed_data("s-1"), FEED);
    assert!(
        store
            .borrow()
            .log()
            .iter()
            .any(|e| e.kind == LogKind::Error && e.code == "server")
    );

    // The events of the copy.
    let data = parse_calendar_data(&store.borrow().feed_data("s-1"), &ParseLimits::default());
    let (occ, _) = occurrences(
        &data,
        date(2027, 11, 1),
        date(2027, 11, 30),
        &TimeZone::UTC,
        &ExpandLimits::default(),
    );
    assert_eq!(occ.len(), 1);
}

#[test]
fn one_run_at_a_time() {
    // The app and Android's background check over one notebook's calendars: the second waits for
    // the next turn (its run ends at once, cancelled), and reads what the first wrote.
    let loop_ = Loop::new();
    let files = Rc::new(MemFiles::new());
    let locker = TestLocker::new();

    let first = Rc::new(RefCell::new(CalendarStore::new(
        "/state/calendars",
        files.clone(),
    )));
    let mut settings = CalendarSettings::default();
    settings.subscriptions.push(Subscription {
        id: "s-1".to_owned(),
        url: "https://example.pl/swieta.ics".to_owned(),
        ..Subscription::default()
    });
    first.borrow_mut().save_settings(&settings);

    let second = Rc::new(RefCell::new(CalendarStore::new("/state/calendars", files)));
    let net = Answers::new(loop_.clone(), |_| ok(FEED, ""));

    let a = CalendarSync::new(Rc::clone(&first), loop_.post_fn());
    let b = CalendarSync::new(Rc::clone(&second), loop_.post_fn());
    let transport: Rc<dyn HttpTransport> = net.clone();
    a.set_transports(None, Some(Rc::clone(&transport)));
    b.set_transports(None, Some(transport));
    a.set_locker(Some(locker.locker()));
    b.set_locker(Some(locker.locker()));

    let ra = Rc::new(RefCell::new(None));
    let rb = Rc::new(RefCell::new(None));
    let ra2 = Rc::clone(&ra);
    let rb2 = Rc::clone(&rb);
    a.run(true, false, move |r| *ra2.borrow_mut() = Some(r.clone()));
    b.run(true, false, move |r| *rb2.borrow_mut() = Some(r.clone()));
    loop_.drain();

    let ra = ra.borrow_mut().take().expect("first run finished");
    let rb = rb.borrow_mut().take().expect("second run finished");
    assert!(!ra.cancelled);
    assert_eq!(ra.refreshed, 1);
    assert!(rb.cancelled);
    assert_eq!(rb.refreshed, 0);

    // The other one's next run reads the store again: the feed's name arrived meanwhile.
    net.set(|_| TransportResponse::with_status(304, b""));
    let rb_next = Rc::new(RefCell::new(None));
    let rb_next2 = Rc::clone(&rb_next);
    b.run(false, false, move |r| {
        *rb_next2.borrow_mut() = Some(r.clone());
    });
    loop_.drain();
    let rb_next = rb_next.borrow_mut().take().expect("next run finished");
    assert!(!rb_next.cancelled);
    assert_eq!(
        second.borrow().settings().subscription("s-1").unwrap().name,
        "Święta w Polsce"
    );
}

#[test]
fn store_files() {
    let files = Rc::new(MemFiles::new());
    let mut settings = CalendarSettings::default();
    let a = Account {
        id: "a-1".to_owned(),
        server: "https://chmura.example.pl".to_owned(),
        user: "jan".to_owned(),
        conflicts: ConflictPolicy::KeepBoth,
        interval_minutes: 30,
        ..Account::default()
    };
    settings.accounts.push(a);
    let c = CalendarEntry {
        id: "c-1".to_owned(),
        account: "a-1".to_owned(),
        url: "https://chmura.example.pl/remote.php/dav/calendars/jan/praca/".to_owned(),
        name: "Praca — ważne".to_owned(),
        components: vec!["VTODO".to_owned()],
        sync_tasks: true,
        task_page: "Kalendarze/Praca.md".to_owned(),
        ..CalendarEntry::default()
    };
    settings.calendars.push(c.clone());
    let mut orphan = c.clone();
    orphan.id = "c-2".to_owned();
    orphan.account = "nie-ma".to_owned();
    settings.calendars.push(orphan);

    {
        let mut store = CalendarStore::new("/state/calendars", files.clone());
        assert!(store.save_settings(&settings));
        let mut st = CalendarState {
            sync_token: "tok".to_owned(),
            ..CalendarState::default()
        };
        st.resources.insert(
            "/a.ics".to_owned(),
            Resource {
                etag: "e1".to_owned(),
                uid: "a".to_owned(),
                kind: "VTODO".to_owned(),
                data: b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".to_vec(),
            },
        );
        let mut t = TrackedTask {
            path: "/a.ics".to_owned(),
            block_id: "ca".to_owned(),
            ..TrackedTask::default()
        };
        t.local.summary = "Żółw".to_owned();
        st.tasks.insert("a".to_owned(), t);
        assert!(store.save_state("c-1", &st));
        let at = date(2026, 11, 20)
            .to_datetime(time(10, 0, 0, 0))
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
            .timestamp();
        store.append(LogEntry {
            at: Some(at),
            kind: LogKind::Conflict,
            text: "Zadanie".to_owned(),
            ..LogEntry::default()
        });
    }

    let mut again = CalendarStore::new("/state/calendars", files.clone());
    assert_eq!(again.settings().accounts, settings.accounts);
    assert_eq!(again.settings().calendars.len(), 1); // the calendar of an unknown account is dropped
    assert_eq!(again.settings().calendars[0], c);
    assert_eq!(again.state("c-1").sync_token, "tok");
    assert_eq!(again.state("c-1").tasks["a"].local.summary, "Żółw");
    assert_eq!(again.log().len(), 1);
    assert_eq!(again.log()[0].kind, LogKind::Conflict);
    again.forget("c-1");
    assert!(again.state("c-1").tasks.is_empty());

    // A broken file: empty settings, no crash.
    assert!(files.write_private("/state/calendars/calendars.json", b"{ to nie jest json"));
    let damaged = CalendarStore::new("/state/calendars", files);
    assert!(damaged.settings().accounts.is_empty());
    assert!(CalendarStore::new_id('s').starts_with("s-"));
}

proptest! {
    /// Accepted feed addresses never contain user info or a fragment and always use http(s).
    #[test]
    fn feed_url_sanitizes(text in "\\PC{0,120}") {
        if let Ok(url) = feed_url(&text) {
            prop_assert!(url.is_valid());
            prop_assert!(url.scheme() == "https" || url.scheme() == "http");
            prop_assert!(!url.host().is_empty());
            prop_assert!(!url.has_user_info());
            prop_assert!(!url.has_fragment());
        }
    }
}
