//! The single-instance messages (tst_ipc_singleinstance: parseMessages, shareMessageThroughTheSocket's
//! encoding half, openMessageFromTheCommandLine's).

#![allow(clippy::type_complexity)]

mod common;

use brulion_ipc::{
    encode_message, launch_message, open_message, parse_message, share_message, uri_message,
};
use brulion_qtjson::{Object, Value};
use common::obj;

#[test]
fn lines_are_parsed() {
    let rows: &[(&str, &[u8], bool, &str)] = &[
        ("verb", b"activate\n", true, "activate"),
        (
            "verb with json",
            br#"open {"route":{"view":"journal"}}"#,
            true,
            "open",
        ),
        ("future verb", b"state-get {}", true, "state-get"),
        (
            "share",
            "share {\"share\":{\"files\":[{\"path\":\"/home/ą/Łódź.md\"}]}}".as_bytes(),
            true,
            "share",
        ),
        (
            "activate with a token",
            br#"activate {"activationToken":"x"}"#,
            true,
            "activate",
        ),
        ("empty", b"  ", false, ""),
        ("upper case", b"OPEN", false, ""),
        ("not an object", b"open [1,2]", false, ""),
        ("broken json", b"open {\"route\":", false, ""),
        ("binary", b"op\xffen", false, ""),
        ("a space first", b" open {}", true, "open"),
        (
            "trailing line break and spaces",
            b"today  \r\n",
            true,
            "today",
        ),
        ("a digit in the verb", b"open2", false, ""),
        ("a payload that is only space", b"open  ", true, "open"),
    ];
    for (name, line, valid, verb) in rows {
        let message = parse_message(line);
        assert_eq!(message.is_some(), *valid, "{name}");
        if let Some(message) = message {
            assert_eq!(message.verb, *verb, "{name}");
        }
    }
}

#[test]
fn messages_are_encoded() {
    assert_eq!(encode_message("today", &Object::new()), b"today");
    let payload = obj(r#"{"a":"ż"}"#);
    let line = encode_message("open", &payload);
    assert_eq!(line, "open {\"a\":\"ż\"}".as_bytes());
    assert_eq!(parse_message(&line).unwrap().payload, payload);
}

#[test]
fn the_open_message_names_the_route_and_the_notebook() {
    let route = obj(r#"{"view":"page","path":"Żółw.md","line":3}"#);
    let line = open_message(&route, "/home/ala/Notatki");
    assert_eq!(
        line,
        r#"open {"route":{"line":3,"path":"Żółw.md","view":"page"},"vault":"/home/ala/Notatki"}"#
            .as_bytes()
    );
    let message = parse_message(&line).unwrap();
    assert_eq!(message.verb, "open");
    assert_eq!(message.payload.value("route"), &Value::Object(route));
    assert_eq!(
        message.payload.value("vault").to_qstring(),
        "/home/ala/Notatki"
    );
}

#[test]
fn a_launch_carries_its_activation_token() {
    assert_eq!(launch_message("activate", b""), b"activate");
    assert_eq!(launch_message("today", b""), b"today");
    assert_eq!(
        launch_message("activate", b"x-1"),
        br#"activate {"activationToken":"x-1"}"#
    );
    let message = parse_message(&launch_message("activate", b"x-1")).unwrap();
    assert_eq!(message.payload.value("activationToken").to_qstring(), "x-1");
    assert_eq!(
        uri_message("brulion://page/Żółw", b"t1"),
        r#"uri {"activationToken":"t1","uri":"brulion://page/Żółw"}"#.as_bytes()
    );
    assert_eq!(
        uri_message("brulion://today", b""),
        br#"uri {"uri":"brulion://today"}"#
    );
}

#[test]
fn a_share_stays_one_line_whatever_the_paths_hold() {
    // Linux allows a line break in a file name: JSON escapes it, the message stays one line.
    let odd = "/home/ala/Zażółć gęślą\njaźń \"cytat\".md";
    let share = obj(&format!(
        r#"{{"source":"open","files":[{{"path":{},"name":"jaźń.md"}},{{"path":"/tmp/b.txt"}}]}}"#,
        brulion_qtjson::to_json(&Value::from(odd), brulion_qtjson::JsonFormat::Compact)
    ));
    let line = share_message(&share, b"tok_123/ABC");
    assert!(!line.contains(&b'\n'));
    let message = parse_message(&line).unwrap();
    assert_eq!(message.verb, "share");
    assert_eq!(
        message.payload.value("share"),
        &Value::Object(share.clone())
    );
    assert_eq!(
        message.payload.value("activationToken").to_qstring(),
        "tok_123/ABC"
    );
    // No token: no key.
    let bare = parse_message(&share_message(&share, b"")).unwrap();
    assert!(!bare.payload.contains_key("activationToken"));
}

#[test]
fn a_token_is_latin_1() {
    let line = launch_message("activate", b"a\xe9");
    assert_eq!(line, "activate {\"activationToken\":\"aé\"}".as_bytes());
}
