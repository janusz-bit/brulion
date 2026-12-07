//! ICS subscriptions: addresses as people paste them, fetches with validators (304), redirects
//! by hand (never down to http), answers that are no calendar, too large or refused (CORS in the
//! browser), and the store's files (`tst_caldav_feed`; the `CalendarSync` runs arrive with
//! `calendarsync`).

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_caldav::feed::{
    DEFAULT_MAX_BYTES, FeedFetcher, FeedResult, feed_url, looks_like_calendar,
};
use brulion_caldav::files::{CalendarFiles, MemFiles};
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarState, CalendarStore, ConflictPolicy,
    LogEntry, LogKind, Resource, TrackedTask,
};
use brulion_qurl::Url;
use brulion_sync::errors::WebDavErrorCode;
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::Callback;
use common::Loop;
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
