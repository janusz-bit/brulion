//! The CalDAV client against [`FakeCalDav`]: discovery (well-known, principal, home set, a
//! calendar's own address, the namespace prefixes servers use), Basic and Digest authentication,
//! a wrong password, sync-collection with removed members and a refused token, the ETag fallback
//! of a server without it, calendar-multiget and its GET fallback, conditional writes, malformed
//! answers, free/busy, and where the password may travel (`tst_caldav_client`).

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_caldav::client::{
    CalDavClient, ChangeSet, Discovery, RemoteResource, WriteResult, may_carry_credentials,
    normalize_etag,
};
use brulion_caldav::davxml::{
    NS_DAV, parse_error_conditions, parse_multistatus, proppatch_calendar,
};
use brulion_caldav::freebusy::{AttendeeBusy, BusyPeriod};
use brulion_caldav::urls::resolve;
use brulion_qurl::Url;
use brulion_sync::errors::{WebDavError, WebDavErrorCode};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use common::{FakeCalDav, FakeCalendar, FakeOptions, Loop};
use jiff::Timestamp;
use jiff::civil::{date, time};
use jiff::tz::TimeZone;
use proptest::prelude::*;

fn todo(uid: &str, summary: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:{uid}\r\nSUMMARY:{summary}\r\n\
         END:VTODO\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

fn utc(y: i16, m: i8, d: i8, h: i8, min: i8) -> Timestamp {
    date(y, m, d)
        .to_datetime(time(h, min, 0, 0))
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp()
}

fn run_discover(loop_: &Loop, client: &CalDavClient) -> Discovery {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    client.discover(move |d| {
        *out2.borrow_mut() = Some(d);
    });
    loop_.drain();
    out.borrow_mut().take().expect("discover answered")
}

fn run_changes(loop_: &Loop, client: &CalDavClient, calendar: &Url, token: &str) -> ChangeSet {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    client.changes(calendar, token, move |c| {
        *out2.borrow_mut() = Some(c);
    });
    loop_.drain();
    out.borrow_mut().take().expect("changes answered")
}

fn run_fetch(
    loop_: &Loop,
    client: &CalDavClient,
    calendar: &Url,
    paths: &[String],
) -> (Vec<RemoteResource>, WebDavError) {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    client.fetch(calendar, paths, move |r, e| {
        *out2.borrow_mut() = Some((r, e));
    });
    loop_.drain();
    out.borrow_mut().take().expect("fetch answered")
}

fn run_put(
    loop_: &Loop,
    client: &CalDavClient,
    path: &str,
    data: &[u8],
    if_match: &str,
) -> WriteResult {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    client.put(path, data, if_match, move |r| {
        *out2.borrow_mut() = Some(r);
    });
    loop_.drain();
    out.borrow_mut().take().expect("put answered")
}

fn run_remove(loop_: &Loop, client: &CalDavClient, path: &str, if_match: &str) -> WebDavError {
    let out = Rc::new(RefCell::new(None));
    let out2 = Rc::clone(&out);
    client.remove(path, if_match, move |e| {
        *out2.borrow_mut() = Some(e);
    });
    loop_.drain();
    out.borrow_mut().take().expect("remove answered")
}

fn names(list: &[RemoteResource]) -> Vec<String> {
    let mut out: Vec<String> = list
        .iter()
        .map(|r| r.path.rsplit('/').next().unwrap_or("").to_owned())
        .collect();
    out.sort();
    out
}

#[test]
fn discovery() {
    let rows = [
        ("server root, basic", "https://dav.example.pl", false, "d"),
        ("dav root, digest", "https://dav.example.pl/dav/", true, "d"),
        (
            "principal, capital prefix",
            "https://dav.example.pl/dav/principals/jan/",
            false,
            "D",
        ),
        ("no prefix", "https://dav.example.pl/", true, ""),
    ];
    for (label, address, digest, prefix) in rows {
        let loop_ = Loop::new();
        let o = FakeOptions {
            digest,
            prefix: prefix.to_owned(),
            well_known: address == "https://dav.example.pl",
            ..FakeOptions::default()
        };
        let server = FakeCalDav::new(loop_.clone(), o);
        server.add_calendar("praca", FakeCalendar::named("Praca", "#1e88e5", &[]));
        server.add_calendar(
            "zakupy",
            FakeCalendar::named("Zakupy & dom", "#43a047", &["VTODO"]),
        );
        let mut shared = FakeCalendar::named("Święta", "", &["VEVENT"]);
        shared.read_only = true;
        server.add_calendar("swieta", shared);

        let transport: Rc<dyn HttpTransport> = server.clone();
        let client = CalDavClient::new(
            transport,
            &Url::new(address),
            &server.options().user,
            &server.options().password,
        );
        let d = run_discover(&loop_, &client);
        assert!(
            !d.error.is_error(),
            "{label}: unexpected error: {}",
            d.error.message
        );
        assert_eq!(
            d.principal_url,
            server.url(&server.principal_path()),
            "{label}"
        );
        assert_eq!(d.home_url, server.url(&server.home_path()), "{label}");
        // The account's own calendar addresses (RFC 6638 calendar-user-address-set): how
        // invitations name it — e-mails without mailto: in lower case, the principal's URI as
        // written.
        assert_eq!(
            d.addresses,
            vec![
                "jan.kowalski@example.pl".to_owned(),
                "jan@example.pl".to_owned(),
                server.principal_path(),
            ],
            "{label}"
        );
        assert_eq!(d.calendars.len(), 3, "{label}"); // the inbox is no calendar
        assert_eq!(d.calendars[0].name, "Praca", "{label}");
        assert_eq!(d.calendars[0].color, "#1e88e5", "{label}");
        assert!(
            d.calendars[0].holds_events() && d.calendars[0].holds_tasks(),
            "{label}"
        );
        assert_eq!(d.calendars[1].name, "Święta", "{label}");
        assert!(d.calendars[1].read_only, "{label}");
        assert!(!d.calendars[1].holds_tasks(), "{label}");
        assert_eq!(d.calendars[2].name, "Zakupy & dom", "{label}");
        assert!(!d.calendars[2].holds_events(), "{label}");
        assert!(!d.calendars[2].sync_token.is_empty(), "{label}");
        assert!(!d.calendars[2].ctag.is_empty(), "{label}");
        // Every request after the challenge was authorized.
        for r in server.requests() {
            if r.path != "/.well-known/caldav" {
                assert!(r.authorized || digest, "{label}: {}", r.path);
            }
        }
    }
}

#[test]
fn calendar_address() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", FakeCalendar::named("Praca", "#1e88e5", &[]));
    let url = server.calendar_url("praca");
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(
        transport,
        &Url::new(&url),
        &server.options().user,
        &server.options().password,
    );
    let d = run_discover(&loop_, &client);
    assert!(!d.error.is_error(), "{}", d.error.message);
    assert_eq!(d.calendars.len(), 1);
    assert_eq!(d.calendars[0].url, url);
}

#[test]
fn wrong_password() {
    for digest in [false, true] {
        let loop_ = Loop::new();
        let o = FakeOptions {
            digest,
            ..FakeOptions::default()
        };
        let server = FakeCalDav::new(loop_.clone(), o);
        let transport: Rc<dyn HttpTransport> = server.clone();
        let client = CalDavClient::new(
            transport,
            &Url::new("https://dav.example.pl/dav/"),
            "jan",
            "złe hasło",
        );
        let d = run_discover(&loop_, &client);
        assert!(d.error.is(WebDavErrorCode::Auth));
        assert!(server.requests().len() <= 3); // no endless retries
    }
}

#[test]
fn no_caldav() {
    let loop_ = Loop::new();
    let o = FakeOptions {
        well_known: false,
        ..FakeOptions::default()
    };
    let server = FakeCalDav::new(loop_.clone(), o);
    server.set_hook(|_, path| {
        if path == "/" || path.is_empty() {
            return Some(TransportResponse::with_status(
                200,
                b"<html><body>Witaj na stronie</body></html>",
            ));
        }
        None
    });
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(
        Rc::clone(&transport),
        &Url::new("https://dav.example.pl"),
        "jan",
        &server.options().password,
    );
    let d = run_discover(&loop_, &client);
    assert!(d.error.is(WebDavErrorCode::NotFound));
    // A host that does not answer: a network error.
    let nowhere = CalDavClient::new(
        transport,
        &Url::new("https://nieistnieje.example.com"),
        "jan",
        "x",
    );
    assert!(
        run_discover(&loop_, &nowhere)
            .error
            .is(WebDavErrorCode::Network)
    );
}

#[test]
fn incremental_changes() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", FakeCalendar::named("Praca", "", &[]));
    server.put_member("praca", "a.ics", &todo("a", "Pierwsze"));
    server.put_member("praca", "b.ics", &todo("b", "Drugie"));
    let url = Url::new(&server.calendar_url("praca"));
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(transport, &url, "jan", &server.options().password);

    // The first run: every member, and a token.
    let first = run_changes(&loop_, &client, &url, "");
    assert!(!first.error.is_error(), "{}", first.error.message);
    assert!(first.complete);
    assert_eq!(names(&first.changed), vec!["a.ics", "b.ics"]);
    assert!(!first.sync_token.is_empty());

    // Changes since: one changed, one removed, one new — nothing else.
    server.put_member("praca", "a.ics", &todo("a", "Pierwsze, zmienione"));
    server.remove_member("praca", "b.ics");
    server.put_member("praca", "zażółć.ics", &todo("c", "Trzecie"));
    server.clear_log();
    let next = run_changes(&loop_, &client, &url, &first.sync_token);
    assert!(!next.error.is_error(), "{}", next.error.message);
    assert!(!next.complete);
    assert_eq!(names(&next.changed), vec!["a.ics", "zażółć.ics"]);
    assert_eq!(next.removed.len(), 1);
    assert!(next.removed[0].ends_with("/b.ics"));
    assert_eq!(server.count("REPORT"), 1);
    assert_eq!(server.count("PROPFIND"), 0);

    // The data of the changed ones in one multiget.
    server.clear_log();
    let paths = [next.changed[0].path.clone(), next.changed[1].path.clone()];
    let (data, err) = run_fetch(&loop_, &client, &url, &paths);
    assert!(!err.is_error(), "{}", err.message);
    assert_eq!(data.len(), 2);
    assert_eq!(server.count("REPORT"), 1);
    assert!(String::from_utf8_lossy(&data[0].data).contains("BEGIN:VTODO"));
    assert!(!data[0].etag.is_empty());

    // Nothing changed: nothing listed.
    let quiet = run_changes(&loop_, &client, &url, &next.sync_token);
    assert!(quiet.changed.is_empty() && quiet.removed.is_empty());
}

#[test]
fn refused_token() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", FakeCalendar::named("Praca", "", &[]));
    server.put_member("praca", "a.ics", &todo("a", "Pierwsze"));
    let url = Url::new(&server.calendar_url("praca"));
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(transport, &url, "jan", &server.options().password);
    let first = run_changes(&loop_, &client, &url, "");
    server.expire_tokens();
    let again = run_changes(&loop_, &client, &url, &first.sync_token);
    assert!(!again.error.is_error(), "{}", again.error.message);
    assert!(again.complete); // every member listed again: the caller compares the ETags
    assert_eq!(names(&again.changed), vec!["a.ics"]);
    assert!(!again.sync_token.is_empty());
    assert_ne!(again.sync_token, first.sync_token);
}

#[test]
fn no_sync_collection() {
    let loop_ = Loop::new();
    let o = FakeOptions {
        sync_collection: false,
        ..FakeOptions::default()
    };
    let server = FakeCalDav::new(loop_.clone(), o);
    server.add_calendar("praca", FakeCalendar::named("Praca", "", &[]));
    server.put_member("praca", "a.ics", &todo("a", "Pierwsze"));
    let url = Url::new(&server.calendar_url("praca"));
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(transport, &url, "jan", &server.options().password);
    let first = run_changes(&loop_, &client, &url, "");
    assert!(first.complete);
    assert!(first.sync_token.is_empty()); // no token: the ETags are compared every time
    assert_eq!(names(&first.changed), vec!["a.ics"]);
    // Asked with a token anyway (an old one): the listing again.
    let second = run_changes(&loop_, &client, &url, "http://dav.example.pl/sync/1");
    assert!(second.complete);
}

#[test]
fn truncated_listing_is_not_complete() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", FakeCalendar::named("Praca", "", &[]));
    let url = Url::new(&server.calendar_url("praca"));
    let home = server.home_path();
    // The calendar's own href without its slash, then one member: the rest was cut off.
    let body = format!(
        "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\">\
         <d:response><d:href>{home}praca</d:href>\
         <d:status>HTTP/1.1 507 Insufficient Storage</d:status></d:response>\
         <d:response><d:href>{home}praca/zażółć.ics</d:href><d:propstat><d:prop>\
         <d:getetag>\"1\"</d:getetag><d:resourcetype/></d:prop>\
         <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"
    );
    server.set_hook(move |request: &TransportRequest, _| {
        (request.method == "PROPFIND" && request.header("depth") == "1")
            .then(|| TransportResponse::with_status(207, body.as_bytes()))
    });
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(transport, &url, "jan", &server.options().password);
    let set = run_changes(&loop_, &client, &url, "");
    assert!(!set.error.is_error(), "{}", set.error.message);
    assert!(!set.complete);
    assert!(set.removed.is_empty());
    assert!(set.sync_token.is_empty()); // listed again next time
    assert_eq!(names(&set.changed), vec!["zażółć.ics"]);
}

#[test]
fn endless_sync_collection_fails() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", FakeCalendar::named("Praca", "", &[]));
    let url = Url::new(&server.calendar_url("praca"));
    let calendar = format!("{}praca/", server.home_path());
    let rounds = Rc::new(Cell::new(0));
    let rounds2 = Rc::clone(&rounds);
    server.set_hook(move |request: &TransportRequest, _| {
        if request.method != "REPORT" {
            return None;
        }
        rounds2.set(rounds2.get() + 1);
        let body = format!(
            "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\">\
             <d:response><d:href>{calendar}</d:href>\
             <d:status>HTTP/1.1 507 Insufficient Storage</d:status></d:response>\
             <d:sync-token>http://dav.example.pl/sync/r{}</d:sync-token></d:multistatus>",
            rounds2.get()
        );
        Some(TransportResponse::with_status(207, body.as_bytes()))
    });
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(transport, &url, "jan", &server.options().password);
    let set = run_changes(&loop_, &client, &url, "http://dav.example.pl/sync/0");
    assert!(set.error.is_error());
    assert!(set.sync_token.is_empty());
    assert!(set.changed.is_empty() && set.removed.is_empty());
    assert_eq!(rounds.get(), 50);
}

#[test]
fn multiget_fallback() {
    let loop_ = Loop::new();
    let o = FakeOptions {
        multiget: false,
        ..FakeOptions::default()
    };
    let server = FakeCalDav::new(loop_.clone(), o);
    server.add_calendar("praca", FakeCalendar::named("Praca", "", &[]));
    server.put_member("praca", "a.ics", &todo("a", "Pierwsze"));
    server.put_member("praca", "b.ics", &todo("b", "Drugie"));
    let url = Url::new(&server.calendar_url("praca"));
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(transport, &url, "jan", &server.options().password);
    let all = run_changes(&loop_, &client, &url, "");
    server.clear_log();
    let parent = all.changed[0]
        .path
        .rsplit_once('/')
        .map_or("", |(dir, _)| dir);
    let gone = format!("{parent}/zniknął.ics");
    let (data, err) = run_fetch(
        &loop_,
        &client,
        &url,
        &[
            all.changed[0].path.clone(),
            all.changed[1].path.clone(),
            gone,
        ],
    );
    assert!(!err.is_error(), "{}", err.message);
    assert_eq!(names(&data), vec!["a.ics", "b.ics"]);
    assert_eq!(server.count("GET"), 3);
}

// RFC 4791 free-busy-query and RFC 6638 schedule-outbox.
#[test]
fn free_busy() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", FakeCalendar::named("Praca", "", &[]));
    let status = Rc::new(Cell::new(200));
    let status2 = Rc::clone(&status);
    server.set_hook(move |request, _| {
        if request.method != "REPORT"
            || !String::from_utf8_lossy(&request.body).contains("free-busy-query")
        {
            return None;
        }
        let s = status2.get();
        let body: &[u8] = if s == 200 {
            b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VFREEBUSY\r\n\
              FREEBUSY;FBTYPE=BUSY:20261130T080000Z/PT1H,20261130T120000Z/20261130T130000Z\r\n\
              END:VFREEBUSY\r\nEND:VCALENDAR\r\n"
        } else {
            b""
        };
        Some(TransportResponse::with_status(s, body))
    });
    let url = Url::new(&server.calendar_url("praca"));
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(
        Rc::clone(&transport),
        &url,
        "jan",
        &server.options().password,
    );
    let from = utc(2026, 11, 30, 0, 0);
    let to = utc(2026, 12, 1, 0, 0);
    let ask = || -> (Vec<BusyPeriod>, WebDavError) {
        let out = Rc::new(RefCell::new(None));
        let out2 = Rc::clone(&out);
        client.free_busy(&url, from, to, move |p, e| {
            *out2.borrow_mut() = Some((p, e));
        });
        loop_.drain();
        out.borrow_mut().take().expect("free_busy answered")
    };
    let (periods, err) = ask();
    assert!(!err.is_error(), "{}", err.message);
    assert_eq!(periods.len(), 2);
    assert_eq!(periods[1].start, utc(2026, 11, 30, 12, 0));
    let sent = server.requests().last().unwrap().clone();
    assert_eq!(sent.method, "REPORT");
    assert_eq!(sent.depth, "1");

    // The attendees' through the account's outbox (RFC 6638): a POST of a VFREEBUSY request.
    let posted = Rc::new(RefCell::new(Vec::<u8>::new()));
    let posted2 = Rc::clone(&posted);
    server.set_hook(move |request, path| {
        if request.method != "POST" || !path.contains("/outbox/") {
            return None;
        }
        *posted2.borrow_mut() = request.body.clone();
        Some(TransportResponse::with_status(
            200,
            b"<C:schedule-response xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\
              <C:response><C:recipient><D:href>mailto:ala@example.pl</D:href></C:recipient>\
              <C:request-status>2.0</C:request-status><C:calendar-data>BEGIN:VCALENDAR\r\n\
              BEGIN:VFREEBUSY\r\nFREEBUSY:20261130T090000Z/PT1H\r\nEND:VFREEBUSY\r\n\
              END:VCALENDAR\r\n</C:calendar-data></C:response></C:schedule-response>",
        ))
    });
    let account = CalDavClient::new(
        transport,
        &Url::new(&server.options().origin),
        "jan",
        &server.options().password,
    );
    let found = run_discover(&loop_, &account);
    assert_eq!(found.outbox_url, server.url("/dav/outbox/jan/"));
    {
        let other = FakeCalDav::new(
            loop_.clone(),
            FakeOptions {
                outbox: false,
                ..FakeOptions::default()
            },
        );
        let bare = CalDavClient::new(
            other.clone(),
            &Url::new(&other.options().origin),
            "jan",
            &other.options().password,
        );
        assert_eq!(run_discover(&loop_, &bare).outbox_url, "");
    }
    type AttendeeAnswer = (Vec<AttendeeBusy>, WebDavError);
    let theirs: Rc<RefCell<Option<AttendeeAnswer>>> = Rc::new(RefCell::new(None));
    let theirs2 = Rc::clone(&theirs);
    client.attendees_busy(
        &Url::new(&found.outbox_url),
        "jan@example.pl",
        &["ala@example.pl".to_owned()],
        (from, to),
        from,
        move |b, e| {
            *theirs2.borrow_mut() = Some((b, e));
        },
    );
    loop_.drain();
    let (theirs, err) = theirs.borrow_mut().take().expect("attendees_busy answered");
    assert!(!err.is_error(), "{}", err.message);
    assert_eq!(theirs.len(), 1);
    assert_eq!(theirs[0].periods.len(), 1);
    assert!(String::from_utf8_lossy(&posted.borrow()).contains("ATTENDEE:mailto:ala@example.pl"));
    let post = server.requests().last().unwrap().clone();
    assert_eq!(post.method, "POST");

    let status3 = Rc::clone(&status);
    server.set_hook(move |request, _| {
        if request.method != "REPORT"
            || !String::from_utf8_lossy(&request.body).contains("free-busy-query")
        {
            return None;
        }
        Some(TransportResponse::with_status(status3.get(), b""))
    });
    assert!(
        String::from_utf8_lossy(&sent.body)
            .contains("start=\"20261130T000000Z\" end=\"20261201T000000Z\"")
    );
    for refused in [403, 501] {
        status.set(refused);
        let (p, e) = ask();
        assert!(e.is_error());
        assert!(p.is_empty());
    }
}

#[test]
fn conditional_writes() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", FakeCalendar::named("Praca", "", &[]));
    let url = Url::new(&server.calendar_url("praca"));
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(transport, &url, "jan", &server.options().password);
    let path = format!("{}praca/nowe zadanie.ics", server.home_path());

    // A new member: If-None-Match.
    let created = run_put(&loop_, &client, &path, &todo("n", "Nowe"), "");
    assert!(!created.error.is_error(), "{}", created.error.message);
    assert!(!created.etag.is_empty());
    assert_eq!(server.requests().last().unwrap().if_none_match, "*");

    // Once more as new: it exists.
    assert!(
        run_put(&loop_, &client, &path, &todo("n", "Nowe"), "")
            .error
            .is(WebDavErrorCode::Precondition)
    );

    // An update with the right ETag, then with a stale one.
    let updated = run_put(
        &loop_,
        &client,
        &path,
        &todo("n", "Zmienione"),
        &created.etag,
    );
    assert!(!updated.error.is_error(), "{}", updated.error.message);
    assert_eq!(
        server.requests().last().unwrap().if_match,
        format!("\"{}\"", created.etag)
    );
    assert!(
        run_put(&loop_, &client, &path, &todo("n", "Stare"), &created.etag)
            .error
            .is(WebDavErrorCode::Precondition)
    );
    assert_eq!(
        server.member("praca", "nowe zadanie.ics").unwrap().data,
        todo("n", "Zmienione")
    );

    // Delete with a stale ETag: refused; with the right one: gone; again: fine.
    assert!(run_remove(&loop_, &client, &path, &created.etag).is(WebDavErrorCode::Precondition));
    assert!(!run_remove(&loop_, &client, &path, &updated.etag).is_error());
    assert!(!run_remove(&loop_, &client, &path, &updated.etag).is_error());

    // A read-only calendar refuses writes.
    let mut ro = FakeCalendar::named("Święta", "", &[]);
    ro.read_only = true;
    server.add_calendar("swieta", ro);
    assert!(
        run_put(
            &loop_,
            &client,
            &format!("{}swieta/x.ics", server.home_path()),
            &todo("x", "X"),
            "",
        )
        .error
        .is(WebDavErrorCode::Forbidden)
    );

    // Without an ETag on PUT answers: empty (the caller fetches it later).
    server.set_options(|o| o.put_etag = false);
    let no_tag = run_put(
        &loop_,
        &client,
        &format!("{}praca/y.ics", server.home_path()),
        &todo("y", "Y"),
        "",
    );
    assert!(!no_tag.error.is_error(), "{}", no_tag.error.message);
    assert!(no_tag.etag.is_empty());
}

#[test]
fn malformed_answers() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", FakeCalendar::named("Praca", "", &[]));
    let url = Url::new(&server.calendar_url("praca"));
    let transport: Rc<dyn HttpTransport> = server.clone();
    let client = CalDavClient::new(transport, &url, "jan", &server.options().password);
    let answers: [&[u8]; 5] = [
        b"<html><body>Zaloguj si\xc4\x99</body></html>",
        b"<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>/dav/",
        b"<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\"><d:response></d:response></d:wrong>",
        b"",
        b"\x00\x01\x02 to nie XML",
    ];
    for body in answers {
        let body = body.to_vec();
        server.set_hook(move |_, _| Some(TransportResponse::with_status(207, &body)));
        let c = run_changes(&loop_, &client, &url, "");
        assert!(c.error.is_error());
        assert!(c.error.is(WebDavErrorCode::Parse) || c.changed.is_empty());
    }
    // A server error is an error.
    server.set_hook(|_, _| Some(TransportResponse::with_status(503, b"")));
    assert!(
        run_changes(&loop_, &client, &url, "")
            .error
            .is(WebDavErrorCode::Server)
    );
}

#[test]
fn credentials_stay_on_the_site() {
    let rows = [
        (
            "same",
            "https://dav.example.pl/dav/",
            "https://dav.example.pl/x",
            true,
        ),
        (
            "same, default port",
            "https://dav.example.pl/",
            "https://dav.example.pl:443/x",
            true,
        ),
        (
            "other port",
            "https://dav.example.pl/",
            "https://dav.example.pl:8443/x",
            false,
        ),
        (
            "icloud partition",
            "https://caldav.icloud.com/",
            "https://p42-caldav.icloud.com/1/calendars/",
            true,
        ),
        (
            "other site",
            "https://caldav.icloud.com/",
            "https://icloud.com.evil.example/",
            false,
        ),
        (
            "country domain",
            "https://dav.firma.com.pl/",
            "https://kalendarz.firma.com.pl/",
            true,
        ),
        (
            "not the whole public suffix",
            "https://dav.firma.com.pl/",
            "https://inna.com.pl/",
            false,
        ),
        (
            "http elsewhere",
            "http://dav.example.pl/",
            "http://inny.example.pl/",
            false,
        ),
        (
            "down to http",
            "https://dav.example.pl/",
            "http://dav.example.pl/",
            false,
        ),
    ];
    for (label, server, target, allowed) in rows {
        assert_eq!(
            may_carry_credentials(&Url::new(server), &Url::new(target)),
            allowed,
            "{label}"
        );
    }
}

#[test]
fn davxml_edges_and_urls() {
    let err_xml =
        b"<?xml version=\"1.0\"?><d:error xmlns:d=\"DAV:\"><d:valid-sync-token/></d:error>";
    assert_eq!(parse_error_conditions(err_xml), vec!["valid-sync-token"]);
    let ms = parse_multistatus(err_xml, 10);
    assert!(!ms.ok());
    assert_eq!(ms.error_conditions, vec!["valid-sync-token"]);

    let two = b"<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\">\
                <d:response><d:href>/a</d:href><d:propstat><d:prop><d:displayname>A</d:displayname></d:prop>\
                <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>\
                <d:response><d:href>/b</d:href></d:response></d:multistatus>";
    assert!(!parse_multistatus(two, 1).ok());
    let ok = parse_multistatus(two, 2);
    assert!(ok.ok());
    assert_eq!(ok.responses.len(), 2);
    assert_eq!(ok.responses[0].text(NS_DAV, "displayname"), "A");

    let patch = String::from_utf8(proppatch_calendar("Praca & dom", "#1e88e5")).unwrap();
    assert!(patch.contains("<d:displayname>Praca &amp; dom</d:displayname>"));
    assert!(patch.contains("<a:calendar-color>#1e88e5</a:calendar-color>"));

    assert_eq!(normalize_etag("W/\"abc\""), "abc");
    assert_eq!(normalize_etag(" \"&quot;x&quot;\" "), "\"x\"");

    let base = Url::new("https://dav.example.pl/dav/calendars/jan/");
    assert_eq!(
        resolve(&base, "../other/").to_encoded(),
        "https://dav.example.pl/dav/calendars/other/"
    );
    assert_eq!(
        resolve(&base, "/.well-known/caldav").to_encoded(),
        "https://dav.example.pl/.well-known/caldav"
    );
    assert_eq!(
        resolve(&base, "//p42-caldav.icloud.com/1/").to_encoded(),
        "https://p42-caldav.icloud.com/1/"
    );

    // Same-site redirect refused by the underlying transport is followed by hand.
    let loop_ = Loop::new();
    let seen = Rc::new(RefCell::new(Vec::<String>::new()));
    let seen2 = Rc::clone(&seen);
    struct RedirectTransport {
        loop_: Loop,
        seen: Rc<RefCell<Vec<String>>>,
    }
    impl HttpTransport for RedirectTransport {
        fn send(
            &self,
            request: TransportRequest,
            done: brulion_sync::remote::Callback<TransportResponse>,
        ) {
            self.seen.borrow_mut().push(request.url.clone());
            let resp = if request.url.contains("://caldav.icloud.com/") {
                TransportResponse {
                    network_error:
                        "Refused to follow a redirect to https://p42-caldav.icloud.com/cal/"
                            .to_owned(),
                    ..TransportResponse::default()
                }
            } else {
                TransportResponse::with_status(
                    207,
                    b"<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\" xmlns:cs=\"http://calendarserver.org/ns/\">\
                      <d:response><d:href>/cal/</d:href><d:propstat><d:prop><cs:getctag>c1</cs:getctag>\
                      <d:sync-token>t1</d:sync-token></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>\
                      </d:multistatus>",
                )
            };
            self.loop_.post(move || done(resp));
        }
    }
    let t: Rc<dyn HttpTransport> = Rc::new(RedirectTransport {
        loop_: loop_.clone(),
        seen: seen2,
    });
    let client = CalDavClient::new(t, &Url::new("https://caldav.icloud.com/"), "jan", "sekret");
    let state_out = Rc::new(RefCell::new(None));
    let state_out2 = Rc::clone(&state_out);
    client.calendar_state(
        &Url::new("https://caldav.icloud.com/cal/"),
        move |info, err| {
            *state_out2.borrow_mut() = Some((info, err));
        },
    );
    loop_.drain();
    let (info, err) = state_out.borrow_mut().take().unwrap();
    assert!(!err.is_error(), "{}", err.message);
    assert_eq!(info.ctag, "c1");
    assert_eq!(info.sync_token, "t1");
    assert_eq!(seen.borrow().len(), 2);
    assert_eq!(client.request_count(), 2);
}

proptest! {
    /// Any bytes fed to `parse_multistatus` never panic and obey the response limit.
    #[test]
    fn parse_multistatus_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        let ms = parse_multistatus(&bytes, 16);
        prop_assert!(ms.responses.len() <= 16);
    }

    /// A valid https URL may always carry credentials to itself.
    #[test]
    fn credentials_allowed_to_same_host(
        label in "[a-z][a-z0-9]{0,8}",
        path in "/[a-z0-9/]{0,20}",
    ) {
        let a = Url::new(&format!("https://{label}.example.pl/dav/"));
        let b = Url::new(&format!("https://{label}.example.pl{path}"));
        prop_assert!(may_carry_credentials(&a, &b));
    }
}
