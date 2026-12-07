//! The other end of the remote control (`controlclient.h`), as the parts that need no socket: who
//! the client says it is, the request lines it sends and how an answer line is read. The
//! transport's blocking client (`transport::ControlClient`) puts them on a Unix socket; the
//! asynchronous one is [`crate::async_client`].
//!
//! Who it is (docs/CLI.md "Live changes"): `BRULION_APP_TOKEN` (a grant's token the app gave the
//! agent that runs this program) and `BRULION_APP_CLIENT` (a name for the app's list of live
//! changes) from the environment, or set by hand; the connection then sends them in a `hello`
//! first. When the app refuses the token, every call answers that refusal (`unauthorized`).

use brulion_qtjson::{Object, Value, parse};

use crate::protocol::{clean_client_name, control_error, encode_request};

/// The environment variable of a grant's token.
pub const TOKEN_VARIABLE: &str = "BRULION_APP_TOKEN";
/// The environment variable of the client's name.
pub const CLIENT_VARIABLE: &str = "BRULION_APP_CLIENT";
/// A grant of the app's chat alone (an AI agent's conversation), before `BRULION_APP_TOKEN`.
pub const CHAT_TOKEN_VARIABLE: &str = "BRULION_APP_CHAT_TOKEN";
/// The socket of `brulion-cli acp serve`'s tunnel, instead of the running app's own.
pub const SOCKET_VARIABLE: &str = "BRULION_APP_SOCKET";
/// The app of this desktop that started this program names itself: its single-instance key.
pub const INSTANCE_VARIABLE: &str = "BRULION_APP_INSTANCE";
/// The device's name, for the words.
pub const DEVICE_VARIABLE: &str = "BRULION_APP_DEVICE";
/// The grant of the app's agent sharing, next to its control socket in [`SOCKET_VARIABLE`].
pub const SHARE_TOKEN_VARIABLE: &str = "BRULION_APP_SHARE_TOKEN";

/// The answer to a request, or why none came.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Response {
    pub ok: bool,
    /// The request could not be delivered or no answer came: code `disconnected` or `no_answer`.
    pub transport_error: bool,
    pub result: Value,
    pub code: String,
    pub message: String,
    pub details: Object,
}

impl Response {
    /// The request was not delivered or not answered: `code` `disconnected` or `no_answer`.
    pub fn transport_failure(code: &str, message: &str) -> Response {
        Response {
            transport_error: true,
            code: code.to_owned(),
            message: message.to_owned(),
            ..Response::default()
        }
    }
}

/// `responseOf()`: a response object read as a [`Response`]; an error without a code is `failed`
/// ("An answer without a result").
pub fn response_of(o: &Object) -> Response {
    let ok = o.value("ok").to_bool();
    let error = o.value("error");
    let mut out = Response {
        ok,
        transport_error: false,
        result: o.value("result").clone(),
        code: error.get("code").to_qstring(),
        message: error.get("message").to_qstring(),
        details: error
            .get("details")
            .as_object()
            .cloned()
            .unwrap_or_default(),
    };
    if !out.ok && out.code.is_empty() {
        out.code = control_error::FAILED.to_owned();
        out.message = "An answer without a result".to_owned();
    }
    out
}

/// `QJsonDocument::fromJson(line).object()`: what an answer line holds as an object (empty for
/// anything else).
pub fn response_object(line: &[u8]) -> Object {
    match parse(line) {
        Ok(Value::Object(o)) => o,
        _ => Object::new(),
    }
}

/// `hello`'s parameters for an identity: the token and the client's name, each when not empty;
/// `None` when both are (nothing to say).
pub fn hello_params(token: &str, client: &str) -> Option<Object> {
    if token.is_empty() && client.is_empty() {
        return None;
    }
    let mut who = Object::new();
    if !token.is_empty() {
        who.insert("token", token);
    }
    if !client.is_empty() {
        who.insert("client", client);
    }
    Some(who)
}

/// A request line with its line break.
pub fn request_line(id: i64, method: &str, params: &Object) -> Vec<u8> {
    let mut line = encode_request(&Value::Integer(id), method, params);
    line.push(b'\n');
    line
}

/// The identity of a blocking client and the ids of its requests.
#[derive(Clone, Debug)]
pub struct ClientSession {
    token: String,
    client: String,
    next_id: i64,
    refused: Option<Response>,
}

impl ClientSession {
    /// With the identity of the environment (`get` reads a variable): the token trimmed, the
    /// client's name cleaned.
    pub fn from_environment(get: impl Fn(&str) -> Option<String>) -> ClientSession {
        ClientSession {
            token: get(TOKEN_VARIABLE).unwrap_or_default().trim().to_owned(),
            client: clean_client_name(&get(CLIENT_VARIABLE).unwrap_or_default()),
            next_id: 1,
            refused: None,
        }
    }

    /// Who connect() says it is: `""` sends nothing of it.
    pub fn set_identity(&mut self, token: &str, client: &str) {
        self.token = token.trim().to_owned();
        self.client = clean_client_name(client);
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn client(&self) -> &str {
        &self.client
    }

    /// `hello`'s parameters for this identity (see [`hello_params`]).
    pub fn hello_params(&self) -> Option<Object> {
        hello_params(&self.token, &self.client)
    }

    /// A new connection: a refusal of an earlier hello is forgotten.
    pub fn reset(&mut self) {
        self.refused = None;
    }

    /// The request line (with its line break) of the next id, and that id.
    pub fn next_request(&mut self, method: &str, params: &Object) -> (i64, Vec<u8>) {
        let id = self.next_id;
        self.next_id += 1;
        (id, request_line(id, method, params))
    }

    /// The app refused the hello: every call answers that refusal.
    pub fn refuse(&mut self, response: Response) {
        self.refused = Some(response);
    }

    /// The refusal every call answers, when the hello was refused.
    pub fn refusal(&self) -> Option<&Response> {
        self.refused.as_ref()
    }
}

/// Is `line` the answer to request `id`? Other responses are skipped; one with a `null` id (a
/// line that was no request) counts as its answer. `None`: not this one.
pub fn answer_to(line: &[u8], id: i64) -> Option<Response> {
    let o = response_object(line);
    let rid = o.value("id");
    if !rid.is_null() && rid.to_integer_or(-1) != id {
        return None;
    }
    Some(response_of(&o))
}
