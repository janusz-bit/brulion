//! Where the Rust gives another result than the C++ (listed in the crate's documentation and in
//! docs/RUST.md), each pinned here.

mod common;

use brulion_acp::isotime::{iso_ms, parse_iso_ms};
use brulion_acp::{CLOSED_CODE, Connection, RemoteDevice, default_worktrees_root, remote_request};
use brulion_qtjson::Value;
use brulion_qurl::Url;
use common::{Agent, input, j, jo, s};

#[test]
fn options_asked_for_are_set_in_the_order_of_their_ids() {
    // (The C++'s `QHash` has no order: a conversation's wanted options were set in any.)
    let mut agent = Agent::new();
    let mut turn = input("p", "p");
    turn.config.insert("model".to_owned(), Value::from("opus"));
    turn.config.insert("fast".to_owned(), Value::Bool(false));
    agent.client.prompt("k", turn);
    agent.initialize("");
    let request = agent.last("session/new");
    agent.reply(
        &request,
        j(r#"{"sessionId":"s","configOptions":[
            {"id":"model","type":"select","currentValue":"sonnet","options":[{"value":"sonnet"},{"value":"opus"}]},
            {"id":"fast","type":"boolean","currentValue":true}]}"#),
    );
    assert_eq!(s(&agent.last_sent(), "params.configId"), "fast");
    let set = agent.last_sent();
    agent.reply(&set, j("{}"));
    assert_eq!(s(&agent.last_sent(), "params.configId"), "model");
}

#[test]
fn requests_waiting_when_the_connection_closes_fail_in_the_order_of_their_ids() {
    let mut c: Connection<&str> = Connection::new(Box::new(|_| {}));
    c.request("a", &jo("{}"), "first");
    c.request("b", &jo("{}"), "second");
    c.request("c", &jo("{}"), "third");
    let failed = c.close("gone");
    let tags: Vec<&str> = failed.iter().map(|(t, _)| *t).collect();
    assert_eq!(tags, vec!["first", "second", "third"]);
    assert!(failed.iter().all(|(_, e)| e.code == CLOSED_CODE));
}

#[test]
fn a_request_carries_its_address_as_the_encoded_text() {
    // (The C++'s `HttpRequest::url` is a `QUrl`; the host's `HttpRequest` has the text.)
    let base = Url::new("https://agent.example.pl/brulion");
    let r = remote_request("GET", &base, "sessions/sesja ą 1/turn?wait=5", "tok", None);
    assert_eq!(
        r.url,
        "https://agent.example.pl/brulion/acp/v1/sessions/sesja%20%C4%85%201/turn?wait=5"
    );
    assert_eq!(r.timeout_ms, 30_000);
    // A device's address names it in the query of a GET, in the body of a POST.
    let device = brulion_acp::device_address(&base, "dev_1");
    let r = remote_request("GET", &device, "chats?since=1", "tok", None);
    assert_eq!(
        r.url,
        "https://agent.example.pl/brulion/acp/v1/chats?since=1&device=dev_1"
    );
}

#[test]
fn a_time_without_a_zone_is_utc() {
    // (The C++ reads it as local time and converts it: this crate reads no system zone.)
    let d = RemoteDevice::from_json(&jo(r#"{"id":"d","lastSeen":"2026-11-30T21:30:00"}"#)).unwrap();
    let z =
        RemoteDevice::from_json(&jo(r#"{"id":"d","lastSeen":"2026-11-30T21:30:00Z"}"#)).unwrap();
    let plus = RemoteDevice::from_json(&jo(r#"{"id":"d","lastSeen":"2026-11-30T22:30:00+01:00"}"#))
        .unwrap();
    assert_eq!(d.last_seen, z.last_seen);
    assert_eq!(plus.last_seen, z.last_seen);
    assert_eq!(iso_ms(z.last_seen.unwrap()), "2026-11-30T21:30:00.000Z");
    assert_eq!(parse_iso_ms("1970-01-01T00:00:00.250Z"), Some(250));
    assert_eq!(parse_iso_ms("nie data"), None);
    assert_eq!(iso_ms(-1), "1969-12-31T23:59:59.999Z");
}

#[test]
fn the_default_worktrees_root_is_under_the_home_folder() {
    assert!(default_worktrees_root().ends_with("/.brulion/worktrees"));
}
