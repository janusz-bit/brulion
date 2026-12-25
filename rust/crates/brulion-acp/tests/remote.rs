//! `tst_acp_remote.cpp`: the Agent Client Protocol to an agent on another computer, this side — the
//! host's address and pairing codes as typed, its answers and errors read, and `RemoteStream`
//! against a host the test plays. (The C++'s `QTRY_VERIFY`s wait for its timers; here the clock
//! moves and `run_timers` runs what is due.)

mod common;

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use brulion_acp::{
    End, REMOTE_MAX_BATCH, REMOTE_MAX_BATCH_BYTES, RemoteError, RemoteErrorKind, RemoteInfo,
    RemotePairing, RemoteStream, RemoteTurn, RemoteTurnState, StreamEvent, answer_remote_question,
    fetch_remote_info, normalize_pairing_code, normalize_remote_base, pair_remote, read_permission,
    remote_error_of, remote_url,
};
use brulion_host::testing::FixedClock;
use brulion_host::{HttpError, HttpResponse, HttpResult};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_qurl::Url;
use common::{FakeHost, error_response, j, jo, json_response, offline, q, test_clock};

fn m_base() -> Url {
    Url::new("https://agent.example.pl/brulion")
}

fn compact(o: &Object) -> String {
    to_json(&Value::Object(o.clone()), JsonFormat::Compact)
}

/// A stream started: POST streams answered.
fn started(host: &Rc<FakeHost>) -> (RemoteStream, Arc<FixedClock>) {
    let (clock, handle) = test_clock();
    let stream = RemoteStream::new(host.handle(), handle, &m_base(), "bat_token", "claude");
    stream.set_retry_delays(&[10]);
    stream.start();
    let open = host.take("streams").expect("the stream is opened");
    (open.done)(json_response(
        201,
        r#"{"stream":"s_ABC","root":"/var/lib/brulion-agent/Notatki"}"#,
    ));
    (stream, clock)
}

fn message(id: i32, method: &str) -> Object {
    jo(&format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":{},"params":{{}}}}"#,
        q(method)
    ))
}

fn line(o: &Object) -> Vec<u8> {
    let mut bytes = compact(o).into_bytes();
    bytes.push(b'\n');
    bytes
}

fn received(messages: &[(i64, Object)], closed: bool, why: &str) -> String {
    let list: Vec<String> = messages
        .iter()
        .map(|(seq, m)| format!(r#"{{"seq":{seq},"message":{}}}"#, compact(m)))
        .collect();
    let mut s = format!(r#"{{"messages":[{}],"closed":{closed}"#, list.join(","));
    if !why.is_empty() {
        s.push_str(&format!(r#","why":{}"#, q(why)));
    }
    s.push('}');
    s
}

fn events_of(stream: &RemoteStream) -> Vec<StreamEvent> {
    stream.take_events()
}

#[test]
fn addresses() {
    let rows = [
        ("a name", "agent.example.pl", "https://agent.example.pl"),
        (
            "https with a slash",
            "https://agent.example.pl/",
            "https://agent.example.pl",
        ),
        (
            "a path",
            "https://example.pl/brulion/",
            "https://example.pl/brulion",
        ),
        (
            "the API pasted",
            "https://agent.example.pl/acp/v1/info",
            "https://agent.example.pl",
        ),
        (
            "http on a port",
            "http://127.0.0.1:8790",
            "http://127.0.0.1:8790",
        ),
        (
            "spaces around",
            "  agent.ts.example.pl  ",
            "https://agent.ts.example.pl",
        ),
        ("empty", "", ""),
        ("another scheme", "ftp://agent.example.pl", ""),
        ("user info", "https://jan:hasło@agent.example.pl", ""),
        ("a query", "https://agent.example.pl/?x=1", ""),
        ("no host", "https://", ""),
    ];
    for (name, typed, base) in rows {
        assert_eq!(
            normalize_remote_base(typed).to_display_string(),
            base,
            "{name}"
        );
    }
}

#[test]
fn endpoints() {
    assert_eq!(
        remote_url(&Url::new("https://agent.example.pl"), "info").to_display_string(),
        "https://agent.example.pl/acp/v1/info"
    );
    assert_eq!(
        remote_url(&Url::new("https://example.pl/brulion/"), "streams/s_1/send")
            .to_display_string(),
        "https://example.pl/brulion/acp/v1/streams/s_1/send"
    );
    assert_eq!(
        remote_url(
            &Url::new("https://example.pl"),
            "streams/s_1/receive?after=3&wait=25"
        )
        .to_display_string(),
        "https://example.pl/acp/v1/streams/s_1/receive?after=3&wait=25"
    );
}

#[test]
fn pairing_codes() {
    let rows = [
        ("as shown", "K7QM-2XRP", "K7QM2XRP"),
        ("lower case, spaces", " k7qm 2xrp ", "K7QM2XRP"),
        ("a dash of a keyboard", "K7QM–2XRP", "K7QM2XRP"),
        ("empty", "", ""),
    ];
    for (name, typed, code) in rows {
        assert_eq!(normalize_pairing_code(typed), code, "{name}");
    }
}

#[test]
fn info() {
    let info = RemoteInfo::from_json(&jo(
        r#"{"protocol":1,"version":"0.27.0","host":"raspberry-pi-4","root":"/var/lib/brulion-agent/Notatki",
            "tools":true,"agents":[{"id":"claude","name":"Claude Code","command":"claude-agent-acp"},
            {"id":"bez-nazwy"},{"name":"no id: left out"}],"sync":{"enabled":true,"ok":true}}"#,
    ))
    .expect("info");
    assert_eq!(info.protocol, 1);
    assert_eq!(info.host, "raspberry-pi-4");
    assert_eq!(info.root, "/var/lib/brulion-agent/Notatki");
    assert!(info.tools);
    assert_eq!(info.agents.len(), 2);
    assert_eq!(info.agents[0].id, "claude");
    assert_eq!(info.agents[0].name, "Claude Code");
    assert_eq!(info.agents[0].command, "claude-agent-acp");
    assert_eq!(info.agents[1].name, "bez-nazwy");
    assert!(info.sync.value("enabled").to_bool());
    assert!(info.features.is_empty()); // (an older host names none)
    assert!(RemoteInfo::from_json(&jo(r#"{"root":"/x"}"#)).is_none());
    // A newer host: its features, each once, none empty or absurdly long.
    let newer = RemoteInfo::from_json(&jo(&format!(
        r#"{{"protocol":1,"features":["app","app","",{},7,"przyszłość"]}}"#,
        q(&"x".repeat(500))
    )))
    .expect("newer");
    assert_eq!(newer.features, vec!["app", "przyszłość"]);
}

#[test]
fn features() {
    // The device answers the app's calls: its stream's request says so, and the host takes it.
    let host = FakeHost::new();
    let (_, handle) = test_clock();
    let stream = RemoteStream::new(host.handle(), handle, &m_base(), "bat_token", "claude");
    stream.set_features(&["app".to_owned()]);
    stream.start();
    let open = host.take("streams").expect("open");
    assert_eq!(open.body().value("agent").to_qstring(), "claude");
    assert_eq!(
        open.body().value("features").to_array(),
        j(r#"["app"]"#).to_array()
    );
    assert!(stream.host_features().is_empty()); // (nothing known before the answer)
    // (A host that names more than it was asked for: only what was asked counts.)
    (open.done)(json_response(
        201,
        r#"{"stream":"s_1","root":"/r","features":["app","inne","app"]}"#,
    ));
    let started = events_of(&stream)
        .into_iter()
        .filter(|e| matches!(e, StreamEvent::Started { .. }))
        .count();
    assert_eq!(started, 1);
    assert_eq!(stream.host_features(), vec!["app"]);

    // An older host answers without features: the device knows it tunnels nothing.
    let old = FakeHost::new();
    let (_, handle) = test_clock();
    let second = RemoteStream::new(old.handle(), handle, &m_base(), "bat_token", "claude");
    second.set_features(&["app".to_owned()]);
    second.start();
    (old.take("streams").unwrap().done)(json_response(201, r#"{"stream":"s_2","root":"/r"}"#));
    assert!(second.is_started());
    assert!(second.host_features().is_empty());

    // A device that asks for nothing names no features (as before).
    let plain = FakeHost::new();
    let (_, handle) = test_clock();
    let third = RemoteStream::new(plain.handle(), handle, &m_base(), "bat_token", "claude");
    third.start();
    let request = plain.take("streams").unwrap();
    assert!(!request.body().contains_key("features"));
    (request.done)(json_response(
        201,
        r#"{"stream":"s_3","root":"/r","features":["app"]}"#,
    ));
    assert!(third.host_features().is_empty());
}

#[test]
fn errors() {
    let mut e = remote_error_of(&offline(), None);
    assert_eq!(e.kind, RemoteErrorKind::Network);
    assert_eq!(e.detail, "Network unreachable");
    e = remote_error_of(
        &error_response(401, "unauthorized", "This device is not paired (any more)"),
        None,
    );
    assert_eq!(e.kind, RemoteErrorKind::Unauthorized);
    assert_eq!(e.code, "unauthorized");
    e = remote_error_of(
        &error_response(403, "bad_code", "That is not the pairing code"),
        None,
    );
    assert_eq!(e.kind, RemoteErrorKind::Refused);
    assert_eq!(e.detail, "That is not the pairing code");
    e = remote_error_of(&error_response(502, "", ""), None);
    assert_eq!(e.kind, RemoteErrorKind::Server);
    assert_eq!(e.detail, "HTTP 502");
    let html: HttpResult = Ok(HttpResponse {
        status: 200,
        body: b"<html>a captive portal</html>".to_vec(),
        ..HttpResponse::default()
    });
    assert_eq!(
        remote_error_of(&html, None).kind,
        RemoteErrorKind::Malformed
    );
    let mut o = Object::new();
    e = remote_error_of(&json_response(200, r#"{"received":3}"#), Some(&mut o));
    assert!(!e.failed());
    assert_eq!(o.value("received").to_int(), 3);
    // Pinned (not in the C++ suite): no answer in time and a cancelled request.
    assert_eq!(
        remote_error_of(&Err(HttpError::Timeout), None).detail,
        "no answer in time"
    );
    assert_eq!(
        remote_error_of(&Err(HttpError::Cancelled), None).detail,
        "no answer"
    );
}

type Slot<T> = Arc<Mutex<Option<T>>>;

#[test]
fn turn_question() {
    // A turn whose question waits for this device: the question read back as the agent asked it.
    let call = r#"{"toolCallId":"w1","title":"Write Zakupy.md","content":[{"type":"diff","path":"Zakupy.md",
        "oldText":"- chleb\n","newText":"- chleb\n- żółty ser\n"}]}"#;
    let options = r#"[{"optionId":"allow","name":"Zezwól","kind":"allow_once"},
        {"optionId":"reject","name":"Odrzuć","kind":"reject_once"}]"#;
    let running = jo(&format!(
        r#"{{"session":"sesja-1","turn":"tura-1","state":"running","text":"Sprawdzam…","asking":true,
            "question":{{"id":"s:perm-7","toolCall":{call},"options":{options}}}}}"#
    ));
    let turn = RemoteTurn::from_json(&running).expect("a turn");
    assert!(turn.asking);
    assert_eq!(turn.question.id, "s:perm-7");
    let permission = read_permission(
        &turn.question.request,
        &Default::default(),
        &Default::default(),
    )
    .expect("a question");
    assert_eq!(permission.title, "Write Zakupy.md");
    assert_eq!(permission.options.len(), 2);
    assert_eq!(permission.options[0].name, "Zezwól");
    assert_eq!(permission.diffs.len(), 1);
    assert_eq!(permission.diffs[0].new_text, "- chleb\n- żółty ser\n");
    // An older host: asking, no question kept (it answers "cancelled"); one without an id, or a
    // turn that ended, carries none either.
    let mut old = running.clone();
    old.remove("question");
    let t = RemoteTurn::from_json(&old).unwrap();
    assert!(t.asking && t.question.is_empty());
    let mut no_id = running.clone();
    no_id.insert(
        "question",
        jo(&format!(r#"{{"toolCall":{call},"options":{options}}}"#)),
    );
    assert!(RemoteTurn::from_json(&no_id).unwrap().question.is_empty());
    let mut ended = running.clone();
    ended.insert("state", "done");
    assert!(RemoteTurn::from_json(&ended).unwrap().question.is_empty());

    // Answered there: POST sessions/<id>/turn {question, optionId}, the turn as it is then.
    let host = FakeHost::new();
    let after: Slot<(RemoteTurn, RemoteError)> = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&after);
    answer_remote_question(
        &*host,
        &m_base(),
        "bat_xyz",
        "sesja ą 1",
        "s:perm-7",
        "allow",
        Box::new(move |t, e| *sink.lock().unwrap() = Some((t, e))),
    );
    let post = host.take("/turn").expect("a post");
    assert_eq!(post.request.method, "POST");
    assert!(
        post.url()
            .path_decoded()
            .ends_with("/acp/v1/sessions/sesja ą 1/turn"),
        "{}",
        post.request.url
    );
    assert_eq!(post.body().value("question").to_qstring(), "s:perm-7");
    assert_eq!(post.body().value("optionId").to_qstring(), "allow");
    let mut going = running.clone();
    going.insert("asking", false);
    going.remove("question");
    (post.done)(json_response(200, &compact(&going)));
    let (turn, error) = after.lock().unwrap().take().expect("done");
    assert!(!error.failed());
    assert_eq!(turn.state, RemoteTurnState::Running);
    assert!(turn.question.is_empty());
    // A question that waits no more (answered, or it waited too long there).
    let sink = Arc::clone(&after);
    answer_remote_question(
        &*host,
        &m_base(),
        "bat_xyz",
        "sesja-1",
        "s:perm-7",
        "",
        Box::new(move |t, e| *sink.lock().unwrap() = Some((t, e))),
    );
    let post = host.take("/turn").expect("a post");
    assert_eq!(post.body().value("optionId").to_qstring(), ""); // (declined: "cancelled")
    (post.done)(error_response(
        404,
        "no_question",
        "That question does not wait any more",
    ));
    let (_, error) = after.lock().unwrap().take().expect("done");
    assert_eq!(error.kind, RemoteErrorKind::Refused);
    assert_eq!(error.status, 404);
    assert_eq!(error.code, "no_question");
}

#[test]
fn pair_and_info() {
    let host = FakeHost::new();
    let paired: Slot<(RemotePairing, RemoteError)> = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&paired);
    pair_remote(
        &*host,
        &m_base(),
        "k7qm-2xrp",
        "Pixel 9 Pro",
        Box::new(move |p, e| *sink.lock().unwrap() = Some((p, e))),
    );
    let pair = host.take("pair").expect("a pair request");
    assert_eq!(pair.request.method, "POST");
    assert_eq!(
        pair.url().to_display_string(),
        "https://agent.example.pl/brulion/acp/v1/pair"
    );
    assert_eq!(pair.body().value("code").to_qstring(), "K7QM2XRP");
    assert_eq!(pair.body().value("device").to_qstring(), "Pixel 9 Pro");
    assert!(
        pair.request
            .headers
            .iter()
            .all(|h| h.name != "Authorization")
    );
    (pair.done)(json_response(
        200,
        r#"{"token":"bat_xyz","device":{"id":"dev_1","name":"Pixel 9 Pro"}}"#,
    ));
    let (paired, error) = paired.lock().unwrap().take().expect("paired");
    assert!(!error.failed());
    assert_eq!(paired.token, "bat_xyz");
    assert_eq!(paired.device_id, "dev_1");

    let info: Slot<(RemoteInfo, RemoteError)> = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&info);
    fetch_remote_info(
        &*host,
        &m_base(),
        &paired.token,
        Box::new(move |i, e| *sink.lock().unwrap() = Some((i, e))),
    );
    let got = host.take("info").expect("an info request");
    assert!(
        got.request
            .headers
            .iter()
            .any(|h| h.name == "Authorization" && h.value == "Bearer bat_xyz")
    );
    (got.done)(json_response(200, r#"{"protocol":2,"root":"/x"}"#));
    let (_, error) = info.lock().unwrap().take().expect("info");
    assert_eq!(error.kind, RemoteErrorKind::Version); // (a newer host this side cannot speak to)
    assert_eq!(error.detail, "2");
}

#[test]
fn conversation() {
    let host = FakeHost::new();
    let (_, handle) = test_clock();
    let stream = RemoteStream::new(host.handle(), handle, &m_base(), "bat_token", "claude");
    // Lines written before the agent runs wait for it.
    stream.write(&line(&message(1, "initialize")));
    stream.start();
    stream.write(&line(&message(2, "session/new")));
    assert_eq!(host.pending_len(), 1);
    let open = host.take("streams").unwrap();
    assert_eq!(open.body().value("agent").to_qstring(), "claude");
    (open.done)(json_response(
        201,
        r#"{"stream":"s_ABC","root":"/srv/Notatki"}"#,
    ));
    let events = events_of(&stream);
    assert_eq!(
        events,
        vec![StreamEvent::Started {
            root: "/srv/Notatki".to_owned()
        }]
    );
    assert_eq!(stream.root(), "/srv/Notatki");

    // Both lines in one batch, in order, from 0; a receive waits meanwhile.
    let mut send = host.take("s_ABC/send").expect("a batch");
    assert_eq!(send.body().value("from").to_int(), 0);
    let sent = send.body().value("messages").to_array();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].get("method").to_qstring(), "initialize");
    assert_eq!(sent[1].get("method").to_qstring(), "session/new");
    let mut poll = host.take("s_ABC/receive").expect("a poll");
    assert_eq!(poll.query().query_item_value("after"), "0");
    assert_eq!(poll.query().query_item_value("wait"), "25");
    assert!(poll.request.timeout_ms > 25_000);

    // One more line while the batch is on its way: it goes after the batch's answer.
    stream.write(&line(&message(3, "session/prompt")));
    assert!(!host.waiting("send"));
    (send.done)(json_response(200, r#"{"received":2}"#));
    send = host.take("s_ABC/send").expect("the next batch");
    assert_eq!(send.body().value("from").to_int(), 2);
    assert_eq!(send.body().value("messages").to_array().len(), 1);
    (send.done)(json_response(200, r#"{"received":3}"#));

    // The agent's messages, whole lines in order; one heard again (the same seq) is left out.
    let answer = jo(r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#);
    let update =
        jo(r#"{"jsonrpc":"2.0","method":"session/update","params":{"text":"Zażółć gęślą jaźń"}}"#);
    (poll.done)(json_response(
        200,
        &received(&[(1, answer.clone()), (2, update.clone())], false, ""),
    ));
    let mut expected = line(&answer);
    expected.extend(line(&update));
    assert_eq!(
        events_of(&stream),
        vec![StreamEvent::Received { bytes: expected }]
    );
    poll = host.take("s_ABC/receive").expect("the next poll");
    assert_eq!(poll.query().query_item_value("after"), "2");
    (poll.done)(json_response(
        200,
        &received(&[(2, update.clone()), (3, answer.clone())], false, ""),
    ));
    assert_eq!(
        events_of(&stream),
        vec![StreamEvent::Received {
            bytes: line(&answer)
        }]
    );

    // The agent ends on the host: what it said last, then the end.
    poll = host.take("s_ABC/receive").expect("the next poll");
    (poll.done)(json_response(
        200,
        &received(
            &[(4, update.clone())],
            true,
            "it ended with code 3: fake agent: koniec",
        ),
    ));
    let events = events_of(&stream);
    assert_eq!(events.len(), 2);
    assert!(matches!(events[0], StreamEvent::Received { .. }));
    assert_eq!(
        events[1],
        StreamEvent::Ended {
            why: End::AgentEnded,
            detail: "it ended with code 3: fake agent: koniec".to_owned(),
            code: String::new()
        }
    );
    assert!(stream.is_ended());
    assert_eq!(host.pending_len(), 0);
    stream.write(&line(&message(9, "session/prompt"))); // (nothing more goes)
    stream.run_timers();
    assert_eq!(host.pending_len(), 0);
}

#[test]
fn batch_sent_again() {
    let host = FakeHost::new();
    let (stream, clock) = started(&host);
    for i in 1..=3 {
        stream.write(&line(&message(i, "m")));
    }
    assert!(!host.waiting("send")); // (once the host runs its timers: all in one batch)
    stream.run_timers();
    assert!(host.waiting("send"));
    let mut send = host.take("send").unwrap();
    assert_eq!(send.body().value("messages").to_array().len(), 3);
    // The answer is lost: the same batch again, from the same place.
    (send.done)(offline());
    clock.advance(10);
    stream.run_timers();
    assert!(host.waiting("send"));
    send = host.take("send").unwrap();
    assert_eq!(send.body().value("from").to_int(), 0);
    assert_eq!(send.body().value("messages").to_array().len(), 3);
    // The host had two of them (the lost answer's batch reached it in part): only the third again.
    (send.done)(json_response(200, r#"{"received":2}"#));
    send = host.take("send").expect("the rest");
    assert_eq!(send.body().value("from").to_int(), 2);
    let rest = send.body().value("messages").to_array();
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].get("id").to_int(), 3);
    (send.done)(json_response(200, r#"{"received":3}"#));
    assert!(!host.waiting("send"));
}

/// A host that answers at once and with nothing is not asked at full speed; one that waited, or has
/// something to say, is asked at once.
#[test]
fn hasty_host() {
    let host = FakeHost::new();
    let (stream, clock) = started(&host);
    let poll = host.take("receive").expect("it is asked");
    (poll.done)(json_response(200, &received(&[], false, "")));
    stream.run_timers();
    assert!(!host.waiting("receive"));
    clock.advance(999);
    stream.run_timers();
    assert!(!host.waiting("receive"));
    clock.advance(1);
    stream.run_timers();
    let poll = host.take("receive").expect("after a second");
    (poll.done)(json_response(
        200,
        &received(&[(1, message(1, "m"))], false, ""),
    ));
    let poll = host.take("receive").expect("at once: it said something");
    clock.advance(25_000);
    (poll.done)(json_response(200, &received(&[], false, "")));
    assert!(host.waiting("receive"), "at once: it waited");

    // It takes nothing of what it is sent.
    stream.write(&line(&message(1, "żółw")));
    stream.run_timers();
    let send = host.take("send").expect("the message");
    (send.done)(json_response(200, r#"{"received":0}"#));
    stream.run_timers();
    assert!(!host.waiting("send"));
    // (What is written meanwhile waits with it.)
    stream.write(&line(&message(2, "m")));
    stream.run_timers();
    assert!(!host.waiting("send"));
    clock.advance(1000);
    stream.run_timers();
    let send = host.take("send").expect("after a second");
    assert_eq!(send.body().value("from").to_int(), 0);
    assert_eq!(send.body().value("messages").to_array().len(), 2);
    (send.done)(json_response(200, r#"{"received":2}"#));
    assert!(!host.waiting("send"));
}

#[test]
fn large_batches() {
    let host = FakeHost::new();
    let (stream, _) = started(&host);
    for i in 0..REMOTE_MAX_BATCH + 5 {
        stream.write(&line(&message(i as i32, "m")));
    }
    stream.run_timers();
    assert!(host.waiting("send"));
    let mut send = host.take("send").unwrap();
    assert_eq!(
        send.body().value("messages").to_array().len(),
        REMOTE_MAX_BATCH
    );
    (send.done)(json_response(
        200,
        &format!(r#"{{"received":{REMOTE_MAX_BATCH}}}"#),
    ));
    send = host.take("send").expect("the rest");
    assert_eq!(send.body().value("from").to_int(), REMOTE_MAX_BATCH as i32);
    assert_eq!(send.body().value("messages").to_array().len(), 5);
}

#[test]
fn big_messages_in_batches() {
    // Messages of 1.5 MiB each (a screenshot's answer, a prompt's pictures): a request holds at most
    // REMOTE_MAX_BATCH_BYTES of them — but always one, however big.
    let host = FakeHost::new();
    let (stream, _) = started(&host);
    for i in 0..4 {
        let mut m = message(i, "m");
        m.insert(
            "params",
            jo(&format!(r#"{{"data":"{}"}}"#, "a".repeat(1536 * 1024))),
        );
        stream.write(&line(&m));
    }
    let mut huge = message(9, "m");
    huge.insert(
        "params",
        jo(&format!(
            r#"{{"data":"{}"}}"#,
            "b".repeat(REMOTE_MAX_BATCH_BYTES + 10)
        )),
    );
    stream.write(&line(&huge));
    stream.run_timers();
    assert!(host.waiting("send"));
    let mut send = host.take("send").unwrap();
    assert!(send.request.body.len() <= REMOTE_MAX_BATCH_BYTES + 4096);
    let first = send.body().value("messages").to_array().len();
    assert_eq!(first, 2); // (two of 1.5 MiB fit in 4 MiB, a third would not)
    (send.done)(json_response(200, &format!(r#"{{"received":{first}}}"#)));
    send = host.take("send").unwrap();
    assert_eq!(send.body().value("from").to_int(), 2);
    assert_eq!(send.body().value("messages").to_array().len(), 2);
    (send.done)(json_response(200, r#"{"received":4}"#));
    send = host.take("send").unwrap();
    let messages = send.body().value("messages").to_array();
    assert_eq!(messages.len(), 1); // (alone: bigger than a batch)
    assert_eq!(messages[0].get("id").to_int(), 9);
}

#[test]
fn ends() {
    for (name, status, code, end) in [
        ("unpaired", 401, "unauthorized", End::Unauthorized),
        ("forgotten", 404, "no_stream", End::Gone),
    ] {
        let host = FakeHost::new();
        let (stream, _) = started(&host);
        events_of(&stream);
        let poll = host.take("receive").unwrap();
        (poll.done)(error_response(status, code, "powód"));
        let events = events_of(&stream);
        assert_eq!(events.len(), 1, "{name}");
        assert_eq!(
            events[0],
            StreamEvent::Ended {
                why: end,
                detail: "powód".to_owned(),
                code: code.to_owned()
            },
            "{name}"
        );
        assert_eq!(host.pending_len(), 0, "{name}");
    }
}

#[test]
fn refused_to_start() {
    let host = FakeHost::new();
    let (_, handle) = test_clock();
    let stream = RemoteStream::new(host.handle(), handle, &m_base(), "bat_token", "nie-ma");
    stream.start();
    let open = host.take("streams").unwrap();
    (open.done)(error_response(
        404,
        "unknown_agent",
        "This computer has no agent nie-ma",
    ));
    assert_eq!(
        events_of(&stream),
        vec![StreamEvent::Ended {
            why: End::Refused,
            detail: "This computer has no agent nie-ma".to_owned(),
            code: "unknown_agent".to_owned()
        }]
    );
}

/// A batch refused for good (the host misses some before it, or it is too big) ends the stream, also
/// while the agent is heard: nothing after it could go. One the host has no time for goes again.
#[test]
fn refused_for_good() {
    for (status, code) in [(409, "gap"), (413, "too_large")] {
        let host = FakeHost::new();
        let (stream, clock) = started(&host);
        events_of(&stream);
        stream.write(&line(&message(1, "m")));
        stream.run_timers();
        assert_eq!((stream.written(), stream.taken()), (1, 0));
        (host.take("send").unwrap().done)(error_response(429, "busy", "Later"));
        clock.advance(10);
        stream.run_timers();
        (host.take("send").expect("sent again").done)(error_response(status, code, "Nie"));
        assert_eq!(
            events_of(&stream),
            vec![StreamEvent::Ended {
                why: End::Refused,
                detail: "Nie".to_owned(),
                code: code.to_owned()
            }]
        );
    }
    // How far the host is, for whoever waits for one line.
    let host = FakeHost::new();
    let (stream, _) = started(&host);
    for i in 1..=2 {
        stream.write(&line(&message(i, "m")));
    }
    stream.run_timers();
    (host.take("send").unwrap().done)(json_response(200, r#"{"received":1}"#));
    assert_eq!((stream.written(), stream.taken()), (2, 1));
    stream.write(&line(&message(3, "m")));
    assert_eq!((stream.written(), stream.posted()), (3, 2));
}

#[test]
fn unreachable() {
    let host = FakeHost::new();
    let (stream, clock) = started(&host);
    events_of(&stream);
    stream.set_unreachable_ms(60_000);
    // A phone in a tunnel: the receives fail, are tried again …
    (host.take("receive").unwrap().done)(offline());
    clock.advance(10);
    stream.run_timers();
    assert!(host.waiting("receive"));
    clock.advance(29_990); // (30 000 in all)
    (host.take("receive").unwrap().done)(offline());
    clock.advance(10);
    stream.run_timers();
    assert!(host.waiting("receive"));
    // … one gets through, the host having waited for something to say: the count starts again.
    clock.advance(1_000);
    (host.take("receive").unwrap().done)(json_response(200, &received(&[], false, "")));
    assert!(host.waiting("receive"));
    clock.advance(49_990); // (81 000 in all)
    (host.take("receive").unwrap().done)(offline());
    clock.advance(10);
    stream.run_timers();
    assert!(host.waiting("receive"));
    assert!(events_of(&stream).is_empty());
    // A minute of nothing after that: the stream is over.
    clock.advance(59_991); // (141 001 in all)
    (host.take("receive").unwrap().done)(offline());
    let events = events_of(&stream);
    assert_eq!(
        events,
        vec![StreamEvent::Ended {
            why: End::Unreachable,
            detail: "Network unreachable".to_owned(),
            code: String::new()
        }]
    );
    clock.advance(50);
    stream.run_timers();
    assert_eq!(host.pending_len(), 0);
}

#[test]
fn stop() {
    let host = FakeHost::new();
    let (stream, _) = started(&host);
    events_of(&stream);
    let poll = host.take("receive").unwrap();
    stream.stop();
    let del = host.take("streams/s_ABC").expect("a DELETE");
    assert_eq!(del.request.method, "DELETE");
    // What the receive brings after stop() is not heard.
    (poll.done)(json_response(
        200,
        &received(&[(1, message(1, "x"))], false, ""),
    ));
    assert!(events_of(&stream).is_empty());
    (del.done)(json_response(204, "{}"));
    assert_eq!(host.pending_len(), 0);
}

#[test]
fn deleted_with_requests_on_their_way() {
    let host = FakeHost::new();
    let (stream, _) = started(&host);
    stream.write(&line(&message(1, "m")));
    stream.run_timers();
    assert_eq!(host.pending_len(), 2); // a send and a receive
    drop(stream);
    while host.pending_len() > 0 {
        let p = host.take_first();
        (p.done)(json_response(
            200,
            &received(&[(1, message(1, "x"))], false, ""),
        ));
    }
}

#[test]
fn receiver_deletes_the_stream() {
    // The app ends a conversation in answer to what it heard: nothing touches the stream after.
    // (Events are taken after the answer: the stream is dropped then, and nothing is asked.)
    let host = FakeHost::new();
    let (stream, _) = started(&host);
    events_of(&stream);
    (host.take("receive").unwrap().done)(json_response(
        200,
        &received(&[(1, message(1, "x"))], true, "koniec"),
    ));
    let events = events_of(&stream);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, StreamEvent::Received { .. }))
    );
    drop(stream);
    assert_eq!(host.pending_len(), 0);
}
