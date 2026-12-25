//! `tst_acp_hostoffer.cpp`: a computer's agents offered in the notebook's .brulion/config.json.

mod common;

use brulion_acp::{
    HOST_OFFERS_KEY, HostOffer, MAX_HOST_OFFERS, MAX_OFFERED_AGENTS, RemoteAgent, host_offers,
    same_host, with_host_offer, without_host_offer,
};
use brulion_qtjson::{Object, Value};
use common::{jo, q};

fn entry(url: &str, host: &str, agents: &str) -> String {
    format!(
        r#"{{"url":{},"host":{},"agents":{agents}}}"#,
        q(url),
        q(host)
    )
}

const CLAUDE: &str = r#"[{"id":"claude","name":"Claude Code"}]"#;

fn config(offers: &str) -> Object {
    jo(&format!(
        r#"{{"version":1,"journalsFolder":"Dziennik","{HOST_OFFERS_KEY}":{offers}}}"#
    ))
}

fn agent(id: &str, name: &str) -> RemoteAgent {
    RemoteAgent {
        id: id.to_owned(),
        name: name.to_owned(),
        command: String::new(),
    }
}

#[test]
fn read() {
    let offers = host_offers(&config(&format!(
        "[{},{}]",
        entry(
            "http://nixos.tail1ea20e.ts.net:8790",
            "nixos",
            r#"[{"id":"claude","name":"Claude Code"},{"id":"codex","name":"Codex\nna\tlaptopie"},
                {"id":"zła nazwa","name":"X"},{"id":"claude","name":"Twice"},{"id":"gemini"}]"#
        ),
        entry("https://100.98.93.11/brulion/acp/v1/", "", CLAUDE)
    )));
    assert_eq!(offers.len(), 2);
    assert_eq!(offers[0].url, "http://nixos.tail1ea20e.ts.net:8790");
    assert_eq!(offers[0].host, "nixos");
    assert_eq!(offers[0].agents.len(), 3);
    assert_eq!(offers[0].agents[1].name, "Codex na laptopie");
    assert_eq!(offers[0].agents[2].name, "gemini"); // (no name: its id)
    assert!(offers[0].agents[0].command.is_empty());
    assert_eq!(offers[1].url, "https://100.98.93.11/brulion");
    assert_eq!(offers[1].host, "100"); // (no name: its address's first part)
}

#[test]
fn refused() {
    let rows = [
        ("lan", entry("http://192.168.1.10:8790", "pc", CLAUDE)),
        ("internet", entry("https://agent.example.com", "pc", CLAUDE)),
        (
            "look-alike",
            entry("https://nixos.tail1.ts.net.example.com", "pc", CLAUDE),
        ),
        (
            "no scheme",
            entry("nixos.tail1ea20e.ts.net:8790", "pc", CLAUDE),
        ),
        (
            "other scheme",
            entry("ftp://nixos.tail1ea20e.ts.net", "pc", CLAUDE),
        ),
        (
            "user info",
            entry("http://ala:haslo@nixos.tail1ea20e.ts.net", "pc", CLAUDE),
        ),
        (
            "query",
            entry(
                "http://nixos.tail1ea20e.ts.net/?code=K7QM2XRP",
                "pc",
                CLAUDE,
            ),
        ),
        (
            "no agents",
            entry("http://nixos.tail1ea20e.ts.net", "pc", "[]"),
        ),
        ("not an object", "{}".to_owned()),
    ];
    for (name, offer) in rows {
        assert!(
            host_offers(&config(&format!("[{offer}]"))).is_empty(),
            "{name}"
        );
    }
}

#[test]
fn malformed() {
    assert!(host_offers(&Object::new()).is_empty());
    assert!(host_offers(&jo(r#"{"agentHosts":"http://nixos.tail1ea20e.ts.net"}"#)).is_empty());
    assert!(host_offers(&jo(r#"{"agentHosts":[1,"x",[]]}"#)).is_empty());
}

#[test]
fn limits() {
    let mut many: Vec<String> = (0..MAX_HOST_OFFERS + 3)
        .map(|i| {
            entry(
                &format!("http://pc{i}.tail1.ts.net"),
                &format!("pc{i}"),
                CLAUDE,
            )
        })
        .collect();
    // The same computer twice: once (its first).
    many.insert(0, entry("http://PC0.tail1.ts.net:9000", "pierwszy", CLAUDE));
    let offers = host_offers(&config(&format!("[{}]", many.join(","))));
    assert_eq!(offers.len(), MAX_HOST_OFFERS);
    assert_eq!(offers[0].host, "pierwszy");
    let agents: Vec<String> = (0..MAX_OFFERED_AGENTS + 5)
        .map(|i| format!(r#"{{"id":"a{i}","name":{}}}"#, q(&"ż".repeat(200))))
        .collect();
    let one = host_offers(&config(&format!(
        "[{}]",
        entry(
            "http://pc.tail1.ts.net",
            "pc",
            &format!("[{}]", agents.join(","))
        )
    )));
    assert_eq!(one[0].agents.len(), MAX_OFFERED_AGENTS);
    // An id as long as the app allows for an agent of the user's own.
    let (longest, too_long) = ("a".repeat(64), "a".repeat(65));
    let offers = host_offers(&config(&format!(
        "[{}]",
        entry(
            "http://pc.tail1.ts.net",
            "pc",
            &format!(r#"[{{"id":"{too_long}"}},{{"id":"{longest}"}}]"#)
        )
    )));
    assert_eq!(offers[0].agents, vec![agent(&longest, &longest)]);
    assert_eq!(brulion_util::strings::utf16_len(&one[0].agents[0].name), 80);
}

#[test]
fn write() {
    let mut offer = HostOffer {
        url: "http://nixos.tail1ea20e.ts.net:8790".to_owned(),
        host: "nixos".to_owned(),
        agents: vec![agent("claude", "Claude Code")],
    };
    let other = entry("http://laptop.tail1ea20e.ts.net:8790", "laptop", CLAUDE);
    let mut c = with_host_offer(&config(&format!("[{other}]")), &offer);
    assert_eq!(c.value("journalsFolder").to_qstring(), "Dziennik"); // (the other keys kept)
    let mut offers = host_offers(&c);
    assert_eq!(offers.len(), 2);
    assert_eq!(offers[0], offer);
    // The same computer moved to another port: replaced, not added.
    offer.url = "http://nixos.tail1ea20e.ts.net:8791".to_owned();
    offer.agents.push(agent("codex", "Codex"));
    c = with_host_offer(&c, &offer);
    offers = host_offers(&c);
    assert_eq!(offers.len(), 2);
    assert_eq!(offers[0], offer);
    // Removed: the other stays; with the last the key goes.
    c = without_host_offer(&c, "http://NixOS.tail1ea20e.ts.net");
    offers = host_offers(&c);
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].host, "laptop");
    c = without_host_offer(&c, "http://laptop.tail1ea20e.ts.net:8790");
    assert!(!c.contains_key(HOST_OFFERS_KEY));
    assert_eq!(c.value("version").to_int(), 1);
    assert_eq!(c.value("version"), &Value::Integer(1));
}

#[test]
fn same_computer() {
    assert!(same_host(
        "http://nixos.tail1.ts.net:8790",
        "https://NIXOS.tail1.ts.net"
    ));
    assert!(!same_host(
        "http://nixos.tail1.ts.net",
        "http://laptop.tail1.ts.net"
    ));
    assert!(!same_host("", ""));
}
