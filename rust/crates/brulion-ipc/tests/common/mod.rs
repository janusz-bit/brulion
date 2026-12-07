//! Helpers shared by the tests: JSON objects from text, a server with connections of its own, and
//! a client linked to a server through memory.

#![allow(dead_code)]

use brulion_ipc::{ConnId, ControlReply, ControlRequest, ControlServer, ServerAction};
use brulion_qtjson::{Object, Value, parse};

/// A JSON object from its text.
pub fn obj(json: &str) -> Object {
    match parse(json.as_bytes()) {
        Ok(Value::Object(o)) => o,
        other => panic!("not an object: {json}: {other:?}"),
    }
}

/// A JSON value from its text (an object or an array).
pub fn json(text: &str) -> Value {
    parse(text.as_bytes()).unwrap_or_else(|e| panic!("not JSON: {text}: {e}"))
}

/// What a server did in answer to a line: the responses written to the connection (parsed), the
/// requests handed to the app, and the connections it closed.
#[derive(Default, Debug)]
pub struct Outcome {
    pub responses: Vec<Object>,
    pub requests: Vec<(ControlRequest, ControlReply)>,
    pub closed: Vec<ConnId>,
    pub refused: Vec<i64>,
}

impl Outcome {
    pub fn code(&self) -> String {
        self.responses
            .first()
            .map(|r| r.value("error").get("code").to_qstring())
            .unwrap_or_default()
    }

    pub fn message(&self) -> String {
        self.responses
            .first()
            .map(|r| r.value("error").get("message").to_qstring())
            .unwrap_or_default()
    }
}

/// The server's actions for `conn` as an [`Outcome`] (writes to other connections are skipped).
pub fn outcome(server: &mut ControlServer, conn: ConnId) -> Outcome {
    let mut out = Outcome::default();
    for action in server.take_actions() {
        match action {
            ServerAction::Write { conn: c, bytes } if c == conn => {
                assert_eq!(
                    bytes.last(),
                    Some(&b'\n'),
                    "a response ends with a line break"
                );
                let text = &bytes[..bytes.len() - 1];
                assert!(!text.contains(&b'\n'), "a response is one line");
                out.responses.push(obj(std::str::from_utf8(text).unwrap()));
            }
            ServerAction::Write { .. } => {}
            ServerAction::Close { conn: c } => out.closed.push(c),
            ServerAction::Request { request, reply } => out.requests.push((*request, reply)),
            ServerAction::Refused { uid } => out.refused.push(uid),
        }
    }
    out
}

/// Sends a line (with its line break) on `conn` and gives what the server did.
pub fn exchange(server: &mut ControlServer, conn: ConnId, line: &str) -> Outcome {
    server.receive(conn, format!("{line}\n").as_bytes());
    outcome(server, conn)
}

/// A server with a handler and one connection of this user.
pub fn server_with_connection() -> (ControlServer, ConnId) {
    let mut server = ControlServer::new();
    server.set_has_handler(true);
    server.accept(1, 1000, 1000);
    (server, 1)
}

/// A hello line with a token.
pub fn hello_with_token(id: i64, token: &str) -> String {
    format!(r#"{{"id":{id},"method":"hello","params":{{"token":"{token}"}}}}"#)
}

/// Answers the (single) request of `outcome` with `{"method": …, "client": …, "grant": …,
/// "granted": …, "chatOnly": …, "hookOnly": …, "shareOnly": …}` and gives the response.
pub fn echo_request(server: &mut ControlServer, conn: ConnId, outcome_: &Outcome) -> Object {
    assert_eq!(
        outcome_.requests.len(),
        1,
        "one request handed to the app: {outcome_:?}"
    );
    let (request, reply) = &outcome_.requests[0];
    let mut result = Object::new();
    result.insert("method", request.method.as_str());
    result.insert("client", request.client.as_str());
    result.insert("grant", request.grant.as_str());
    result.insert("granted", request.granted);
    result.insert("chatOnly", request.chat_only);
    result.insert("hookOnly", request.hook_only);
    result.insert("shareOnly", request.share_only);
    assert!(server.answer_ok(reply, &Value::Object(result)));
    let again = outcome(server, conn);
    assert_eq!(again.responses.len(), 1);
    again.responses[0].clone()
}
