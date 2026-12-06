//! `tst_mstodo_auth.cpp`: the device-code sign-in against the fake Microsoft: the requests (form
//! bodies, endpoints of the authority), polling with authorization_pending and slow_down, every
//! way it ends (declined, expired, AADSTS answers explained, a lost connection), cancel, input
//! validation — and that the token never shows up in a message.

mod common;

use brulion_mstodo::{
    DeviceCodeLogin, LoginEvent, NOTES_SCOPE, describe_auth_error, normalized_authority,
    normalized_client_id, validate_authority, validate_client_id,
};
use brulion_qurl::Url;
use common::*;

/// (error, description, codes, scope, code, a part of the message)
type ErrorRow = (
    &'static str,
    &'static str,
    Vec<i32>,
    &'static str,
    &'static str,
    &'static str,
);

fn new_login(clock: &std::sync::Arc<brulion_host::testing::FixedClock>) -> DeviceCodeLogin {
    let mut login = DeviceCodeLogin::new(clock.clone());
    login.set_time_unit_ms(1);
    login
}

fn failed(events: &[LoginEvent]) -> Option<(&str, &str)> {
    events.iter().find_map(|e| match e {
        LoginEvent::Failed { code, message } => Some((code.as_str(), message.as_str())),
        _ => None,
    })
}

fn signed_in(events: &[LoginEvent]) -> Option<&str> {
    events.iter().find_map(|e| match e {
        LoginEvent::SignedIn { access_token } => Some(access_token.as_str()),
        _ => None,
    })
}

fn code_ready(events: &[LoginEvent]) -> Vec<&LoginEvent> {
    events
        .iter()
        .filter(|e| matches!(e, LoginEvent::CodeReady { .. }))
        .collect()
}

fn header<'a>(request: &'a brulion_host::HttpRequest, name: &str) -> &'a str {
    request
        .headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map_or("", |h| h.value.as_str())
}

#[test]
fn sign_in() {
    let ms = FakeMicrosoft::new();
    let http = ms.http();
    let clock = clock();
    let mut login = new_login(&clock);
    login.start(" {3F2504E0-4F89-41D3-9A0C-0305E82C3301} ", "Consumers");
    assert!(login.active());
    let events = drive_login(&mut login, &http, &clock);
    assert_eq!(failed(&events), None);
    assert_eq!(
        events,
        vec![
            LoginEvent::CodeReady {
                user_code: "F7GH2K9QX".to_owned(),
                verification_uri: "https://microsoft.com/devicelogin".to_owned(),
                expires_in_seconds: 900,
            },
            LoginEvent::SignedIn {
                access_token: ms.access_token()
            },
        ]
    );
    assert!(!login.active());
    assert_eq!(ms.polls(), 3); // pending, pending, the token

    let sent = http.sent();
    assert_eq!(sent.len(), 4);
    let first = &sent[0];
    assert_eq!(first.method, "POST");
    assert_eq!(
        first.url,
        "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode"
    );
    assert_eq!(
        first.body,
        b"client_id=3f2504e0-4f89-41d3-9a0c-0305e82c3301&scope=Tasks.Read"
    );
    assert_eq!(
        header(first, "Content-Type"),
        "application/x-www-form-urlencoded"
    );
    assert!(first.timeout_ms > 0);
    let poll = sent.last().unwrap();
    assert_eq!(
        poll.url,
        "https://login.microsoftonline.com/consumers/oauth2/v2.0/token"
    );
    assert_eq!(
        poll.body,
        b"grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code&client_id=\
          3f2504e0-4f89-41d3-9a0c-0305e82c3301&device_code=fake-device-code"
    );
    // No refresh token is asked for (no offline_access) and nothing else is contacted.
    for r in &sent {
        assert_eq!(Url::new(&r.url).host(), "login.microsoftonline.com");
        assert!(!String::from_utf8_lossy(&r.body).contains("offline_access"));
    }
}

#[test]
fn the_polls_wait_for_their_interval() {
    let ms = FakeMicrosoft::new();
    let http = ms.http();
    let clock = clock();
    let mut login = DeviceCodeLogin::new(clock.clone()); // (a second is a second)
    login.start(&ms.client_id(), "");
    login.pump(&http);
    http.run_pending();
    login.pump(&http);
    assert_eq!(login.take_events().len(), 1);
    let timer = login.take_timer().expect("a timer");
    assert_eq!(timer.after_ms, 5000);
    assert!(login.take_timer().is_none(), "once");
    // A timer that is not the sign-in's counts for nothing; so does the same one twice.
    login.timer_fired(timer.ticket + 100);
    login.pump(&http);
    assert_eq!(http.sent().len(), 1);
    login.timer_fired(timer.ticket);
    login.pump(&http);
    assert_eq!(http.sent().len(), 2);
    login.timer_fired(timer.ticket);
    login.pump(&http);
    assert_eq!(http.sent().len(), 2);
    // (A poll goes out at most once per timer, and one at a time.)
    assert!(login.take_timer().is_none());
}

#[test]
fn authorities() {
    let rows = [
        ("default", "", "/consumers/oauth2/v2.0/devicecode"),
        (
            "organizations",
            "organizations",
            "/organizations/oauth2/v2.0/devicecode",
        ),
        (
            "tenant id",
            "72F988BF-86F1-41AF-91AB-2D7CD011DB47",
            "/72f988bf-86f1-41af-91ab-2d7cd011db47/oauth2/v2.0/devicecode",
        ),
        (
            "tenant domain",
            "kowalscy.onmicrosoft.com",
            "/kowalscy.onmicrosoft.com/oauth2/v2.0/devicecode",
        ),
    ];
    for (name, authority, path) in rows {
        let ms = FakeMicrosoft::new();
        let http = ms.http();
        let clock = clock();
        let mut login = new_login(&clock);
        login.start(&ms.client_id(), authority);
        let mut events = Vec::new();
        step_login(&mut login, &http, &clock, &mut events);
        step_login(&mut login, &http, &clock, &mut events);
        assert_eq!(code_ready(&events).len(), 1, "{name}");
        let url = &http.sent()[0].url;
        assert_eq!(
            url.strip_prefix("https://login.microsoftonline.com"),
            Some(path),
            "{name}"
        );
        login.cancel();
    }
}

#[test]
fn slow_down() {
    let ms = FakeMicrosoft::new();
    ms.with(|m| {
        m.poll_script = [
            "authorization_pending",
            "slow_down",
            "authorization_pending",
            "slow_down",
        ]
        .map(str::to_owned)
        .into();
    });
    let http = ms.http();
    let clock = clock();
    let mut login = new_login(&clock);
    login.start(&ms.client_id(), "consumers");
    assert_eq!(login.interval_seconds(), 5);
    let events = drive_login(&mut login, &http, &clock);
    assert!(signed_in(&events).is_some());
    assert_eq!(login.interval_seconds(), 15); // +5 s per slow_down
    assert_eq!(ms.polls(), 5);
}

#[test]
fn failures() {
    let rows: Vec<(&str, Vec<&str>, &str, &str)> = vec![
        (
            "declined",
            vec!["authorization_pending", "authorization_declined"],
            "declined",
            "declined",
        ),
        ("expired", vec!["expired_token"], "expired", "expired"),
        (
            "bad code",
            vec!["bad_verification_code"],
            "bad-code",
            "code",
        ),
        (
            "public client flows off",
            vec!["AADSTS7000218"],
            "public-client-disabled",
            "Allow public client flows",
        ),
        (
            "wrong account type",
            vec!["AADSTS50059"],
            "wrong-account-type",
            "consumers",
        ),
        (
            "wrong audience",
            vec!["AADSTS9002331"],
            "wrong-account-type",
            "AADSTS9002331",
        ),
        ("consent", vec!["AADSTS65001"], "consent", "Tasks.Read"),
        (
            "unknown answer",
            vec!["invalid_grant"],
            "server",
            "AADSTS70016",
        ),
        (
            "connection lost",
            vec!["network", "network", "network", "network"],
            "network",
            "internet",
        ),
    ];
    for (name, script, code, message_part) in rows {
        let ms = FakeMicrosoft::new();
        ms.with(|m| m.poll_script = script.iter().map(|s| (*s).to_owned()).collect());
        let http = ms.http();
        let clock = clock();
        let mut login = new_login(&clock);
        login.start(&ms.client_id(), "consumers");
        let events = drive_login(&mut login, &http, &clock);
        let (got_code, message) = failed(&events).unwrap_or_else(|| panic!("{name}: no failure"));
        assert_eq!(got_code, code, "{name}");
        assert!(message.contains(message_part), "{name}: {message}");
        assert!(!message.contains(&ms.access_token()), "{name}");
        assert!(!message.contains("fake-device-code"), "{name}");
        assert_eq!(signed_in(&events), None, "{name}");
        assert!(!login.active(), "{name}");
        // Nothing more is sent after the end.
        let sent = http.sent().len();
        let more = drive_login(&mut login, &http, &clock);
        assert!(more.is_empty(), "{name}");
        assert_eq!(http.sent().len(), sent, "{name}");
    }
}

#[test]
fn network_hiccup() {
    // One dropped connection while the user signs in on the phone is no reason to give up.
    let ms = FakeMicrosoft::new();
    ms.with(|m| {
        m.poll_script = ["network", "authorization_pending", "network"]
            .map(str::to_owned)
            .into();
    });
    let http = ms.http();
    let clock = clock();
    let mut login = new_login(&clock);
    login.start(&ms.client_id(), "");
    let events = drive_login(&mut login, &http, &clock);
    assert!(signed_in(&events).is_some());
}

#[test]
fn unknown_client() {
    let ms = FakeMicrosoft::new();
    ms.with(|m| m.client_id = "00000000-0000-0000-0000-000000000001".to_owned());
    let http = ms.http();
    let clock = clock();
    let mut login = new_login(&clock);
    login.start("3f2504e0-4f89-41d3-9a0c-0305e82c3301", "");
    let events = drive_login(&mut login, &http, &clock);
    let (code, message) = failed(&events).expect("a failure");
    assert_eq!(code, "unknown-client");
    assert!(message.contains("AADSTS700016"), "{message}");
    // Microsoft's trace id and time stamp are not shown.
    assert!(!message.contains("Trace ID"));
    assert!(code_ready(&events).is_empty());
}

#[test]
fn device_code_refused() {
    let ms = FakeMicrosoft::new();
    ms.with(|m| {
        m.device_code_error = Some(obj(vec![
            ("error", s("invalid_request")),
            (
                "error_description",
                s("AADSTS9002331: Application is configured for use by Microsoft Account users only.\r\nTrace ID: 2"),
            ),
            ("error_codes", brulion_qtjson::Value::Array(vec![n(9002331)])),
        ]));
    });
    let http = ms.http();
    let clock = clock();
    let mut login = new_login(&clock);
    login.start(&ms.client_id(), "organizations");
    let events = drive_login(&mut login, &http, &clock);
    assert_eq!(failed(&events).unwrap().0, "wrong-account-type");
}

#[test]
fn expires_while_waiting() {
    let ms = FakeMicrosoft::new();
    ms.with(|m| {
        m.expires_in = 60; // 60 ms with a 1 ms "second"
        m.interval = 1;
        m.poll_script = vec!["authorization_pending".to_owned(); 1000].into();
    });
    let http = ms.http();
    let clock = clock();
    let mut login = new_login(&clock);
    login.start(&ms.client_id(), "");
    let events = drive_login(&mut login, &http, &clock);
    assert_eq!(failed(&events).unwrap().0, "expired");
    assert!(ms.polls() < 1000);
    assert!(ms.polls() >= 50, "{}", ms.polls());
}

#[test]
fn cancel() {
    let ms = FakeMicrosoft::new();
    ms.with(|m| m.poll_script = vec!["authorization_pending".to_owned(); 50].into());
    let http = ms.http();
    let clock = clock();
    let mut login = new_login(&clock);
    login.start(&ms.client_id(), "");
    let mut events = Vec::new();
    for _ in 0..8 {
        assert!(step_login(&mut login, &http, &clock, &mut events));
    }
    assert_eq!(code_ready(&events).len(), 1);
    login.cancel();
    assert!(!login.active());
    let sent = http.sent().len();
    events.extend(drive_login(&mut login, &http, &clock));
    assert_eq!(http.sent().len(), sent);
    assert_eq!(signed_in(&events), None);
    assert_eq!(failed(&events), None);
}

#[test]
fn cancel_while_waiting_for_the_code() {
    let ms = FakeMicrosoft::new();
    let http = ms.http();
    let clock = clock();
    let mut login = new_login(&clock);
    login.start(&ms.client_id(), "");
    login.pump(&http); // (the request goes out)
    login.cancel(); // the answer arrives later and is ignored
    assert_eq!(http.run_pending(), 1);
    login.pump(&http);
    assert!(login.take_events().is_empty());
    assert!(login.take_timer().is_none());
    assert_eq!(http.sent().len(), 1);
}

#[test]
fn a_new_sign_in_forgets_the_old_one() {
    let ms = FakeMicrosoft::new();
    let http = ms.http();
    let clock = clock();
    let mut login = new_login(&clock);
    login.start(&ms.client_id(), "");
    login.pump(&http);
    // Started again before the first answer: that answer is of the first, and counts for nothing.
    login.start(&ms.client_id(), "organizations");
    login.pump(&http);
    assert_eq!(http.run_pending(), 2);
    login.pump(&http);
    let events = login.take_events();
    assert_eq!(code_ready(&events).len(), 1);
    assert!(http.sent()[1].url.contains("/organizations/"));
}

#[test]
fn validation() {
    let id = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
    // (name, client id, authority, the error's code: "" = valid)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        ("valid", id, "consumers", ""),
        (
            "upper case with braces",
            "{3F2504E0-4F89-41D3-9A0C-0305E82C3301}",
            "common",
            "",
        ),
        ("empty id", "", "consumers", "invalid-client-id"),
        ("spaces", "   ", "consumers", "invalid-client-id"),
        (
            "too short",
            "3f2504e0-4f89-41d3-9a0c",
            "consumers",
            "invalid-client-id",
        ),
        (
            "not hex",
            "3f2504e0-4f89-41d3-9a0c-0305e82c330ż",
            "consumers",
            "invalid-client-id",
        ),
        (
            "secret instead of id",
            "abc8Q~xyz.secret-value",
            "consumers",
            "invalid-client-id",
        ),
        ("empty authority", id, "", ""),
        ("tenant domain", id, "firma.pl", ""),
        ("path in authority", id, "../common", "invalid-authority"),
        (
            "url as authority",
            id,
            "https://login.microsoftonline.com/consumers",
            "invalid-authority",
        ),
        ("spaces in authority", id, "moja firma", "invalid-authority"),
        ("polish letters", id, "źródło.pl", "invalid-authority"),
    ];
    for (name, client_id, authority, error) in rows {
        assert_eq!(
            validate_client_id(client_id).is_empty(),
            error != "invalid-client-id",
            "{name}"
        );
        assert_eq!(
            validate_authority(authority).is_empty(),
            error != "invalid-authority",
            "{name}"
        );
        let ms = FakeMicrosoft::new();
        let http = ms.http();
        let clock = clock();
        let mut login = new_login(&clock);
        login.start(client_id, authority);
        let events = login.take_events();
        if error.is_empty() {
            assert!(events.is_empty(), "{name}");
            login.pump(&http);
            assert_eq!(http.sent().len(), 1, "{name}");
            login.cancel();
        } else {
            // At once, nothing sent.
            assert_eq!(events.len(), 1, "{name}");
            let (code, message) = failed(&events).expect("a failure");
            assert_eq!(code, error, "{name}");
            assert!(!message.is_empty(), "{name}");
            login.pump(&http);
            assert_eq!(http.sent().len(), 0, "{name}");
            assert!(!login.active(), "{name}");
        }
    }
}

#[test]
fn domains_and_ids_in_detail() {
    let longest = format!("{}.pl", "a".repeat(63));
    for authority in [
        "a.pl",
        "a-b.c-d.example",
        "contoso.onmicrosoft.com",
        "x1.y2.zz",
        longest.as_str(),
    ] {
        assert!(validate_authority(authority).is_empty(), "{authority}");
    }
    let too_long = format!("{}.pl", "a".repeat(64));
    let too_many = format!("{}pl", "a.".repeat(130));
    for authority in [
        "a",
        "pl",
        ".pl",
        "a..pl",
        "-a.pl",
        "a-.pl",
        "a.p",
        "a.p1",
        "a.PL1",
        "a_b.pl",
        too_long.as_str(),
        too_many.as_str(),
        "a.pl/",
        "a.pl:80",
        "user@a.pl",
    ] {
        assert!(!validate_authority(authority).is_empty(), "{authority}");
    }
    assert!(validate_client_id("{ 3f2504e0-4f89-41d3-9a0c-0305e82c3301 }").is_empty());
    for id in [
        "3f2504e0-4f89-41d3-9a0c-0305e82c33011",
        "3f2504e04f89-41d3-9a0c-0305e82c3301",
        "3f2504e0-4f89-41d3-9a0c-0305e82c330g",
        "{3f2504e0-4f89-41d3-9a0c-0305e82c3301",
        "{{3f2504e0-4f89-41d3-9a0c-0305e82c3301}}",
    ] {
        assert!(!validate_client_id(id).is_empty(), "{id}");
    }
    assert_eq!(
        normalized_client_id(" {3F2504E0-4F89-41D3-9A0C-0305E82C3301} "),
        id_lower()
    );
    assert_eq!(normalized_client_id("{}"), "");
    assert_eq!(normalized_client_id("{"), "{");
    assert_eq!(
        normalized_authority("  Contoso.ONMICROSOFT.com "),
        "contoso.onmicrosoft.com"
    );
    assert_eq!(normalized_authority(" "), "consumers");
}

fn id_lower() -> &'static str {
    "3f2504e0-4f89-41d3-9a0c-0305e82c3301"
}

#[test]
fn verification_address() {
    // Only Microsoft's own addresses are shown to the user.
    let rows = [
        (
            "https://microsoft.com/devicelogin",
            "https://microsoft.com/devicelogin",
        ),
        (
            "https://www.microsoft.com/link",
            "https://www.microsoft.com/link",
        ),
        (
            "https://login.live.com/oauth20_remoteconnect.srf",
            "https://login.live.com/oauth20_remoteconnect.srf",
        ),
        (
            "https://login.microsoftonline.com/device",
            "https://login.microsoftonline.com/device",
        ),
        (
            " https://microsoft.com/devicelogin ",
            "https://microsoft.com/devicelogin",
        ),
        (
            "http://microsoft.com/devicelogin",
            "https://microsoft.com/devicelogin",
        ),
        (
            "https://evil.example.com/devicelogin",
            "https://microsoft.com/devicelogin",
        ),
        (
            "https://microsoft.com.evil.example/x",
            "https://microsoft.com/devicelogin",
        ),
        (
            "https://notmicrosoft.com/x",
            "https://microsoft.com/devicelogin",
        ),
        (
            "https://user:pass@microsoft.com/x",
            "https://microsoft.com/devicelogin",
        ),
        (
            "https://user@microsoft.com/x",
            "https://microsoft.com/devicelogin",
        ),
        ("javascript:alert(1)", "https://microsoft.com/devicelogin"),
        ("", "https://microsoft.com/devicelogin"),
        (
            "microsoft.com/devicelogin",
            "https://microsoft.com/devicelogin",
        ),
    ];
    for (given, shown) in rows {
        let ms = FakeMicrosoft::new();
        ms.with(|m| m.verification_uri = given.to_owned());
        let http = ms.http();
        let clock = clock();
        let mut login = new_login(&clock);
        login.start(&ms.client_id(), "");
        let events = drive_login(&mut login, &http, &clock);
        match events.first() {
            Some(LoginEvent::CodeReady {
                verification_uri, ..
            }) => {
                assert_eq!(verification_uri, shown, "{given:?}");
            }
            other => panic!("{given:?}: {other:?}"),
        }
        login.cancel();
    }
}

#[test]
fn the_server_s_numbers_are_kept_within_bounds() {
    for (given_expires, given_interval, expires, interval_ms) in
        [(5, 0, 60, 1), (99_999, 1000, 3600, 60), (900, 5, 900, 5)]
    {
        let ms = FakeMicrosoft::new();
        ms.with(|m| {
            m.expires_in = given_expires;
            m.interval = given_interval;
        });
        let http = ms.http();
        let clock = clock();
        let mut login = DeviceCodeLogin::new(clock.clone());
        login.start(&ms.client_id(), "");
        let mut events = Vec::new();
        step_login_without_timer(&mut login, &http, &mut events);
        match events.first() {
            Some(LoginEvent::CodeReady {
                expires_in_seconds, ..
            }) => {
                assert_eq!(*expires_in_seconds, expires);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(login.interval_seconds(), interval_ms);
        assert_eq!(
            login.take_timer().unwrap().after_ms,
            i64::from(interval_ms) * 1000
        );
    }
}

/// The code's answer taken, the timer left standing.
fn step_login_without_timer(
    login: &mut DeviceCodeLogin,
    http: &brulion_host::testing::FakeHttp,
    events: &mut Vec<LoginEvent>,
) {
    login.pump(http);
    http.run_pending();
    login.pump(http);
    events.extend(login.take_events());
}

#[test]
fn the_notes_scope_is_asked_for_and_named() {
    let ms = FakeMicrosoft::new();
    ms.with(|m| {
        m.scope = "Notes.Read".to_owned();
        m.poll_script = ["AADSTS65001"].map(str::to_owned).into();
    });
    let http = ms.http();
    let clock = clock();
    let mut login = new_login(&clock);
    login.set_scope(NOTES_SCOPE);
    assert_eq!(login.scope(), "Notes.Read");
    login.start(&ms.client_id(), "");
    let events = drive_login(&mut login, &http, &clock);
    assert!(String::from_utf8_lossy(&http.sent()[0].body).contains("scope=Notes.Read"));
    let (code, message) = failed(&events).expect("a failure");
    assert_eq!(code, "consent");
    assert!(
        message.contains("notebooks") && message.contains("Notes.Read"),
        "{message}"
    );
}

#[test]
fn errors_are_explained() {
    // (error, description, codes, scope) -> code, a part of the message
    let rows: Vec<ErrorRow> = vec![
        (
            "invalid_client",
            "AADSTS7000215: bad secret",
            vec![],
            "Tasks.Read",
            "public-client-disabled",
            "(AADSTS7000215)",
        ),
        (
            "x",
            "",
            vec![90002],
            "Tasks.Read",
            "unknown-client",
            "(AADSTS90002)",
        ),
        (
            "x",
            "AADSTS50020: guest",
            vec![],
            "Tasks.Read",
            "wrong-account-type",
            "(AADSTS50020)",
        ),
        (
            "x",
            "AADSTS700054: id token",
            vec![],
            "Tasks.Read",
            "wrong-account-type",
            "(AADSTS700054)",
        ),
        (
            "consent_required",
            "",
            vec![],
            "Tasks.Read",
            "consent",
            "Tasks.Read",
        ),
        (
            "interaction_required",
            "",
            vec![],
            "Notes.Read",
            "consent",
            "Notes.Read",
        ),
        (
            "x",
            "AADSTS90094: admin",
            vec![],
            "Tasks.Read",
            "consent",
            "(AADSTS90094)",
        ),
        (
            "access_denied",
            "",
            vec![],
            "Tasks.Read",
            "declined",
            "declined",
        ),
        (
            "code_expired",
            "",
            vec![],
            "Tasks.Read",
            "expired",
            "expired",
        ),
        (
            "bad_verification_code",
            "",
            vec![],
            "Tasks.Read",
            "bad-code",
            "code",
        ),
        (
            "",
            "",
            vec![],
            "Tasks.Read",
            "server",
            "refused the sign-in.",
        ),
        (
            "boom",
            "",
            vec![],
            "Tasks.Read",
            "server",
            "refused the sign-in: boom",
        ),
        (
            "x",
            "first line\r\nTrace ID: 1",
            vec![],
            "Tasks.Read",
            "server",
            "refused the sign-in: first line",
        ),
        // The codes win over the text; a number with no digits after AADSTS is none; a number
        // that is too large is none.
        (
            "x",
            "AADSTS65001",
            vec![700016],
            "Tasks.Read",
            "unknown-client",
            "(AADSTS700016)",
        ),
        (
            "x",
            "AADSTS and AADSTS50059",
            vec![],
            "Tasks.Read",
            "wrong-account-type",
            "(AADSTS50059)",
        ),
        (
            "x",
            "AADSTS99999999999999",
            vec![],
            "Tasks.Read",
            "server",
            "AADSTS99999999999999",
        ),
    ];
    for (error, description, codes, scope, code, part) in rows {
        let e = describe_auth_error(error, description, &codes, scope);
        assert_eq!(e.code, code, "{error} {description}");
        assert!(
            e.message.contains(part),
            "{error} {description}: {}",
            e.message
        );
    }
    // A long explanation is cut, and a secret in it masked.
    let long = describe_auth_error("x", &"ą".repeat(500), &[], "Tasks.Read");
    assert_eq!(
        long.message.chars().count(),
        "Microsoft refused the sign-in: ".chars().count() + 300
    );
    let secret = "EwBwA8l6BAAUsecretToken-0987654321abcdef";
    brulion_log::add_secret(secret);
    let masked = describe_auth_error(
        "x",
        &format!("Token {secret} nie pasuje"),
        &[],
        "Tasks.Read",
    );
    brulion_log::remove_secret(secret);
    assert!(!masked.message.contains(secret), "{}", masked.message);
    assert!(masked.message.contains("***"), "{}", masked.message);
}

#[test]
fn url_user_info() {
    // (What the verification address's check uses of the URL.)
    assert!(!Url::new("https://microsoft.com/x").has_user_info());
    assert!(Url::new("https://u@microsoft.com/x").has_user_info());
    assert!(Url::new("https://u:p@microsoft.com/x").has_user_info());
    assert!(Url::new("https://:p@microsoft.com/x").has_user_info());
    assert!(!Url::new("https://@microsoft.com/x").has_user_info());
}
