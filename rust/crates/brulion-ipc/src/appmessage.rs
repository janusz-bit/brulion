//! The messages a second launch or `brulion-cli` sends to the running Brulion over the
//! single-instance socket (`appmessage.h`): one line of UTF-8 per message, a verb and an optional
//! JSON object.
//!
//! | Verb | Payload | Meaning |
//! |---|---|---|
//! | `activate` | | show the window (a second launch) |
//! | `hidden` | | nothing (a second launch with `--hidden`) |
//! | `capture` | | show the window and open quick capture |
//! | `today` | | show the window and open today's journal |
//! | `open` | `{"route": {…}, "vault": "/abs/path"}` | navigate to the route once the notebook is ready; another notebook's route is refused |
//! | `uri` | `{"uri": "brulion://…"}` | a `brulion://` address |
//! | `share` | `{"share": {…}}` | files opened with Brulion, offered in the share dialog |
//!
//! Every message of a second launch may carry `"activationToken"` (the launcher's
//! `XDG_ACTIVATION_TOKEN`). The channel is one-way; unknown verbs are ignored by the app.

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

/// A message read from a line.
#[derive(Clone, Debug, PartialEq)]
pub struct AppMessage {
    /// `activate`, `capture`, `today`, `open` …: lower-case letters and `-`.
    pub verb: String,
    /// `{}` when the line has none.
    pub payload: Object,
}

/// `QByteArray::trimmed()`: ASCII white space off both ends.
fn trimmed(bytes: &[u8]) -> &[u8] {
    let is_space = |b: &u8| matches!(*b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r');
    let start = bytes
        .iter()
        .position(|b| !is_space(b))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_space(b))
        .map_or(start, |p| p + 1);
    &bytes[start..end]
}

/// One message line (without the line break): `verb`, or `verb {compact json}`.
pub fn encode_message(verb: &str, payload: &Object) -> Vec<u8> {
    let mut out = verb.as_bytes().to_vec();
    if !payload.is_empty() {
        out.push(b' ');
        out.extend_from_slice(
            to_json(&Value::Object(payload.clone()), JsonFormat::Compact).as_bytes(),
        );
    }
    out
}

/// A received line; `None` for an empty line, a verb with characters other than `[a-z-]`, or a
/// payload that is not a JSON object.
pub fn parse_message(raw: &[u8]) -> Option<AppMessage> {
    let line = trimmed(raw);
    if line.is_empty() {
        return None;
    }
    let space = line.iter().position(|&b| b == b' ');
    let verb = &line[..space.unwrap_or(line.len())];
    if !verb.iter().all(|&c| c.is_ascii_lowercase() || c == b'-') {
        return None;
    }
    let verb = String::from_utf8(verb.to_vec()).ok()?;
    let payload = match space {
        Some(space) => match parse(trimmed(&line[space + 1..])) {
            Ok(Value::Object(o)) => o,
            _ => return None,
        },
        None => Object::new(),
    };
    Some(AppMessage { verb, payload })
}

/// The `open` message for a route of the notebook at `vault_root`.
pub fn open_message(route: &Object, vault_root: &str) -> Vec<u8> {
    let mut payload = Object::new();
    payload.insert("route", Value::Object(route.clone()));
    payload.insert("vault", vault_root);
    encode_message("open", &payload)
}

fn with_token(mut payload: Object, activation_token: &[u8]) -> Object {
    if !activation_token.is_empty() {
        payload.insert("activationToken", brulion_qt::from_latin1(activation_token));
    }
    payload
}

/// The `share` message of a second launch with files to open: `share` is the share JSON,
/// `activation_token` the launcher's (empty: none).
pub fn share_message(share: &Object, activation_token: &[u8]) -> Vec<u8> {
    let mut payload = Object::new();
    payload.insert("share", Value::Object(share.clone()));
    encode_message("share", &with_token(payload, activation_token))
}

/// The `uri` message of a `brulion://` address.
pub fn uri_message(uri: &str, activation_token: &[u8]) -> Vec<u8> {
    let mut payload = Object::new();
    payload.insert("uri", uri);
    encode_message("uri", &with_token(payload, activation_token))
}

/// `verb` of a second launch with `{"activationToken": …}` when there is one; the bare verb
/// otherwise.
pub fn launch_message(verb: &str, activation_token: &[u8]) -> Vec<u8> {
    encode_message(verb, &with_token(Object::new(), activation_token))
}
