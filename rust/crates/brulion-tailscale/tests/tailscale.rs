//! The port of `tests/core/tailscale/tst_tailscale.cpp`: tailscaled's status and whois read (as
//! tailscaled 1.104 writes them, missing and malformed fields), the tailnet's addresses and names,
//! the trust decisions of a pairing without a code — whois allowed and denied, a tagged device,
//! the Serve header taken only from loopback to a server on loopback alone behind Serve, a header
//! from any other peer never, outside the tailnet the code — and the LocalAPI client against a
//! fake tailscaled over the lent socket (its Host, the address asked for, 404, no socket, a hang,
//! garbage, the `tailscale` program when the socket is not reached).

// The tables are tuples of the QtTest `_data()` columns.
#![allow(clippy::type_complexity)]

use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_tailscale::local_api::*;
use brulion_tailscale::*;
use std::collections::HashMap;

const OWNER: &str = "ala.żółć@github";

fn facts(
    peer: &str,
    loopback_only: bool,
    serve: bool,
    header: &str,
    has_header: bool,
) -> PeerFacts {
    PeerFacts {
        peer: HostAddress::parse(peer),
        listens_on_loopback_only: loopback_only,
        behind_serve: serve,
        has_serve_header: has_header || !header.is_empty(),
        serve_login: header.to_owned(),
    }
}

fn plain_facts(peer: &str) -> PeerFacts {
    facts(peer, false, false, "", false)
}

fn person(login: &str, node: &str, tags: &[&str]) -> Identity {
    Identity {
        login: login.to_owned(),
        node: node.to_owned(),
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        ..Identity::default()
    }
}

fn object(members: Vec<(&str, Value)>) -> Object {
    let mut o = Object::new();
    for (k, v) in members {
        o.insert(k, v);
    }
    o
}

/// FakeTailscaled::statusJson (tests/common/faketailscaled.h), written as QJsonDocument does.
fn status_json(dns_name: &str, ips: &[&str], login: &str, user_id: i64, backend: &str) -> Vec<u8> {
    let addresses = Value::Array(ips.iter().map(|ip| Value::from(*ip)).collect());
    let first_label = dns_name.split('.').next().unwrap_or_default();
    let suffix = dns_name.split_once('.').map(|(_, s)| s).unwrap_or_default();
    let self_ = object(vec![
        ("ID", "nRXvjhnHbg11CNTRL".into()),
        ("HostName", first_label.into()),
        ("DNSName", format!("{dns_name}.").into()),
        ("TailscaleIPs", addresses.clone()),
        ("UserID", (user_id as f64).into()),
        ("OS", "linux".into()),
    ]);
    let users = object(vec![
        (
            &user_id.to_string(),
            object(vec![
                ("ID", (user_id as f64).into()),
                ("LoginName", login.into()),
                ("DisplayName", "Ala Żółć".into()),
            ])
            .into(),
        ),
        (
            "8031273801053428",
            object(vec![
                ("ID", 8031273801053428.0.into()),
                ("LoginName", "tagged-devices".into()),
                ("DisplayName", "Tagged Devices".into()),
            ])
            .into(),
        ),
    ]);
    let o = object(vec![
        ("Version", "1.104.6".into()),
        ("BackendState", backend.into()),
        ("TailscaleIPs", addresses),
        ("Self", self_.into()),
        ("MagicDNSSuffix", suffix.into()),
        (
            "CurrentTailnet",
            object(vec![
                ("Name", "ala.github".into()),
                ("MagicDNSSuffix", suffix.into()),
                ("MagicDNSEnabled", true.into()),
            ])
            .into(),
        ),
        ("User", users.into()),
        ("Peer", Object::new().into()),
    ]);
    to_json(&Value::Object(o), JsonFormat::Indented).into_bytes()
}

fn default_status(dns_name: &str, ips: &[&str]) -> Vec<u8> {
    status_json(dns_name, ips, OWNER, 6448733692706832, "Running")
}

/// FakeTailscaled::whoisJson.
fn whois_json(login: &str, node: &str, tags: &[&str]) -> Vec<u8> {
    let user_id = 6448733692706832i64;
    let mut n = object(vec![
        ("ID", 2928916477164116.0.into()),
        ("Name", format!("{node}.tail1ea20e.ts.net.").into()),
        ("ComputedName", node.into()),
        ("User", (user_id as f64).into()),
        ("Addresses", Value::Array(vec!["100.98.93.11/32".into()])),
    ]);
    n.insert(
        "Tags",
        if tags.is_empty() {
            Value::Null
        } else {
            Value::Array(tags.iter().map(|t| Value::from(*t)).collect())
        },
    );
    let o = object(vec![
        ("Node", n.into()),
        (
            "UserProfile",
            object(vec![
                ("ID", (user_id as f64).into()),
                ("LoginName", login.into()),
                ("DisplayName", "Ala Żółć".into()),
            ])
            .into(),
        ),
        ("CapMap", Object::new().into()),
    ]);
    to_json(&Value::Object(o), JsonFormat::Indented).into_bytes()
}

#[test]
fn status() {
    let json = default_status(
        "nixos.tail1ea20e.ts.net",
        &["fd7a:115c:a1e0::4b32:e31a", "100.108.227.25"],
    );
    let s = parse_status(&json).expect("a status");
    assert!(s.running());
    assert_eq!(s.dns_name, "nixos.tail1ea20e.ts.net"); // (the trailing dot dropped)
    assert_eq!(s.host_name, "nixos");
    assert_eq!(s.login, OWNER);
    assert_eq!(s.display_name, "Ala Żółć");
    assert_eq!(s.tailnet, "ala.github");
    assert_eq!(s.user_id, 6448733692706832);
    assert_eq!(s.addresses.len(), 2);
    assert_eq!(s.addresses[0], HostAddress::parse("100.108.227.25")); // IPv4 first
    assert_eq!(s.ipv4(), Some(&HostAddress::parse("100.108.227.25")));
}

#[test]
fn status_peers() {
    // The other devices of the tailnet (Peer): the user's own computers among them found by
    // their user, each with its name, its system, whether it is online; odd ones dropped.
    let json = default_status("nixos.tail1ea20e.ts.net", &["100.108.227.25"]);
    let Value::Object(mut o) = brulion_qtjson::parse(&json).unwrap() else {
        panic!()
    };
    let mut peers = Object::new();
    peers.insert(
        "nodekey:1",
        object(vec![
            ("DNSName", "Laptop-Łucji.tail1ea20e.ts.net.".into()),
            ("HostName", "Laptop Łucji".into()),
            ("OS", "linux".into()),
            ("Online", true.into()),
            ("UserID", 6448733692706832i64.into()),
        ]),
    );
    peers.insert(
        "nodekey:2",
        object(vec![
            ("DNSName", "pixel-9-pro.tail1ea20e.ts.net.".into()),
            ("HostName", "Pixel 9 Pro".into()),
            ("OS", "android".into()),
            ("Online", false.into()),
            ("UserID", 6448733692706832i64.into()),
        ]),
    );
    peers.insert(
        "nodekey:3",
        object(vec![("HostName", "bez nazwy DNS".into())]),
    );
    peers.insert("nodekey:4", "nie obiekt");
    o.insert("Peer", peers);
    let s = parse_status(to_json(&Value::Object(o), JsonFormat::Indented).as_bytes()).unwrap();
    assert_eq!(s.peers.len(), 2);
    assert_eq!(s.peers[0].dns_name, "laptop-łucji.tail1ea20e.ts.net"); // (lower case, no dot)
    assert_eq!(s.peers[0].host_name, "Laptop Łucji");
    assert_eq!(s.peers[0].os, "linux");
    assert!(s.peers[0].online);
    assert_eq!(s.peers[0].user_id, s.user_id);
    assert!(!s.peers[1].online);
    // None: an empty list.
    assert!(parse_status(&json).unwrap().peers.is_empty());
}

#[test]
fn status_peers_qt_specifics() {
    // left(100) counts UTF-16 units; a cap of 256 devices; names lowered without a final sigma.
    let long = "😀".repeat(60); // 120 units: the 50th emoji would be split
    let mut peers = Object::new();
    for i in 0..300 {
        let name = if i == 0 {
            "ΟΔΟΣ.tail1.ts.net.".to_owned()
        } else {
            format!("p{i:03}.tail1.ts.net.")
        };
        peers.insert(
            format!("k{i:03}"),
            object(vec![
                ("DNSName", name.into()),
                ("HostName", long.as_str().into()),
            ]),
        );
    }
    let o = object(vec![
        ("Self", object(vec![("HostName", "x".into())]).into()),
        ("Peer", peers.into()),
    ]);
    let s = parse_status(to_json(&Value::Object(o), JsonFormat::Compact).as_bytes()).unwrap();
    assert_eq!(s.peers.len(), 256);
    assert_eq!(s.peers[0].dns_name, "οδοσ.tail1.ts.net");
    assert_eq!(s.peers[0].host_name, "😀".repeat(50));
}

#[test]
fn status_not_running() {
    let s = parse_status(&status_json(
        "nixos.tail1ea20e.ts.net",
        &[],
        OWNER,
        1,
        "NeedsLogin",
    ))
    .unwrap();
    assert!(!s.running());
    assert!(s.ipv4().is_none());
}

#[test]
fn status_malformed() {
    let rows: &[(&str, &[u8], &str)] = &[
        ("empty", b"", "not JSON: illegal value"),
        (
            "not JSON",
            b"<html>Tailscale</html>",
            "not JSON: illegal number", // (Qt reads "<" as a number)
        ),
        ("a list", b"[1, 2]", "not a JSON object"),
        (
            "no Self",
            br#"{"BackendState": "Running"}"#,
            "no Self in tailscaled's status",
        ),
        (
            "Self not an object",
            br#"{"BackendState": "Running", "Self": "nixos"}"#,
            "no Self in tailscaled's status",
        ),
    ];
    for &(name, json, error) in rows {
        assert_eq!(parse_status(json), Err(error.to_owned()), "{name}");
    }
}

#[test]
fn status_odd_fields() {
    // A user missing from User, addresses that are none, a user id as a string.
    let json =
        br#"{"BackendState":"Running","Self":{"DNSName":"Laptop.Tail1.TS.NET.","HostName":"laptop",
        "TailscaleIPs":["nonsense","100.64.0.7",""],"UserID":"42"},"User":{}}"#;
    let s = parse_status(json).unwrap();
    assert_eq!(s.dns_name, "laptop.tail1.ts.net");
    assert_eq!(s.addresses, vec![HostAddress::parse("100.64.0.7")]);
    assert_eq!(s.user_id, 42);
    assert!(s.login.is_empty());
    // (QString::toLongLong: ASCII white space and a sign; anything else 0.)
    for (id, expected) in [
        (r#"" 42 ""#, 42),
        (r#""+7""#, 7),
        (r#""4x""#, 0),
        ("\"\u{a0}42\"", 0),
        ("42.0", 42),
    ] {
        let json = format!(r#"{{"Self":{{"HostName":"x","UserID":{id}}}}}"#);
        assert_eq!(
            parse_status(json.as_bytes()).map(|s| s.user_id),
            Ok(expected),
            "{id}"
        );
    }
    // (A number Qt cannot read makes the whole answer no JSON.)
    let json = r#"{"Self":{"HostName":"x","UserID":1e400}}"#;
    assert_eq!(
        parse_status(json.as_bytes()),
        Err("not JSON: illegal number".to_owned())
    );
}

#[test]
fn whois() {
    let id = parse_whois(&whois_json(OWNER, "pixel-9-pro-1", &[])).expect("an identity");
    assert_eq!(id.login, OWNER);
    assert_eq!(id.node, "pixel-9-pro-1");
    assert_eq!(id.node_dns_name, "pixel-9-pro-1.tail1ea20e.ts.net");
    assert!(id.tags.is_empty());
    let tagged = parse_whois(&whois_json(
        "tagged-devices",
        "raspberry-pi-4",
        &["tag:rpi"],
    ))
    .unwrap();
    assert_eq!(tagged.tags, vec!["tag:rpi".to_owned()]);
    // No ComputedName: the DNS name's first label.
    let named = parse_whois(br#"{"Node":{"Name":"stary-laptop.tail1.ts.net."},"UserProfile":{"LoginName":"ala@github"}}"#).unwrap();
    assert_eq!(named.node, "stary-laptop");
    assert!(parse_whois(b"{}").is_err());
    assert!(parse_whois(br#"{"Node":{"Name":"x"}}"#).is_err());
    assert!(parse_whois(b"no match for IP:port").is_err());
}

#[test]
fn addresses() {
    let rows = [
        ("first", "100.64.0.0", true),
        ("a device", "100.98.93.11", true),
        ("last", "100.127.255.255", true),
        ("below", "100.63.255.255", false),
        ("above", "100.128.0.0", false),
        ("home", "192.168.1.10", false),
        ("loopback", "127.0.0.1", false),
        ("ipv6", "fd7a:115c:a1e0::6432:5d0c", true),
        ("ipv6 neighbour", "fd7a:115c:a1e1::1", false),
        ("ipv6 loopback", "::1", false),
        ("mapped", "::ffff:100.98.93.11", true),
        ("mapped home", "::ffff:192.168.1.10", false),
    ];
    for (name, address, tailnet) in rows {
        assert_eq!(
            is_tailnet_address(&HostAddress::parse(address)),
            tailnet,
            "{name}"
        );
    }
}

#[test]
fn hosts() {
    let rows = [
        ("magicdns", "nixos.tail1ea20e.ts.net", true),
        ("letter case, dot", "NixOS.Tail1EA20E.ts.net.", true),
        ("tailnet only", "tail1ea20e.ts.net", false),
        ("ts.net", "ts.net", false),
        ("look-alike", "nixos.tail1ea20e.ts.net.example.com", false),
        ("suffix in a label", "nixos.tail1ea20e-ts.net", false),
        ("empty label", "nixos..ts.net", false),
        ("odd letters", "nix_os.tail1.ts.net", false),
        ("polish", "zażółć.tail1.ts.net", false),
        ("address", "100.98.93.11", true),
        ("ipv6 bracketed", "[fd7a:115c:a1e0::1]", true),
        ("lan", "192.168.1.10", false),
        ("name", "agent.example.com", false),
        ("empty", "", false),
    ];
    for (name, host, tailnet) in rows {
        assert_eq!(is_tailnet_host(host), tailnet, "{name}");
    }
    // (QHostAddress's inet_aton reading: a tailnet address as one number, or with an octal part.)
    assert!(is_tailnet_host("1684167947"));
    assert!(is_tailnet_host("100.0100.0.1"));
    assert!(!is_tailnet_host("[]"));
}

#[test]
fn logins() {
    assert!(same_login("Ala.Żółć@GitHub", OWNER));
    assert!(!same_login("ala@github", "ala@gitlab"));
    assert!(!same_login("", ""));
    // Qt::CaseInsensitive is simple case folding (checked against Qt): ſ is s, ς is σ, µ is μ,
    // ẞ is ß; İ is only itself.
    assert!(same_login("ſara@github", "Sara@GitHub"));
    assert!(same_login("ς", "σ"));
    assert!(same_login("µ", "μ"));
    assert!(same_login("ß", "ẞ"));
    assert!(!same_login("İ", "i"));
    assert!(same_login("ǅ", "ǆ"));
}

#[test]
fn plan() {
    let rows: &[(&str, &str, bool, bool, &str, bool, bool, bool)] = &[
        (
            "tailnet peer",
            "100.98.93.11",
            false,
            false,
            "",
            true,
            false,
            false,
        ),
        (
            "tailnet ipv6",
            "fd7a:115c:a1e0::6432:5d0c",
            false,
            false,
            "",
            true,
            false,
            false,
        ),
        (
            "lan peer",
            "192.168.1.20",
            false,
            false,
            "",
            false,
            false,
            false,
        ),
        (
            "loopback: whois first",
            "127.0.0.1",
            true,
            false,
            "",
            true,
            false,
            false,
        ),
        ("serve", "127.0.0.1", true, true, OWNER, true, true, false),
        (
            "serve, ipv6 loopback",
            "::1",
            true,
            true,
            OWNER,
            true,
            true,
            false,
        ),
        // Never the header: any other peer could have written it.
        (
            "forged from the lan",
            "192.168.1.20",
            true,
            true,
            OWNER,
            false,
            false,
            true,
        ),
        (
            "forged from the tailnet",
            "100.98.93.11",
            false,
            true,
            OWNER,
            true,
            false,
            true,
        ),
        (
            "loopback, not behind serve",
            "127.0.0.1",
            true,
            false,
            OWNER,
            true,
            false,
            true,
        ),
        (
            "loopback, listening beyond it",
            "127.0.0.1",
            false,
            true,
            OWNER,
            true,
            false,
            true,
        ),
    ];
    for &(name, peer, loopback_only, serve, header, ask_whois, serve_header, header_ignored) in rows
    {
        let p = plan_trust(&facts(peer, loopback_only, serve, header, false));
        assert_eq!(p.ask_whois, ask_whois, "{name}");
        assert_eq!(p.serve_header, serve_header, "{name}");
        assert_eq!(p.header_ignored, header_ignored, "{name}");
    }
}

#[test]
fn serve_header_empty() {
    // A header without a login is no identity.
    let p = plan_trust(&facts("127.0.0.1", true, true, "  ", true));
    assert!(!p.serve_header);
    assert!(p.header_ignored);
}

#[test]
fn judge_identity() {
    let rows: &[(&str, &str, &[&str], &[&str], bool)] = &[
        ("owner", OWNER, &[], &[OWNER], true),
        ("owner, letter case", "ALA.ŻÓŁĆ@GITHUB", &[], &[OWNER], true),
        ("another user", "ola@github", &[], &[OWNER], false),
        (
            "another user allowed",
            "ola@github",
            &[],
            &[OWNER, "ola@github"],
            true,
        ),
        (
            "tagged",
            "tagged-devices",
            &["tag:rpi"],
            &["tagged-devices"],
            false,
        ),
        (
            "owner's tagged node",
            OWNER,
            &["tag:server"],
            &[OWNER],
            false,
        ),
        ("no login", "", &[], &[""], false),
        ("nobody allowed", OWNER, &[], &[], false),
    ];
    for &(name, login, tags, allowed, trusted) in rows {
        let j = judge(&person(login, "pixel-9-pro", tags), allowed, "");
        assert_eq!(j.trusted, trusted, "{name}");
        assert!(!j.why.is_empty(), "{name}");
        assert_eq!(j.node, "pixel-9-pro", "{name}");
    }
}

#[test]
fn decide_all() {
    let allowed = [OWNER];
    let owner = person(OWNER, "pixel-9-pro", &[]);
    let ola = person("ola@github", "pixel-9-pro", &[]);
    // whois allowed / denied.
    assert!(decide(&plain_facts("100.98.93.11"), Some(&owner), &allowed, "").trusted);
    let other = decide(&plain_facts("100.98.93.11"), Some(&ola), &allowed, "");
    assert!(!other.trusted);
    assert!(other.why.contains("ola@github"));
    // tailscaled knows nobody there: the code.
    let unknown = decide(&plain_facts("100.98.93.11"), None, &allowed, "");
    assert!(!unknown.trusted);
    assert_eq!(
        unknown.why,
        "tailscaled does not know who is at 100.98.93.11"
    );
    // Outside the tailnet: the code, whatever was said.
    let lan = decide(&plain_facts("192.168.1.20"), Some(&owner), &allowed, "");
    assert!(!lan.trusted);
    assert_eq!(lan.why, "192.168.1.20 is no address of the tailnet");
    // (A mapped peer is named as IPv4; IPv6 in Qt's form.)
    assert_eq!(
        decide(&plain_facts("::ffff:192.168.1.20"), None, &allowed, "").why,
        "192.168.1.20 is no address of the tailnet"
    );
    assert_eq!(
        decide(&plain_facts("FD7A:115C:A1E0:0:0:0:0:1"), None, &allowed, "").why,
        "tailscaled does not know who is at fd7a:115c:a1e0::1"
    );
    // A forged header from the LAN, even to a server behind Serve: refused.
    assert!(
        !decide(
            &facts("192.168.1.20", true, true, OWNER, false),
            None,
            &allowed,
            ""
        )
        .trusted
    );
    // From a tailnet peer the header is ignored and whois decides.
    assert!(
        !decide(
            &facts("100.98.93.11", false, true, OWNER, false),
            Some(&ola),
            &allowed,
            ""
        )
        .trusted
    );
    // Behind Serve: whois first (tailscaled knows whom it proxied) …
    assert!(
        !decide(
            &facts("127.0.0.1", true, true, OWNER, false),
            Some(&ola),
            &allowed,
            ""
        )
        .trusted
    );
    // … else the header.
    let serve = decide(
        &facts("127.0.0.1", true, true, OWNER, false),
        None,
        &allowed,
        "",
    );
    assert!(serve.trusted);
    assert_eq!(serve.login, OWNER);
    assert!(serve.why.contains("Serve"));
    assert!(
        !decide(
            &facts("127.0.0.1", true, true, "ola@github", false),
            None,
            &allowed,
            ""
        )
        .trusted
    );
    // A local program's header to a server not behind Serve, or one that listens beyond loopback.
    assert!(
        !decide(
            &facts("127.0.0.1", true, false, OWNER, false),
            None,
            &allowed,
            ""
        )
        .trusted
    );
    assert!(
        !decide(
            &facts("127.0.0.1", false, true, OWNER, false),
            None,
            &allowed,
            ""
        )
        .trusted
    );
    // This computer itself — another of its users to its own tailnet address, or through its own
    // Serve: tailscaled names its own node (its owner's login), never trusted.
    let mut self_ = person(OWNER, "nixos", &[]);
    self_.node_dns_name = "nixos.tail1ea20e.ts.net".to_owned();
    let own = decide(
        &plain_facts("100.108.227.25"),
        Some(&self_),
        &allowed,
        "NixOS.tail1ea20e.ts.net.",
    );
    assert!(!own.trusted);
    assert!(own.why.contains("this computer"));
    assert!(
        !decide(
            &facts("127.0.0.1", true, true, OWNER, false),
            Some(&self_),
            &allowed,
            "nixos.tail1ea20e.ts.net"
        )
        .trusted
    );
    // Another node of the owner: trusted with the same computer named.
    let mut phone = person(OWNER, "pixel-9-pro-1", &[]);
    phone.node_dns_name = "pixel-9-pro-1.tail1ea20e.ts.net".to_owned();
    assert!(
        decide(
            &plain_facts("100.98.93.11"),
            Some(&phone),
            &allowed,
            "nixos.tail1ea20e.ts.net"
        )
        .trusted
    );
}

// ---- the LocalAPI client -------------------------------------------------------------------------

#[test]
fn http_answer() {
    let a = parse_http_answer(b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\n{}trailing");
    assert_eq!(a.status, 200);
    assert_eq!(a.body, b"{}");
    let a = parse_http_answer(b"HTTP/1.1 404 Not Found\r\n\r\nno match");
    assert_eq!(a.status, 404);
    assert_eq!(a.body, b"no match");
    let a = parse_http_answer(b"HTTP/1.0 200 OK\r\nContent-Length: 10\r\n\r\n{}");
    assert_eq!(a.status, 0); // cut off
    assert!(!a.error.is_empty());
    assert_eq!(parse_http_answer(b"").status, 0);
    assert_eq!(parse_http_answer(b"SSH-2.0-OpenSSH\r\n\r\n").status, 0);
    assert_eq!(parse_http_answer(b"HTTP/1.0 abc OK\r\n\r\n").status, 0);
    assert_eq!(
        parse_http_answer(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n"
        )
        .status,
        0
    );
    // (QByteArray::toLongLong: a Content-Length that is no number is 0; the status may have
    // white space around it.)
    assert_eq!(
        parse_http_answer(b"HTTP/1.0 200 OK\r\ncontent-length: x\r\n\r\n{}").body,
        b""
    );
    assert_eq!(parse_http_answer(b"HTTP/1.0 99 Odd\r\n\r\n").status, 0);
    assert_eq!(parse_http_answer(b"HTTP/1.0  200 OK\r\n\r\n").status, 0);
}

/// A tailscaled for tests (tests/common/faketailscaled.h) behind the lent socket: its LocalAPI's
/// two read-only answers, Host "local-tailscaled.sock" required (another: 403).
#[derive(Default)]
struct FakeTailscaled {
    path: String,
    /// The status's body ("" answers 500).
    status: Vec<u8>,
    /// whois: by "ip:port", else by "ip".
    whois: HashMap<String, Vec<u8>>,
    /// Never answer (a tailscaled that hangs).
    silent: bool,
    /// Answer this instead of HTTP.
    garbage: Vec<u8>,
    targets: Vec<String>,
    hosts: Vec<String>,
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = text
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl LocalSocket for FakeTailscaled {
    fn exchange(
        &mut self,
        path: &str,
        request: &[u8],
        _max: u64,
        _timeout_ms: u64,
    ) -> Result<Vec<u8>, SocketError> {
        if path != self.path {
            return Err(SocketError::NotReached(
                "QLocalSocket::connectToServer: Server not found".to_owned(),
            ));
        }
        let text = String::from_utf8_lossy(request).into_owned();
        let head = text.split("\r\n\r\n").next().unwrap_or_default();
        let lines: Vec<&str> = head.split('\n').collect();
        let target = lines[0]
            .trim()
            .split(' ')
            .nth(1)
            .unwrap_or_default()
            .to_owned();
        let host = lines
            .iter()
            .find(|l| l.to_lowercase().starts_with("host:"))
            .map(|l| l[5..].trim().to_owned())
            .unwrap_or_default();
        self.targets.push(target.clone());
        self.hosts.push(host.clone());
        if self.silent {
            return Err(SocketError::Timeout);
        }
        if !self.garbage.is_empty() {
            return Ok(self.garbage.clone());
        }
        let (code, body): (i32, Vec<u8>) = if host != "local-tailscaled.sock" {
            (403, b"invalid localapi request\n".to_vec())
        } else if target == "/localapi/v0/status" {
            if self.status.is_empty() {
                (500, b"no status\n".to_vec())
            } else {
                (200, self.status.clone())
            }
        } else if let Some(query) = target.strip_prefix("/localapi/v0/whois?") {
            let addr = percent_decoded(query.strip_prefix("addr=").unwrap_or_default());
            let mut ip = addr
                .rsplit_once(':')
                .map(|(ip, _)| ip)
                .unwrap_or_default()
                .to_owned();
            if ip.starts_with('[') {
                ip = ip[1..ip.len() - 1].to_owned();
            }
            match self.whois.get(&addr).or_else(|| self.whois.get(&ip)) {
                Some(body) => (200, body.clone()),
                None => (404, b"no match for IP:port\n".to_vec()),
            }
        } else {
            (404, b"not found\n".to_vec())
        };
        let reason = match code {
            200 => "OK",
            403 => "Forbidden",
            404 => "Not Found",
            _ => "Error",
        };
        let mut answer = format!(
            "HTTP/1.0 {code} {reason}\r\nContent-Type: application/json\r\nTailscale-Version: 1.104.6\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        answer.extend(body);
        Ok(answer)
    }
}

/// No program at all (the C++ tests set the program to "").
struct NoProgram;

impl Spawner for NoProgram {
    fn run(&mut self, _: &str, _: &[String], _: u64) -> Result<ProgramOutput, SpawnError> {
        panic!("no program is set")
    }
}

#[test]
fn local_api() {
    let mut ts = FakeTailscaled {
        path: "/tmp/test/ts.sock".to_owned(),
        status: default_status("nixos.tail1ea20e.ts.net", &["100.108.227.25"]),
        ..FakeTailscaled::default()
    };
    ts.whois.insert(
        "100.98.93.11:41641".to_owned(),
        whois_json(OWNER, "pixel-9-pro-1", &[]),
    );
    ts.whois.insert(
        "fd7a:115c:a1e0::6432:5d0c".to_owned(),
        whois_json("ola@github", "telefon-oli", &[]),
    );
    let api = LocalApi::new(ts.path.clone(), "");

    let status = api.status(&mut ts, &mut NoProgram).expect("a status");
    assert_eq!(status.dns_name, "nixos.tail1ea20e.ts.net");
    assert_eq!(ts.targets.last().unwrap(), "/localapi/v0/status");
    assert_eq!(ts.hosts.last().unwrap(), "local-tailscaled.sock");

    let pixel = api
        .whois(
            &mut ts,
            &mut NoProgram,
            &HostAddress::parse("100.98.93.11"),
            41641,
        )
        .unwrap()
        .unwrap();
    assert_eq!(pixel.node, "pixel-9-pro-1");
    assert_eq!(
        ts.targets.last().unwrap(),
        "/localapi/v0/whois?addr=100.98.93.11:41641"
    );
    // An IPv4-mapped peer is asked for as IPv4.
    let mapped = api
        .whois(
            &mut ts,
            &mut NoProgram,
            &HostAddress::parse("::ffff:100.98.93.11"),
            41641,
        )
        .unwrap();
    assert!(mapped.is_some());
    // IPv6 in brackets (QUrlQuery keeps them: checked against Qt).
    let ola = api
        .whois(
            &mut ts,
            &mut NoProgram,
            &HostAddress::parse("fd7a:115c:a1e0::6432:5d0c"),
            5000,
        )
        .unwrap()
        .unwrap();
    assert_eq!(ola.login, "ola@github");
    assert_eq!(
        ts.targets.last().unwrap(),
        "/localapi/v0/whois?addr=[fd7a:115c:a1e0::6432:5d0c]:5000"
    );
    // A scope: its "%" escaped as QUrlQuery escapes it.
    let _ = api.whois(
        &mut ts,
        &mut NoProgram,
        &HostAddress::parse("fe80::1%eth0"),
        5,
    );
    assert_eq!(
        ts.targets.last().unwrap(),
        "/localapi/v0/whois?addr=[fe80::1%25eth0]:5"
    );
    let _ = api.whois(
        &mut ts,
        &mut NoProgram,
        &HostAddress::parse("fe80::1%12"),
        5,
    );
    assert_eq!(
        ts.targets.last().unwrap(),
        "/localapi/v0/whois?addr=[fe80::1%12]:5"
    );
    // Nobody there: no identity and no error.
    assert_eq!(
        api.whois(
            &mut ts,
            &mut NoProgram,
            &HostAddress::parse("100.70.0.1"),
            1
        ),
        Ok(None)
    );
}

/// The environment's answers for the default socket and program.
#[derive(Default)]
struct FakeEnvironment {
    vars: HashMap<String, String>,
    files: Vec<String>,
    on_path: Option<String>,
    windows: bool,
}

impl Environment for FakeEnvironment {
    fn var(&self, name: &str) -> Option<String> {
        self.vars.get(name).cloned()
    }
    fn exists(&self, path: &str) -> bool {
        self.files.iter().any(|f| f == path)
    }
    fn is_executable(&self, path: &str) -> bool {
        self.exists(path)
    }
    fn find_executable(&self, _: &str) -> Option<String> {
        self.on_path.clone()
    }
    fn is_windows(&self) -> bool {
        self.windows
    }
}

// Windows: tailscaled's own pipe, by its full name under ProtectedPrefix\Administrators (only an
// administrator's process may make a pipe there: a user's program cannot pose as tailscaled).
#[test]
fn windows_pipe() {
    let env = FakeEnvironment {
        windows: true,
        ..FakeEnvironment::default()
    };
    let pipe = r"\\.\pipe\ProtectedPrefix\Administrators\Tailscale\tailscaled";
    assert_eq!(default_socket_path(&env), pipe);
    let mut ts = FakeTailscaled {
        path: pipe.to_owned(),
        status: default_status("windows.tail1ea20e.ts.net", &["100.108.227.26"]),
        ..FakeTailscaled::default()
    };
    let api = LocalApi::new(default_socket_path(&env), "");
    assert_eq!(api.socket_path(), pipe);
    let status = api.status(&mut ts, &mut NoProgram).expect("a status");
    assert_eq!(status.dns_name, "windows.tail1ea20e.ts.net");
    assert_eq!(ts.hosts.last().unwrap(), "local-tailscaled.sock");
}

#[test]
fn defaults() {
    let mut env = FakeEnvironment::default();
    assert_eq!(default_socket_path(&env), "");
    env.files.push("/var/run/tailscaled.socket".to_owned());
    assert_eq!(default_socket_path(&env), "/var/run/tailscaled.socket");
    env.files.push("/run/tailscale/tailscaled.sock".to_owned());
    assert_eq!(default_socket_path(&env), "/run/tailscale/tailscaled.sock");
    env.vars.insert(
        "BRULION_TAILSCALE_SOCKET".to_owned(),
        "  /tmp/ts.sock ".to_owned(),
    );
    assert_eq!(default_socket_path(&env), "/tmp/ts.sock");
    assert_eq!(default_program(&env), "");
    env.files
        .push("/Applications/Tailscale.app/Contents/MacOS/Tailscale".to_owned());
    assert_eq!(
        default_program(&env),
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale"
    );
    env.on_path = Some("/usr/bin/tailscale".to_owned());
    assert_eq!(default_program(&env), "/usr/bin/tailscale");
    // Set, even empty: no program.
    env.vars
        .insert("BRULION_TAILSCALE_PROGRAM".to_owned(), String::new());
    assert_eq!(default_program(&env), "");
}

#[test]
fn local_api_failures() {
    let mut api = LocalApi::new("", "");
    api.set_timeout_ms(300);
    let mut ts = FakeTailscaled {
        path: "/tmp/test/ts.sock".to_owned(),
        ..FakeTailscaled::default()
    };
    // No socket at all.
    api.set_socket_path("/tmp/test/none.sock");
    let e1 = api.status(&mut ts, &mut NoProgram).unwrap_err();
    assert!(e1.contains("not reached"), "{e1}");
    api.set_socket_path("");
    let e2 = api.status(&mut ts, &mut NoProgram).unwrap_err();
    assert!(!e2.is_empty());
    api.set_socket_path(ts.path.clone());
    // A tailscaled that never answers.
    ts.silent = true;
    let e3 = api.status(&mut ts, &mut NoProgram).unwrap_err();
    assert!(e3.contains("in time"), "{e3}");
    ts.silent = false;
    // Garbage.
    ts.garbage = b"SSH-2.0-OpenSSH_9.9\r\n".to_vec();
    assert!(!api.status(&mut ts, &mut NoProgram).unwrap_err().is_empty());
    ts.garbage.clear();
    // An error status.
    let e5 = api.status(&mut ts, &mut NoProgram).unwrap_err(); // (no status set: 500)
    assert!(e5.contains("500"), "{e5}");
    // Not JSON.
    ts.status = b"<html>login</html>".to_vec();
    let e6 = api.status(&mut ts, &mut NoProgram).unwrap_err();
    assert!(e6.contains("JSON"), "{e6}");
}

/// The `tailscale` program as the C++ test's shell script plays it.
struct FakeProgram {
    status: Vec<u8>,
    whois: Vec<u8>,
    calls: Vec<Vec<String>>,
}

impl Spawner for FakeProgram {
    fn run(
        &mut self,
        program: &str,
        arguments: &[String],
        _: u64,
    ) -> Result<ProgramOutput, SpawnError> {
        assert_eq!(program, "/opt/test/tailscale");
        self.calls.push(arguments.to_vec());
        let ok = |stdout: &[u8]| ProgramOutput {
            normal_exit: true,
            exit_code: 0,
            stdout: stdout.to_vec(),
            stderr: Vec::new(),
        };
        Ok(match arguments.first().map(String::as_str) {
            Some("status") => ok(&self.status),
            Some("whois") if arguments.get(2).map(String::as_str) == Some("100.98.93.11:7") => {
                ok(&self.whois)
            }
            Some("whois") => ProgramOutput {
                normal_exit: true,
                exit_code: 1,
                stdout: Vec::new(),
                stderr: b"no match for IP:port\n".to_vec(),
            },
            _ => ProgramOutput {
                normal_exit: true,
                exit_code: 2,
                ..ProgramOutput::default()
            },
        })
    }
}

#[test]
fn program() {
    // The socket not reached: the `tailscale` program answers (`status --json`, `whois --json`).
    let mut program = FakeProgram {
        status: default_status("laptop.tail1ea20e.ts.net", &["100.64.0.9"]),
        whois: whois_json(OWNER, "pixel-9-pro-1", &[]),
        calls: Vec::new(),
    };
    let mut ts = FakeTailscaled {
        path: "/tmp/test/ts.sock".to_owned(),
        ..FakeTailscaled::default()
    };
    let api = LocalApi::new("/tmp/test/none.sock", "/opt/test/tailscale");
    let status = api.status(&mut ts, &mut program).expect("a status");
    assert_eq!(status.dns_name, "laptop.tail1ea20e.ts.net");
    assert_eq!(program.calls.last().unwrap(), &["status", "--json"]);

    let who = api
        .whois(
            &mut ts,
            &mut program,
            &HostAddress::parse("100.98.93.11"),
            7,
        )
        .unwrap()
        .unwrap();
    assert_eq!(who.node, "pixel-9-pro-1");
    assert_eq!(
        program.calls.last().unwrap(),
        &["whois", "--json", "100.98.93.11:7"]
    );
    // (No match: nobody, not a failure.)
    assert_eq!(
        api.whois(
            &mut ts,
            &mut program,
            &HostAddress::parse("100.98.93.12"),
            7
        ),
        Ok(None)
    );
}

#[test]
fn program_failures() {
    struct Failing(Result<ProgramOutput, SpawnError>);
    impl Spawner for Failing {
        fn run(&mut self, _: &str, _: &[String], _: u64) -> Result<ProgramOutput, SpawnError> {
            self.0.clone()
        }
    }
    let mut ts = FakeTailscaled::default();
    let api = LocalApi::new("/tmp/test/none.sock", "/opt/test/tailscale");
    let mut timeout = Failing(Err(SpawnError::Timeout));
    assert_eq!(
        api.status(&mut ts, &mut timeout),
        Err("tailscale did not answer in time".to_owned())
    );
    let mut missing = Failing(Err(SpawnError::FailedToStart(
        "No such file or directory".to_owned(),
    )));
    assert_eq!(
        api.status(&mut ts, &mut missing),
        Err("tailscale did not start: No such file or directory".to_owned())
    );
    let mut crashed = Failing(Ok(ProgramOutput {
        normal_exit: false,
        exit_code: 0,
        ..ProgramOutput::default()
    }));
    assert_eq!(
        api.status(&mut ts, &mut crashed),
        Err("tailscale exited with 0".to_owned())
    );
    let mut said = Failing(Ok(ProgramOutput {
        normal_exit: true,
        exit_code: 1,
        stderr: "\u{feff}  Błąd: tailscaled nie działa \n"
            .as_bytes()
            .to_vec(),
        ..ProgramOutput::default()
    }));
    assert_eq!(
        api.status(&mut ts, &mut said),
        Err("Błąd: tailscaled nie działa".to_owned())
    );
    // Bytes that are no UTF-8: one U+FFFD each, as QString::fromUtf8() reads them (the Qt
    // oracle's `fromutf8` mode: "\xe2\x82" cut short is two).
    let mut garbled = Failing(Ok(ProgramOutput {
        normal_exit: true,
        exit_code: 1,
        stderr: b"z\xe2\x82 \xf0\x9f\x98".to_vec(),
        ..ProgramOutput::default()
    }));
    assert_eq!(
        api.status(&mut ts, &mut garbled),
        Err("z\u{fffd}\u{fffd} \u{fffd}\u{fffd}\u{fffd}".to_owned())
    );
    // The program exits 0 but writes nothing: its "answer" is no JSON.
    let mut silent = Failing(Ok(ProgramOutput {
        normal_exit: true,
        exit_code: 0,
        ..ProgramOutput::default()
    }));
    assert_eq!(
        api.status(&mut ts, &mut silent),
        Err("not JSON: illegal value".to_owned())
    );
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn anything_reads_without_panicking(bytes in proptest::collection::vec(any::<u8>(), 0..120)) {
            let _ = parse_status(&bytes);
            let _ = parse_whois(&bytes);
            let _ = parse_http_answer(&bytes);
        }

        #[test]
        fn addresses_never_panic(text in "\\PC{0,40}") {
            let a = HostAddress::parse(&text);
            let _ = (a.to_string(), a.is_loopback(), is_tailnet_host(&text));
        }

        #[test]
        fn ipv4_round_trips(v in any::<u32>()) {
            let a = HostAddress::from_ipv4(v);
            prop_assert_eq!(HostAddress::parse(&a.to_string()), a.clone());
            prop_assert_eq!(a.to_string(), std::net::Ipv4Addr::from(v).to_string());
        }

        #[test]
        fn ipv6_round_trips(bytes in proptest::array::uniform16(any::<u8>())) {
            let a = HostAddress::from_ipv6(bytes);
            prop_assert_eq!(HostAddress::parse(&a.to_string()).to_ipv6_address(), bytes);
        }
    }
}
