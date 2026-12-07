//! The clients' pure parts, and the asynchronous client linked to a server through memory
//! (tst_ipc_control: clientIdentity, asyncClient).

mod common;

use std::collections::HashMap;

use brulion_ipc::client::{
    CLIENT_VARIABLE, ClientSession, TOKEN_VARIABLE, answer_to, hello_params, request_line,
    response_of,
};
use brulion_ipc::{
    AsyncControlClient, CallId, ClientAction, ControlReply, ControlServer, GrantScope, Response,
    ServerAction,
};
use brulion_qtjson::{Object, Value};
use common::obj;

#[test]
fn the_identity_comes_from_the_environment() {
    let env: HashMap<&str, &str> = HashMap::from([
        (TOKEN_VARIABLE, " tok123 "),
        (CLIENT_VARIABLE, "Żółw\nbłotny"),
    ]);
    let session = ClientSession::from_environment(|name| env.get(name).map(|v| (*v).to_owned()));
    assert_eq!(session.token(), "tok123");
    assert_eq!(session.client(), "Żółw błotny");
    let hello = session.hello_params().unwrap();
    assert_eq!(hello.value("token").to_qstring(), "tok123");
    assert_eq!(hello.value("client").to_qstring(), "Żółw błotny");

    let mut none = ClientSession::from_environment(|_| None);
    assert!(none.token().is_empty());
    assert!(none.hello_params().is_none());
    none.set_identity(" 00ff ", "");
    assert_eq!(none.token(), "00ff");
    assert_eq!(
        hello_params("", "Ktoś")
            .unwrap()
            .value("client")
            .to_qstring(),
        "Ktoś"
    );
    assert!(hello_params("", "").is_none());
}

#[test]
fn requests_have_their_own_ids_and_a_refusal_sticks() {
    let mut session = ClientSession::from_environment(|_| None);
    let (id, line) = session.next_request("state", &Object::new());
    assert_eq!(id, 1);
    assert_eq!(line, b"{\"id\":1,\"method\":\"state\"}\n");
    let (id, _) = session.next_request("hello", &obj(r#"{"client":"x"}"#));
    assert_eq!(id, 2);
    assert!(session.refusal().is_none());
    session.refuse(Response {
        code: "unauthorized".into(),
        ..Response::default()
    });
    assert_eq!(session.refusal().unwrap().code, "unauthorized");
    session.reset();
    assert!(session.refusal().is_none());
    assert_eq!(
        request_line(7, "quit", &Object::new()),
        b"{\"id\":7,\"method\":\"quit\"}\n"
    );
}

#[test]
fn an_answer_line_is_read_as_a_response() {
    let ok = response_of(&obj(r#"{"id":1,"ok":true,"result":{"echo":"Zażółć"}}"#));
    assert!(ok.ok && !ok.transport_error);
    assert_eq!(ok.result.get("echo").to_qstring(), "Zażółć");
    let err = response_of(&obj(
        r#"{"id":1,"ok":false,"error":{"code":"not_found","message":"Nie ma takiej rozmowy","details":{"param":"path"}}}"#,
    ));
    assert!(!err.ok);
    assert_eq!(err.code, "not_found");
    assert_eq!(err.message, "Nie ma takiej rozmowy");
    assert_eq!(err.details.value("param").to_qstring(), "path");
    // An error without a code.
    let odd = response_of(&obj(r#"{"id":1,"ok":false}"#));
    assert_eq!(
        (odd.code.as_str(), odd.message.as_str()),
        ("failed", "An answer without a result")
    );

    // Which line answers request 5.
    assert!(answer_to(br#"{"id":4,"ok":true,"result":{}}"#, 5).is_none());
    assert!(answer_to(br#"{"id":5,"ok":true,"result":{}}"#, 5).is_some());
    assert!(answer_to(br#"{"id":5.0,"ok":true,"result":{}}"#, 5).is_some());
    // A line that was no request is answered with a null id: it answers whatever waits.
    let parse_error = answer_to(
        br#"{"id":null,"ok":false,"error":{"code":"parse_error","message":"x"}}"#,
        5,
    )
    .unwrap();
    assert_eq!(parse_error.code, "parse_error");
    // Not JSON at all: skipped (its id reads as none).
    assert!(answer_to(b"nonsense", 5).is_none());
    assert!(answer_to(br#"{"id":"x","ok":true}"#, 5).is_none());
}

// ---- The asynchronous client over a server in memory ----------------------------------------------

/// A server (the app) and an asynchronous client joined through memory: what the client writes
/// the server reads and the other way round; the app's handler is `handle`.
struct Link {
    server: ControlServer,
    client: AsyncControlClient,
    now: u64,
    listening: bool,
    connected: bool,
    held: Vec<ControlReply>,
    heard: Vec<String>,
    token: String,
}

const CONN: u64 = 1;

impl Link {
    fn new() -> Link {
        let mut server = ControlServer::new();
        server.set_has_handler(true);
        server.set_open(false);
        let token = server.add_grant("agent sharing", GrantScope::Share, [1, 2, 3, 4, 5, 6, 7, 8]);
        let mut client = AsyncControlClient::new("/run/x/brulion-control", &token, "agent sharing");
        client.set_retry_delays(&[50, 100]);
        Link {
            server,
            client,
            now: 0,
            listening: false,
            connected: false,
            held: Vec::new(),
            heard: Vec::new(),
            token,
        }
    }

    /// Does what the client asked and the server asked, until nothing is left.
    fn pump(&mut self) {
        for _ in 0..50 {
            let mut busy = false;
            for action in self.client.take_actions() {
                busy = true;
                match action {
                    ClientAction::Connect => {
                        if self.listening {
                            self.server.accept(CONN, 1000, 1000);
                            self.connected = true;
                            self.client.connected(1000, 1000, self.now);
                        } else {
                            self.client
                                .socket_error("No such file or directory", self.now);
                        }
                    }
                    ClientAction::Write(bytes) => {
                        if self.connected {
                            self.server.receive(CONN, &bytes);
                        }
                    }
                    ClientAction::Close => {
                        if self.connected {
                            self.connected = false;
                            self.server.disconnect(CONN);
                        }
                    }
                }
            }
            for action in self.server.take_actions() {
                busy = true;
                match action {
                    ServerAction::Write { bytes, .. } => {
                        if self.connected {
                            self.client.received(&bytes, self.now);
                        }
                    }
                    ServerAction::Close { .. } => {
                        if self.connected {
                            self.connected = false;
                            self.client.closed(self.now);
                        }
                    }
                    ServerAction::Request { request, reply } => self.handle(
                        &request.method,
                        &request.params,
                        request.granted,
                        request.share_only,
                        reply,
                    ),
                    ServerAction::Refused { .. } => {}
                }
            }
            if !busy {
                return;
            }
        }
        panic!("the link does not settle");
    }

    /// The app of the test.
    fn handle(
        &mut self,
        method: &str,
        params: &Object,
        granted: bool,
        share_only: bool,
        reply: ControlReply,
    ) {
        if method == "hello" {
            let mut result = Object::new();
            result.insert("protocol", 1);
            result.insert("granted", granted);
            self.server.answer_ok(&reply, &Value::Object(result));
            return;
        }
        self.heard
            .push(format!("{method} {}", params.value("text").to_qstring()));
        match method {
            "chatWait" => self.held.push(reply), // (answered later, or never)
            "chatStop" => {
                let mut details = Object::new();
                details.insert("param", "path");
                self.server
                    .answer_fail(&reply, "not_found", "Nie ma takiej rozmowy", &details);
            }
            _ => {
                let mut result = Object::new();
                result.insert("echo", params.value("text").clone());
                result.insert("shareOnly", share_only);
                self.server.answer_ok(&reply, &Value::Object(result));
            }
        }
    }

    fn advance(&mut self, ms: u64) {
        self.now += ms;
        self.client.poll(self.now);
        self.pump();
    }

    fn call(&mut self, method: &str, params: &str, timeout: u64) -> CallId {
        let id = self.client.call(method, &obj(params), timeout, self.now);
        self.pump();
        id
    }
}

fn answer_of(answers: &[(CallId, Response)], call: CallId) -> &Response {
    &answers
        .iter()
        .find(|(c, _)| *c == call)
        .unwrap_or_else(|| panic!("no answer for {call}"))
        .1
}

#[test]
fn the_async_client_links_up_and_calls_in_any_order() {
    let mut link = Link::new();
    // Nothing listens yet: down, a call fails at once (later, from the loop: `take_answers`).
    link.client.start(link.now);
    link.pump();
    assert!(!link.client.is_ready());
    let early = link.call("chats", "{}", 1000);
    let answers = link.client.take_answers();
    assert_eq!(answers.len(), 1);
    let r = answer_of(&answers, early);
    assert!(r.transport_error);
    assert_eq!(r.code, "disconnected");
    assert!(r.message.starts_with("Not connected to the app: "));
    assert!(link.heard.is_empty());

    // The app listens: the link comes up by itself, after the first wait.
    link.listening = true;
    link.advance(49);
    assert!(!link.client.is_ready());
    link.advance(1);
    assert!(link.client.is_ready());
    assert_eq!(link.client.take_ready_changes(), [true]);
    assert!(link.client.hello().value("granted").to_bool());
    assert_eq!(link.client.last_error(), "");

    // Multiplexed: a held call does not keep the next one waiting.
    let wait = link.call("chatWait", r#"{"path":"AI/a.md"}"#, 30000);
    let send = link.call(
        "chatSend",
        r#"{"path":"AI/a.md","text":"Zażółć gęślą jaźń"}"#,
        30000,
    );
    let stop = link.call("chatStop", r#"{"path":"AI/b.md"}"#, 30000);
    let answers = link.client.take_answers();
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0].0, send);
    assert!(answers[0].1.ok);
    assert_eq!(
        answers[0].1.result.get("echo").to_qstring(),
        "Zażółć gęślą jaźń"
    );
    assert!(answers[0].1.result.get("shareOnly").to_bool());
    assert_eq!(answers[1].0, stop);
    assert!(!answers[1].1.ok && !answers[1].1.transport_error);
    assert_eq!(answers[1].1.code, "not_found");
    assert_eq!(answers[1].1.message, "Nie ma takiej rozmowy");
    assert_eq!(answers[1].1.details.value("param").to_qstring(), "path");
    assert_eq!(link.client.pending(), 1);
    // The held one answered late, in its own time.
    assert_eq!(link.held.len(), 1);
    let held = link.held.remove(0);
    let mut state = Object::new();
    state.insert("state", "idle");
    link.server.answer_ok(&held, &Value::Object(state));
    link.pump();
    let answers = link.client.take_answers();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].0, wait);
    assert_eq!(answers[0].1.result.get("state").to_qstring(), "idle");
    assert_eq!(
        link.heard,
        ["chatWait ", "chatSend Zażółć gęślą jaźń", "chatStop "]
    );
}

#[test]
fn the_async_client_gives_up_on_a_call_and_drops_a_late_answer() {
    let mut link = Link::new();
    link.listening = true;
    link.client.start(link.now);
    link.pump();
    assert!(link.client.is_ready());
    let slow = link.call("chatWait", r#"{"path":"AI/a.md"}"#, 100);
    assert_eq!(link.client.next_wakeup(), Some(100));
    link.advance(99);
    assert!(link.client.take_answers().is_empty());
    link.advance(1);
    let answers = link.client.take_answers();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].0, slow);
    assert!(answers[0].1.transport_error);
    assert_eq!(answers[0].1.code, "no_answer");
    assert_eq!(answers[0].1.message, "The app did not answer in time");
    // (Its late answer is dropped.)
    let late = link.held.remove(0);
    link.server.answer_ok(&late, &Value::Object(Object::new()));
    link.pump();
    assert!(link.client.take_answers().is_empty());
    assert_eq!(link.client.pending(), 0);
    assert_eq!(link.client.next_wakeup(), None);
}

#[test]
fn the_async_client_fails_what_waits_when_the_link_drops_and_comes_back() {
    let mut link = Link::new();
    link.listening = true;
    link.client.start(link.now);
    link.pump();
    assert_eq!(link.client.take_ready_changes(), [true]);
    let gone = link.call("chatWait", r#"{"path":"AI/a.md"}"#, 30000);
    link.held.clear();
    // The app goes.
    link.listening = false;
    link.server.close_all();
    link.pump();
    let answers = link.client.take_answers();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].0, gone);
    assert!(answers[0].1.transport_error);
    assert_eq!(answers[0].1.code, "disconnected");
    assert!(
        answers[0]
            .1
            .message
            .starts_with("The link to the app dropped: ")
    );
    assert!(!link.client.is_ready());
    assert_eq!(link.client.take_ready_changes(), [false]);
    // It tries again after the waits (50, then 100) while nothing listens.
    link.advance(50);
    assert!(!link.client.is_ready());
    assert_eq!(link.client.last_error(), "No such file or directory");
    link.advance(100);
    link.listening = true;
    link.advance(99);
    assert!(!link.client.is_ready());
    link.advance(1);
    assert!(link.client.is_ready());
    let again = link.call("chatSend", r#"{"path":"AI/a.md","text":"Znowu"}"#, 30000);
    let answers = link.client.take_answers();
    assert_eq!(
        answer_of(&answers, again).result.get("echo").to_qstring(),
        "Znowu"
    );

    // The grant revoked: dropped, and a hello with it refused from then on (it stays down).
    assert!(link.server.revoke_grant(&link.token.clone()));
    link.pump();
    assert!(!link.client.is_ready());
    assert_eq!(link.client.take_ready_changes(), [true, false]);
    for _ in 0..4 {
        link.advance(200);
        assert!(!link.client.is_ready());
        assert!(
            link.client.last_error().contains("refused"),
            "{}",
            link.client.last_error()
        );
    }
    link.client.stop();
    link.pump();
    assert!(!link.client.is_ready());
}

#[test]
fn the_async_client_talks_only_to_this_users_process() {
    let mut client = AsyncControlClient::new("/tmp/brulion-x-control", "tok", "agent sharing");
    client.start(0);
    assert_eq!(client.take_actions(), [ClientAction::Connect]);
    client.connected(1001, 1000, 0);
    assert_eq!(client.take_actions(), [ClientAction::Close]);
    assert_eq!(
        client.last_error(),
        "Another user (uid 1001) listens at /tmp/brulion-x-control: not this user's Brulion"
    );
    // (Tried again after 250 ms.)
    assert_eq!(client.next_wakeup(), Some(250));
    client.poll(250);
    assert_eq!(client.take_actions(), [ClientAction::Connect]);
    client.connected(-1, 1000, 250);
    assert_eq!(
        client.last_error(),
        "Could not tell who listens at /tmp/brulion-x-control"
    );
    // The waits grow with the failures in a row: 250, 500, 1000, 2000, 5000, 5000.
    let mut now = 250;
    let mut waits = Vec::new();
    for _ in 0..6 {
        let at = client.next_wakeup().unwrap();
        waits.push(at - now);
        now = at;
        client.poll(now);
        client.take_actions();
        client.socket_error("x", now);
        client.take_actions();
    }
    assert_eq!(waits, [500, 1000, 2000, 5000, 5000, 5000]);
}

#[test]
fn the_hello_goes_first_with_the_token_and_the_name() {
    let mut client = AsyncControlClient::new("/k", " tok ", "Żółw\nbłotny");
    client.start(0);
    client.take_actions();
    client.connected(1000, 1000, 0);
    let actions = client.take_actions();
    assert_eq!(actions.len(), 1);
    let ClientAction::Write(line) = &actions[0] else {
        panic!("{actions:?}")
    };
    assert_eq!(line, "{\"id\":1,\"method\":\"hello\",\"params\":{\"client\":\"Żółw błotny\",\"token\":\"tok\"}}\n".as_bytes());
    // A call before the hello is answered fails: nothing goes out.
    let call = client.call("chats", &Object::new(), 1000, 0);
    assert!(client.take_actions().is_empty());
    let answers = client.take_answers();
    assert_eq!(answers[0].0, call);
    assert_eq!(answers[0].1.code, "disconnected");
}
