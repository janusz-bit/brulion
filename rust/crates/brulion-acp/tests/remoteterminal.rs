//! `tst_acp_remoteterminal.cpp`: a terminal of a project's thread on another computer — the output
//! kept on the host as a window of absolute offsets, the request that opens one and the size it
//! asks for, and the device's side against a host the test answers by hand. (The C++ waits for its
//! timers with `QTRY_VERIFY`; here the clock moves and `run_timers` runs what is due.)

mod common;

use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::{
    MAX_TERMINAL_COLUMNS, MAX_TERMINAL_INPUT_BYTES, MAX_TERMINAL_ROWS, RemoteTerminal,
    RemoteTerminalOpen, TerminalBacklog, TerminalEvent, TerminalSize, remote_request,
};
use brulion_host::testing::FixedClock;
use brulion_qt::base64;
use brulion_qurl::Url;
use common::{FakeHost, jo, q, test_clock};

fn output(data: &[u8], next: i64, exited: bool, code: i32) -> String {
    let mut s = format!(
        r#"{{"from":{},"data":{},"next":{},"exited":{}"#,
        next - data.len() as i64,
        q(&base64::encode(data)),
        next,
        exited
    );
    if exited {
        s.push_str(&format!(r#","exitCode":{code}"#));
    }
    s.push('}');
    s
}

fn api_error(code: &str, message: &str) -> String {
    format!(
        r#"{{"error":{{"code":{},"message":{}}}}}"#,
        q(code),
        q(message)
    )
}

fn base() -> Url {
    Url::new("https://pi.example.ts.net:8790")
}

struct Rig {
    host: Rc<FakeHost>,
    clock: Arc<FixedClock>,
    t: RemoteTerminal,
}

fn rig() -> Rig {
    let host = FakeHost::new();
    let (clock, handle) = test_clock();
    let t = RemoteTerminal::new(host.handle(), handle, &base(), "bat_x");
    Rig { host, clock, t }
}

fn other_terminal(host: &Rc<FakeHost>) -> (Arc<FixedClock>, RemoteTerminal) {
    let (clock, handle) = test_clock();
    (
        clock.clone(),
        RemoteTerminal::new(host.handle(), handle, &base(), "bat_x"),
    )
}

fn data_of(events: &[TerminalEvent]) -> Vec<u8> {
    let mut out = Vec::new();
    for e in events {
        if let TerminalEvent::DataReceived(b) = e {
            out.extend_from_slice(b);
        }
    }
    out
}

fn failures(events: &[TerminalEvent]) -> Vec<(String, String)> {
    events
        .iter()
        .filter_map(|e| match e {
            TerminalEvent::Failed { why, code } => Some((why.clone(), code.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn backlog_keeps_offsets() {
    let mut log = TerminalBacklog::new(8);
    assert_eq!(log.end(), 0);
    assert!(log.since(0, 100).data.is_empty());
    log.append("zażółć".as_bytes()); // 10 bytes in UTF-8: more than the window
    assert_eq!(log.end(), 10);
    assert_eq!(log.start(), 2);
    // A reader from 0 is behind: it gets what is kept, from where it starts.
    let mut s = log.since(0, 100);
    assert_eq!(s.from, 2);
    assert_eq!(s.data, "zażółć".as_bytes()[2..].to_vec());
    assert_eq!(s.next, 10);
    // One from the middle: the rest, at most `max` bytes of it.
    s = log.since(6, 3);
    assert_eq!(s.from, 6);
    assert_eq!(s.data, "zażółć".as_bytes()[6..9].to_vec());
    assert_eq!(s.next, 9);
    // Ahead of the end (a reader of an older terminal): nothing, from the end.
    s = log.since(50, 100);
    assert_eq!(s.from, 10);
    assert!(s.data.is_empty());
    assert_eq!(s.next, 10);
    log.append(b"ab");
    assert_eq!(log.since(10, 100).data, b"ab".to_vec());
    assert_eq!(log.start(), 4);
    log.append(b"");
    assert_eq!(log.end(), 12);
    // One byte over the window: that one goes.
    let mut edge = TerminalBacklog::new(4);
    edge.append(b"abcde");
    assert_eq!(edge.start(), 1);
    assert_eq!(edge.since(0, 100).data, b"bcde".to_vec());
}

#[test]
fn open_request() {
    // json, valid, columns, rows, worktree
    let rows: Vec<(&str, &str, bool, i32, i32, &str)> = vec![
        ("size", r#"{"columns":100,"rows":30}"#, true, 100, 30, ""),
        (
            "worktree",
            r#"{"columns":80,"rows":24,"worktree":"/home/ala/drzewa/żółw"}"#,
            true,
            80,
            24,
            "/home/ala/drzewa/żółw",
        ),
        ("no size: 80×24", "{}", true, 80, 24, ""),
        ("too wide", r#"{"columns":5000,"rows":30}"#, false, 0, 0, ""),
        ("no rows", r#"{"columns":80,"rows":0}"#, false, 0, 0, ""),
        (
            "text size",
            r#"{"columns":"80","rows":24}"#,
            false,
            0,
            0,
            "",
        ),
        ("rows only, none", r#"{"rows":0}"#, false, 0, 0, ""),
        (
            "a thread without a project",
            r#"{"thread":"2026-11-29-hejo"}"#,
            true,
            80,
            24,
            "",
        ),
        ("thread not a string", r#"{"thread":5}"#, false, 0, 0, ""),
        (
            "worktree not a string",
            r#"{"worktree":5}"#,
            false,
            0,
            0,
            "",
        ),
    ];
    for (name, json, valid, columns, rows_n, worktree) in rows {
        let o = jo(json);
        let open = RemoteTerminalOpen::from_json(&o);
        assert_eq!(open.is_some(), valid, "{name}");
        let Some(open) = open else { continue };
        assert_eq!(open.columns, columns, "{name}");
        assert_eq!(open.rows, rows_n, "{name}");
        assert_eq!(open.worktree, worktree, "{name}");
        assert_eq!(open.thread, o.value("thread").to_qstring(), "{name}");
        assert_eq!(
            RemoteTerminalOpen::from_json(&open.to_json()),
            Some(open),
            "{name}"
        );
    }
}

#[test]
fn size() {
    let rows = [
        ("fine", r#"{"columns":120,"rows":40}"#.to_owned(), true),
        ("smallest", r#"{"columns":1,"rows":1}"#.to_owned(), true),
        (
            "largest",
            format!(r#"{{"columns":{MAX_TERMINAL_COLUMNS},"rows":{MAX_TERMINAL_ROWS}}}"#),
            true,
        ),
        (
            "too tall",
            format!(r#"{{"columns":80,"rows":{}}}"#, MAX_TERMINAL_ROWS + 1),
            false,
        ),
        ("negative", r#"{"columns":-1,"rows":24}"#.to_owned(), false),
        ("missing", r#"{"rows":24}"#.to_owned(), false),
        (
            "fraction",
            r#"{"columns":80.5,"rows":24}"#.to_owned(),
            false,
        ),
    ];
    for (name, json, valid) in rows {
        let size = TerminalSize::from_json(&jo(&json));
        assert_eq!(size.is_some(), valid, "{name}");
        if let Some(size) = size {
            assert_eq!(
                TerminalSize::from_json(&size.to_json()),
                Some(size),
                "{name}"
            );
        }
    }
}

#[test]
fn client_retries_a_host_away() {
    // A host that does not answer for a moment: asked again after a while; what it said read from
    // where the last read ended; the end with its code.
    let Rig { host, clock, t } = rig();
    t.start(
        "zolw",
        &RemoteTerminalOpen {
            worktree: "/drzewa/żółw".to_owned(),
            columns: 90,
            rows: 30,
            thread: String::new(),
        },
    );
    let mut i = host
        .find("POST", "/projects/zolw/terminals")
        .expect("opened");
    assert_eq!(
        host.body_at(i).value("worktree").to_qstring(),
        "/drzewa/żółw"
    );
    assert!(
        host.request_at(i)
            .headers
            .iter()
            .any(|h| h.name == "Authorization" && h.value == "Bearer bat_x")
    );
    host.answer(i, 201, r#"{"terminal":"t_1"}"#);
    assert!(t.is_running());
    assert_eq!(t.id(), "t_1");
    i = host.find("GET", "/terminals/t_1/output").expect("a poll");
    assert_eq!(host.query_at(i).query_item_value("from"), "0");
    host.answer(i, 0, ""); // (no answer)
    t.run_timers();
    assert!(failures(&t.take_events()).is_empty());
    assert!(host.find("GET", "/terminals/t_1/output").is_none());
    clock.advance(1000);
    t.run_timers();
    i = host
        .find("GET", "/terminals/t_1/output")
        .expect("asked again");
    host.answer(i, 503, &api_error("busy", "Busy")); // (its server's error: again too)
    clock.advance(1999);
    t.run_timers();
    assert!(host.find("GET", "/terminals/t_1/output").is_none());
    clock.advance(1);
    t.run_timers();
    i = host.find("GET", "/terminals/t_1/output").expect("again");
    host.answer(i, 200, &output("zażółć".as_bytes(), 10, false, 0));
    let events = t.take_events();
    assert_eq!(data_of(&events), "zażółć".as_bytes());
    i = host.find("GET", "/terminals/t_1/output").unwrap();
    assert_eq!(host.query_at(i).query_item_value("from"), "10");
    host.answer(i, 200, &output(b"koniec", 16, true, 2));
    let events = t.take_events();
    assert_eq!(data_of(&events), b"koniec".to_vec());
    assert!(events.contains(&TerminalEvent::Finished(2)));
    assert!(!t.is_running());
    assert!(!t.write(b"x"));
    assert!(failures(&events).is_empty());
}

#[test]
fn client_loses_a_host_away_too_long() {
    let Rig { host, clock, t } = rig();
    t.set_unreachable_ms(0);
    t.start("zolw", &RemoteTerminalOpen::default());
    host.answer(
        host.find("POST", "/terminals").unwrap(),
        201,
        r#"{"terminal":"t_2"}"#,
    );
    host.answer(host.find("GET", "/output").unwrap(), 0, "");
    clock.advance(1000);
    t.run_timers();
    let i = host.find("GET", "/output").expect("asked again");
    clock.advance(5);
    host.answer(i, 0, "");
    assert_eq!(failures(&t.take_events()).len(), 1);
    assert!(!t.is_running());
    clock.advance(1200);
    t.run_timers();
    assert!(host.find("GET", "/output").is_none()); // (not asked again)
}

#[test]
fn client_ends_unpaired_or_gone() {
    let host = FakeHost::new();
    let (_, t) = other_terminal(&host);
    t.start("zolw", &RemoteTerminalOpen::default());
    host.answer(
        host.find("POST", "/terminals").unwrap(),
        201,
        r#"{"terminal":"t_3"}"#,
    );
    host.answer(
        host.find("GET", "/output").unwrap(),
        401,
        &api_error("unauthorized", "Not paired"),
    );
    let failed = failures(&t.take_events());
    assert_eq!(failed.len(), 1);
    assert!(failed[0].0.contains("not paired"));
    assert_eq!(failed[0].1, "unauthorized");

    // An older host (no terminals): refused at once, its code told.
    let (_, old) = other_terminal(&host);
    old.start("zolw", &RemoteTerminalOpen::default());
    host.answer(
        host.find("POST", "/terminals").unwrap(),
        404,
        &api_error("not_found", "Not found"),
    );
    let refused = failures(&old.take_events());
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].1, "not_found");
    assert!(!old.is_running());
    // A host that names no terminal.
    let (_, odd) = other_terminal(&host);
    odd.start("zolw", &RemoteTerminalOpen::default());
    host.answer(host.find("POST", "/terminals").unwrap(), 201, "{}");
    assert_eq!(failures(&odd.take_events()).len(), 1);
}

#[test]
fn client_edges() {
    let host = FakeHost::new();
    // Started once; stopped before the host answered: nothing more, not even its start.
    let (_, early) = other_terminal(&host);
    early.start("zolw", &RemoteTerminalOpen::default());
    early.start("zolw", &RemoteTerminalOpen::default());
    assert_eq!(host.pending_len(), 1);
    early.stop();
    host.answer(0, 201, r#"{"terminal":"t_9"}"#);
    assert!(early.take_events().is_empty());
    assert_eq!(host.pending_len(), 0);
    early.start("zolw", &RemoteTerminalOpen::default()); // (stopped: never again)
    assert_eq!(host.pending_len(), 0);
    // Refused: no input taken.
    let (_, refused) = other_terminal(&host);
    refused.start("zolw", &RemoteTerminalOpen::default());
    host.answer(0, 404, &api_error("unknown_project", "No project zolw"));
    assert!(!refused.write(b"x"));

    // Running: input and a size sent at once; exactly a piece's bytes are one request; nothing for
    // nothing; input after a 409 starts afresh.
    let (clock, t) = other_terminal(&host);
    t.set_retry_delays(&[50, 80]);
    t.start("zolw", &RemoteTerminalOpen::default());
    host.answer(0, 201, r#"{"terminal":"t_5"}"#);
    let mut i = host.find("GET", "/output").unwrap();
    assert_eq!(
        host.request_at(i).timeout_ms, // (beyond the host's wait)
        remote_request("GET", &base(), "x", "", None).timeout_ms + 25 * 1000
    );
    assert!(t.write(&vec![b'z'; MAX_TERMINAL_INPUT_BYTES]));
    i = host.find("POST", "/input").unwrap();
    host.answer(i, 204, "");
    assert!(host.find("POST", "/input").is_none());
    assert!(t.write(b""));
    assert!(host.find("POST", "/input").is_none());
    t.resize(81, 25);
    assert!(host.find("POST", "/resize").is_some());
    host.answer(host.find("POST", "/resize").unwrap(), 204, "");
    assert!(t.write(b"stare"));
    assert!(t.write(b"starsze"));
    host.answer(
        host.find("POST", "/input").unwrap(),
        409,
        &api_error("terminal_ended", "Ended"),
    );
    assert!(t.write(b"nowe"));
    i = host.find("POST", "/input").unwrap();
    assert_eq!(
        base64::decode_lenient(host.body_at(i).value("data").to_qstring().as_bytes()),
        b"nowe".to_vec()
    );
    host.answer(i, 204, "");
    // Failures counted again after an answer: the first wait again (not the long last one), the
    // time away too (not lost for the failures before it).
    t.set_retry_delays(&[50, 60, 10000]);
    t.set_unreachable_ms(300);
    for wait in [50, 60] {
        host.answer(host.find("GET", "/output").unwrap(), 0, "");
        clock.advance(wait);
        t.run_timers();
        assert!(host.find("GET", "/output").is_some());
    }
    clock.advance(400);
    host.answer(
        host.find("GET", "/output").unwrap(),
        200,
        &output(b"a", 1, false, 0),
    );
    host.answer(host.find("GET", "/output").unwrap(), 0, "");
    assert!(failures(&t.take_events()).is_empty());
    clock.advance(50);
    t.run_timers();
    assert!(host.find("GET", "/output").is_some());
    t.set_unreachable_ms(15 * 60 * 1000);
    // Stopped by whoever took the bytes: the answer's end is never told (the C++ sends no next
    // poll either; here it is on its way when the events are taken, and its answer is dropped).
    host.answer(
        host.find("GET", "/output").unwrap(),
        200,
        &output(b"b", 2, true, 0),
    );
    assert_eq!(host.find("GET", "/output"), None);
    t.stop();
    assert!(!t.is_running());
    // More failures than waits: the last one repeats.
    let (clock, stubborn) = other_terminal(&host);
    stubborn.set_retry_delays(&[20, 30]);
    stubborn.start("zolw", &RemoteTerminalOpen::default());
    host.answer(
        host.find("POST", "/terminals").unwrap(),
        201,
        r#"{"terminal":"t_10"}"#,
    );
    for wait in [20, 30, 30, 30] {
        host.answer(host.find("GET", "/terminals/t_10/output").unwrap(), 0, "");
        clock.advance(wait - 1);
        stubborn.run_timers();
        assert!(host.find("GET", "/terminals/t_10/output").is_none());
        clock.advance(1);
        stubborn.run_timers();
        assert!(host.find("GET", "/terminals/t_10/output").is_some());
    }
    stubborn.stop();
    // Stopped while a failed poll waits: not asked again.
    let (clock, waiting) = other_terminal(&host);
    waiting.set_retry_delays(&[30]);
    waiting.start("zolw", &RemoteTerminalOpen::default());
    host.answer(
        host.find("POST", "/terminals").unwrap(),
        201,
        r#"{"terminal":"t_7"}"#,
    );
    host.answer(host.find("GET", "/terminals/t_7/output").unwrap(), 0, "");
    waiting.stop();
    clock.advance(150);
    waiting.run_timers();
    assert!(host.find("GET", "/terminals/t_7/output").is_none());
    // Gone while it runs: hung up on there.
    {
        let (_, gone) = other_terminal(&host);
        gone.start("zolw", &RemoteTerminalOpen::default());
        host.answer(
            host.find("POST", "/terminals").unwrap(),
            201,
            r#"{"terminal":"t_8"}"#,
        );
    }
    assert!(host.find("DELETE", "/terminals/t_8").is_some());
    host.clear_pending();
    let (_, ended) = other_terminal(&host);
    ended.start("zolw", &RemoteTerminalOpen::default());
    host.answer(
        host.find("POST", "/terminals").unwrap(),
        201,
        r#"{"terminal":"t_6"}"#,
    );
    host.answer(
        host.find("GET", "/terminals/t_6/output").unwrap(),
        200,
        r#"{"next":0,"exited":true}"#,
    );
    assert!(ended.take_events().contains(&TerminalEvent::Finished(-1)));
}

#[test]
fn client_input_and_size() {
    // Input in order and in pieces, again after a failure, dropped after the program's end; only
    // the newest size sent once one is on its way.
    let Rig { host, clock, t } = rig();
    let big = vec![b'a'; MAX_TERMINAL_INPUT_BYTES + 10];
    assert!(t.write(&big));
    t.resize(100, 40);
    t.start("zolw", &RemoteTerminalOpen::default());
    host.answer(
        host.find("POST", "/terminals").unwrap(),
        201,
        r#"{"terminal":"t_4"}"#,
    );
    let piece = |host: &FakeHost, i: usize| {
        base64::decode_lenient(host.body_at(i).value("data").to_qstring().as_bytes())
    };
    let mut i = host.find("POST", "/input").unwrap();
    assert_eq!(piece(&host, i).len(), MAX_TERMINAL_INPUT_BYTES);
    assert_eq!(host.find("POST", "/input"), Some(i)); // (one at a time)
    host.answer(i, 500, &api_error("x", "x"));
    clock.advance(1000);
    t.run_timers();
    i = host.find("POST", "/input").expect("again");
    assert_eq!(piece(&host, i).len(), MAX_TERMINAL_INPUT_BYTES);
    host.answer(i, 204, "");
    i = host.find("POST", "/input").unwrap();
    assert_eq!(piece(&host, i), vec![b'a'; 10]);
    assert!(t.write(b"b"));
    host.answer(i, 409, &api_error("terminal_ended", "Ended")); // (the rest dropped)
    assert!(host.find("POST", "/input").is_none());
    // Sizes.
    i = host.find("POST", "/resize").unwrap();
    assert_eq!(
        TerminalSize::from_json(&host.body_at(i)),
        Some(TerminalSize {
            columns: 100,
            rows: 40
        })
    );
    t.resize(120, 50);
    t.resize(130, 60);
    t.resize(130, 60);
    assert_eq!(host.find("POST", "/resize"), Some(i)); // (one on its way)
    host.answer(i, 204, "");
    i = host.find("POST", "/resize").unwrap();
    assert_eq!(
        TerminalSize::from_json(&host.body_at(i)),
        Some(TerminalSize {
            columns: 130,
            rows: 60
        })
    );
    t.resize(5000, 0); // (clamped)
    host.answer(i, 500, &api_error("x", "x"));
    clock.advance(2000); // (the second failure in a row: the second wait)
    t.run_timers();
    i = host.find("POST", "/resize").expect("again");
    assert_eq!(
        TerminalSize::from_json(&host.body_at(i)),
        Some(TerminalSize {
            columns: MAX_TERMINAL_COLUMNS,
            rows: 1
        })
    );
    host.answer(i, 204, "");
    t.resize(0, 10);
    i = host.find("POST", "/resize").unwrap();
    assert_eq!(
        TerminalSize::from_json(&host.body_at(i)),
        Some(TerminalSize {
            columns: 1,
            rows: 10
        })
    );
    host.answer(i, 204, "");
    assert!(failures(&t.take_events()).is_empty());
    // Stopped: DELETE there, and nothing more is heard.
    t.stop();
    assert!(host.find("DELETE", "/terminals/t_4").is_some());
    assert!(!t.write(b"c"));
    host.answer(
        host.find("GET", "/output").unwrap(),
        200,
        &output(b"po", 2, false, 0),
    );
    assert!(data_of(&t.take_events()).is_empty());
    assert!(failures(&t.take_events()).is_empty());
}
