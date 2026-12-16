//! Tests for `acp::trust` (`TailnetTrust`, ported from `tests/cli/tst_cli_acp_trust.cpp`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use brulion_host::Clock;
use brulion_qt::HostAddress;
use brulion_qtjson::{Value, parse};
use brulion_tailscale::{Identity, SERVE_LOGIN_HEADER};
use jiff::civil::DateTime;

use brulion_cli_serve::acp::host::{
    AcpHost, AcpHostOptions, HostAgent, HostTransportAction, PairTrustOp,
};
use brulion_cli_serve::acp::trust::{PairTrust, TailnetTrust, TailnetTrustOptions, WhoisLookup};
use brulion_cli_serve::host::MemStateFs;
use brulion_cli_serve::http::Request;

const OWNER: &str = "ala.żółć@github";
const OTHER: &str = "ola@github";

struct FakeClock {
    utc: AtomicI64,
    mono: AtomicU64,
}

impl FakeClock {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            utc: AtomicI64::new(1_795_251_600_000),
            mono: AtomicU64::new(1_000),
        })
    }
}

impl Clock for FakeClock {
    fn now_local(&self) -> DateTime {
        DateTime::constant(2026, 11, 21, 9, 0, 0, 0)
    }
    fn now_utc_ms(&self) -> i64 {
        self.utc.load(Ordering::Relaxed)
    }
    fn monotonic_ms(&self) -> u64 {
        self.mono.load(Ordering::Relaxed)
    }
}

struct FakeWhois {
    by_addr: HashMap<String, Identity>,
    by_host: HashMap<String, Identity>,
    queries: Vec<String>,
    error: Option<String>,
}

impl FakeWhois {
    fn new() -> Self {
        let mut by_host = HashMap::new();
        by_host.insert(
            "100.98.93.11".to_owned(),
            Identity {
                login: OWNER.to_owned(),
                node: "pixel-9-pro-1".to_owned(),
                tags: Vec::new(),
                ..Identity::default()
            },
        );
        by_host.insert(
            "100.98.93.12".to_owned(),
            Identity {
                login: OTHER.to_owned(),
                node: "telefon-oli".to_owned(),
                tags: Vec::new(),
                ..Identity::default()
            },
        );
        by_host.insert(
            "100.94.150.31".to_owned(),
            Identity {
                login: "tagged-devices".to_owned(),
                node: "raspberry-pi-4".to_owned(),
                tags: vec!["tag:rpi".to_owned()],
                ..Identity::default()
            },
        );
        by_host.insert(
            "fd7a:115c:a1e0::6432:5d0c".to_owned(),
            Identity {
                login: OWNER.to_owned(),
                node: "pixel-9-pro-1".to_owned(),
                tags: Vec::new(),
                ..Identity::default()
            },
        );
        Self {
            by_addr: HashMap::new(),
            by_host,
            queries: Vec::new(),
            error: None,
        }
    }
}

impl WhoisLookup for FakeWhois {
    fn whois(&mut self, peer: &HostAddress, peer_port: u16) -> Result<Option<Identity>, String> {
        let host = peer.to_string();
        let key = format!("{host}:{peer_port}");
        self.queries.push(key.clone());
        if let Some(err) = &self.error {
            return Err(err.clone());
        }
        if let Some(id) = self.by_addr.get(&key) {
            return Ok(Some(id.clone()));
        }
        Ok(self.by_host.get(&host).cloned())
    }
}

fn make_request(peer: &str, port: u16, headers: &[(&str, &str)]) -> Request {
    let mut req = Request {
        method: "POST".to_owned(),
        path: "/acp/v1/pair".to_owned(),
        peer: HostAddress::parse(peer),
        peer_port: port,
        ..Request::default()
    };
    for &(k, v) in headers {
        req.headers.add(k, v);
    }
    req
}

#[test]
fn whois_decides() {
    let mut whois = FakeWhois::new();
    let trust = TailnetTrust::new(OWNER, TailnetTrustOptions::default());
    assert_eq!(trust.allowed_logins(), &[OWNER.to_owned()]);

    let v = trust.check(&make_request("100.98.93.11", 41641, &[]), Some(&mut whois));
    assert!(v.trusted, "{}", v.why);
    assert_eq!(v.login, OWNER);
    assert_eq!(v.node, "pixel-9-pro-1");
    assert_eq!(
        whois.queries.last().map(String::as_str),
        Some("100.98.93.11:41641")
    );

    let v = trust.check(
        &make_request("fd7a:115c:a1e0::6432:5d0c", 41641, &[]),
        Some(&mut whois),
    );
    assert!(v.trusted, "{}", v.why);

    let v = trust.check(&make_request("100.98.93.12", 5000, &[]), Some(&mut whois));
    assert!(!v.trusted);
    assert!(v.why.contains(OTHER));

    let v = trust.check(&make_request("100.94.150.31", 5000, &[]), Some(&mut whois));
    assert!(!v.trusted);
    assert!(v.why.contains("tag:rpi"));

    let v = trust.check(&make_request("100.70.0.1", 5000, &[]), Some(&mut whois));
    assert!(!v.trusted);
    assert!(v.why.contains("does not know"));

    // Outside the tailnet, tailscaled is not even queried.
    let asked = whois.queries.len();
    let v = trust.check(&make_request("192.168.1.20", 5000, &[]), Some(&mut whois));
    assert!(!v.trusted);
    assert_eq!(whois.queries.len(), asked);
}

#[test]
fn more_users_excludes_tagged_devices_and_dedups() {
    let mut whois = FakeWhois::new();
    let trust = TailnetTrust::new(
        OWNER,
        TailnetTrustOptions {
            users: vec![
                " OLA@github ".to_owned(),
                "tagged-devices".to_owned(),
                OWNER.to_owned(),
            ],
            ..TailnetTrustOptions::default()
        },
    );
    assert_eq!(
        trust.allowed_logins(),
        &[OWNER.to_owned(), "OLA@github".to_owned()]
    );
    assert!(
        trust
            .check(&make_request("100.98.93.12", 1, &[]), Some(&mut whois))
            .trusted
    );
    assert!(
        trust
            .check(&make_request("100.98.93.11", 1, &[]), Some(&mut whois))
            .trusted
    );
    assert!(
        !trust
            .check(&make_request("100.94.150.31", 1, &[]), Some(&mut whois))
            .trusted
    );
}

#[test]
fn forged_header_refused() {
    let mut whois = FakeWhois::new();
    let trust = TailnetTrust::new(
        OWNER,
        TailnetTrustOptions {
            behind_serve: true,
            loopback_only: true,
            ..TailnetTrustOptions::default()
        },
    );
    let asked = whois.queries.len();
    let v = trust.check(
        &make_request("192.168.1.20", 5000, &[(SERVE_LOGIN_HEADER, OWNER)]),
        Some(&mut whois),
    );
    assert!(!v.trusted);
    assert!(v.why.contains("ignored"));
    assert_eq!(whois.queries.len(), asked);

    let v = trust.check(
        &make_request("100.98.93.12", 5000, &[(SERVE_LOGIN_HEADER, OWNER)]),
        Some(&mut whois),
    );
    assert!(!v.trusted);
    assert!(v.why.contains(OTHER));
    assert!(v.why.contains("ignored"));
}

#[test]
fn serve_header_cases() {
    let cases = [
        ("serve", true, true, OWNER, false, true),
        (
            "serve case-insensitive",
            true,
            true,
            "Ala.Żółć@GitHub",
            false,
            true,
        ),
        ("another user", true, true, OTHER, false, false),
        ("two headers", true, true, OWNER, true, false),
        ("not behind serve", false, true, OWNER, false, false),
        (
            "listening beyond loopback",
            true,
            false,
            OWNER,
            false,
            false,
        ),
    ];
    for (name, behind_serve, loopback_only, login, twice, expected) in cases {
        let mut whois = FakeWhois::new();
        let trust = TailnetTrust::new(
            OWNER,
            TailnetTrustOptions {
                behind_serve,
                loopback_only,
                ..TailnetTrustOptions::default()
            },
        );
        let mut headers = vec![(SERVE_LOGIN_HEADER, login)];
        if twice {
            headers.push((SERVE_LOGIN_HEADER, OWNER));
        }
        let v = trust.check(&make_request("127.0.0.1", 5555, &headers), Some(&mut whois));
        assert_eq!(v.trusted, expected, "{name}: {}", v.why);
    }
}

#[test]
fn whois_wins_over_serve_header() {
    let mut whois = FakeWhois::new();
    whois.by_addr.insert(
        "127.0.0.1:6000".to_owned(),
        Identity {
            login: OTHER.to_owned(),
            node: "telefon-oli".to_owned(),
            ..Identity::default()
        },
    );
    whois.by_addr.insert(
        "127.0.0.1:6001".to_owned(),
        Identity {
            login: OWNER.to_owned(),
            node: "pixel-9-pro-1".to_owned(),
            ..Identity::default()
        },
    );
    let trust = TailnetTrust::new(
        OWNER,
        TailnetTrustOptions {
            behind_serve: true,
            loopback_only: true,
            ..TailnetTrustOptions::default()
        },
    );
    assert!(
        !trust
            .check(
                &make_request("127.0.0.1", 6000, &[(SERVE_LOGIN_HEADER, OWNER)]),
                Some(&mut whois)
            )
            .trusted
    );
    let v = trust.check(&make_request("127.0.0.1", 6001, &[]), Some(&mut whois));
    assert!(v.trusted);
    assert_eq!(v.node, "pixel-9-pro-1");
}

#[test]
fn this_computer_itself_never_pairs_without_code() {
    let mut whois = FakeWhois::new();
    whois.by_host.insert(
        "100.108.227.25".to_owned(),
        Identity {
            login: OWNER.to_owned(),
            node: "nixos".to_owned(),
            node_dns_name: "nixos.tail1ea20e.ts.net".to_owned(),
            ..Identity::default()
        },
    );
    let trust = TailnetTrust::new(
        OWNER,
        TailnetTrustOptions {
            this_node: "nixos.tail1ea20e.ts.net".to_owned(),
            ..TailnetTrustOptions::default()
        },
    );
    let v = trust.check(
        &make_request("100.108.227.25", 40000, &[]),
        Some(&mut whois),
    );
    assert!(!v.trusted);
    assert!(v.why.contains("this computer"), "{}", v.why);
    assert!(
        trust
            .check(&make_request("100.98.93.11", 40000, &[]), Some(&mut whois))
            .trusted
    );
}

#[test]
fn tailscaled_down_refuses_cleanly() {
    let mut whois = FakeWhois::new();
    whois.error = Some("tailscaled could not be reached".to_owned());
    let trust = TailnetTrust::new(OWNER, TailnetTrustOptions::default());
    let v = trust.check(&make_request("100.98.93.11", 41641, &[]), Some(&mut whois));
    assert!(!v.trusted);
    assert!(v.why.contains("could not be reached"), "{}", v.why);
}

#[test]
fn host_pairs_by_tailnet_identity_without_code() {
    let fs = Rc::new(RefCell::new(MemStateFs::new()));
    let clock = FakeClock::new();
    let opts = AcpHostOptions {
        port: 0,
        state_file: "/state/acp-remote.json".to_owned(),
        agents: vec![HostAgent {
            id: "fake".to_owned(),
            name: "Udawany".to_owned(),
            command: "sh".to_owned(),
        }],
        ..AcpHostOptions::default()
    };

    // Without pair_trust: codeless pair returns 403 code_needed.
    {
        let mut plain = AcpHost::new("/vault", opts.clone(), fs.clone(), clock.clone());
        plain.start(8790).expect("start");
        plain.accept(1, HostAddress::parse("127.0.0.1"), 5555);
        let body = br#"{"device":"Pixel"}"#;
        let raw = format!(
            "POST /acp/v1/pair HTTP/1.1\r\nHost: 127.0.0.1:8790\r\n{SERVE_LOGIN_HEADER}: {OWNER}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        plain.receive(1, raw.as_bytes());
        plain.receive(1, body);
        let resp = plain
            .take_actions()
            .into_iter()
            .find_map(|a| match a {
                HostTransportAction::Write { bytes, .. } => Some(bytes),
                _ => None,
            })
            .expect("response");
        let text = String::from_utf8(resp).expect("utf8");
        assert!(text.starts_with("HTTP/1.1 403 "), "{text}");
        assert!(text.contains("\"code_needed\""), "{text}");
    }

    // With pair_trust: trusted peer pairs without code; untrusted is refused.
    let mut host = AcpHost::new("/vault", opts, fs, clock);
    host.set_pair_trust(Box::new(|req| {
        if req.headers.value(SERVE_LOGIN_HEADER) == OWNER {
            PairTrustOp::Ready(PairTrust {
                trusted: true,
                login: OWNER.to_owned(),
                node: "pixel-9-pro-1".to_owned(),
                why: "Tailscale Serve".to_owned(),
            })
        } else {
            PairTrustOp::Ready(PairTrust {
                trusted: false,
                why: "unknown tailnet user".to_owned(),
                ..PairTrust::default()
            })
        }
    }));
    host.start(8790).expect("start");

    host.accept(1, HostAddress::parse("127.0.0.1"), 5556);
    let body = br#"{"device":""}"#;
    let raw = format!(
        "POST /acp/v1/pair HTTP/1.1\r\nHost: 127.0.0.1:8790\r\n{SERVE_LOGIN_HEADER}: {OWNER}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    host.receive(1, raw.as_bytes());
    host.receive(1, body);
    let resp = host
        .take_actions()
        .into_iter()
        .find_map(|a| match a {
            HostTransportAction::Write { bytes, .. } => Some(bytes),
            _ => None,
        })
        .expect("response");
    let text = String::from_utf8(resp).expect("utf8");
    assert!(text.starts_with("HTTP/1.1 200 "), "{text}");
    let json_part = text.split("\r\n\r\n").nth(1).unwrap_or("");
    let Ok(Value::Object(obj)) = parse(json_part.as_bytes()) else {
        panic!("expected json: {text}");
    };
    assert!(obj.value("token").to_qstring().starts_with("bat_"));
    assert_eq!(
        obj.value("device").to_object().value("name").to_qstring(),
        "pixel-9-pro-1"
    );
}

#[test]
fn an_unknown_or_tagged_owner_trusts_no_one_without_a_lookup() {
    use brulion_cli_serve::acp::trust::NoWhois;

    // No owner known and only blank or tagged extra users: nobody pairs without a code.
    for owner in ["", "   ", "tagged-devices", "Tagged-Devices"] {
        let trust = TailnetTrust::new(
            owner,
            TailnetTrustOptions {
                users: vec![" ".to_owned(), "tagged-devices".to_owned()],
                ..TailnetTrustOptions::default()
            },
        );
        assert!(trust.allowed_logins().is_empty(), "{owner:?}");
        let mut whois = FakeWhois::new();
        let v = trust.check(&make_request("100.98.93.11", 1, &[]), Some(&mut whois));
        assert!(!v.trusted, "{owner:?}: {}", v.why);
    }

    // With no way to ask tailscaled, even the owner's own device is refused, and nothing is
    // guessed from the address.
    let trust = TailnetTrust::new(OWNER, TailnetTrustOptions::default());
    let v = trust.check(&make_request("100.98.93.11", 1, &[]), None);
    assert!(!v.trusted, "{}", v.why);
    let mut none = NoWhois;
    let v = trust.check(&make_request("100.98.93.11", 1, &[]), Some(&mut none));
    assert!(!v.trusted, "{}", v.why);
    assert!(v.login.is_empty());

    // A lookup error is told when it refuses.
    let mut whois = FakeWhois::new();
    whois.error = Some("tailscaled: brak gniazda".to_owned());
    let v = trust.check(&make_request("100.98.93.11", 1, &[]), Some(&mut whois));
    assert!(!v.trusted);
    assert!(v.why.ends_with(" (tailscaled: brak gniazda)"), "{}", v.why);
}
