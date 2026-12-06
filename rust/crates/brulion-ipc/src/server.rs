//! The remote control's server as a state machine (`controlserver.h`): it is fed what the
//! connections send and says what to write, whom to drop and which requests the app is to
//! answer — no sockets, no clock (R7). The transport (`transport::ControlSocketServer`, or any
//! host loop) owns the sockets: it calls [`ControlServer::accept`] for a new connection,
//! [`ControlServer::receive`] with the bytes read, [`ControlServer::disconnect`] when one ended,
//! and carries out [`ControlServer::take_actions`].
//!
//! Requests are parsed and checked ([`check_request`]); the app answers each one through its
//! [`ControlReply`], now or later (`waitFor`), or not at all — an answer for a connection that
//! left meanwhile is dropped, and so is a second answer.
//!
//! Grants (docs/CLI.md "Live changes"): [`ControlServer::add_grant`] makes a token (256 bits, hex)
//! for a program the app starts — an AI agent the user let change the app — which shows it in its
//! `hello {token}`; that connection is then the grant's client. While the server is not open
//! ([`ControlServer::set_open`]`(false)`: the remote control's setting off, the socket there only
//! for grants) every request of a connection that showed no grant's token is answered
//! `unauthorized`; a wrong token is refused also while it is open. A grant of the chat alone
//! ([`GrantScope::Chat`]) lets its connection call `hello` and the chat's methods only; of the
//! webhooks alone ([`GrantScope::Hook`]) `hello` and `chatHook` — which every other connection is
//! refused; of the agent sharing ([`GrantScope::Share`]) `hello` and the methods marked `share`.
//! Grants outlive [`ControlServer::close_all`].

use std::collections::HashMap;

use brulion_qtjson::{Object, Value};

use crate::protocol::{
    ControlRequest, MAX_LINE_BYTES, check_request, clean_client_name, control_error, encode_error,
    encode_result, find_control_method, parse_request, trusted_peer,
};

/// A connection of the transport's naming.
pub type ConnId = u64;

/// What a grant lets its connection do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantScope {
    /// Every method (an AI agent let change the app) but the webhooks'.
    Full,
    /// `hello` and the chat's methods.
    Chat,
    /// `hello` and the webhooks' method.
    Hook,
    /// `hello` and the agent sharing's methods.
    Share,
}

/// The way to answer one request: ask the server to [`ControlServer::answer_ok`] or
/// [`ControlServer::answer_fail`] once. Cheap to clone.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlReply {
    conn: ConnId,
    ticket: u64,
    id: Value,
}

impl ControlReply {
    /// The request's id.
    pub fn id(&self) -> &Value {
        &self.id
    }

    /// The connection the request came on.
    pub fn conn(&self) -> ConnId {
        self.conn
    }
}

/// What the transport is to do next.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerAction {
    /// Write these bytes (a response line with its line break) to the connection.
    Write { conn: ConnId, bytes: Vec<u8> },
    /// Close the connection (it is gone from the server already).
    Close { conn: ConnId },
    /// The app is to answer this request.
    Request {
        request: Box<ControlRequest>,
        reply: ControlReply,
    },
    /// A connection of another user was refused (its uid; -1: it could not be read).
    Refused { uid: i64 },
}

#[derive(Clone, Debug)]
struct Peer {
    granted: bool,
    client: String,
    token: String,
    scope: GrantScope,
    buffer: Vec<u8>,
}

#[derive(Clone, Debug)]
struct Grant {
    client: String,
    scope: GrantScope,
}

/// The remote control's server.
#[derive(Debug)]
pub struct ControlServer {
    open: bool,
    has_handler: bool,
    grants: Vec<(String, Grant)>,
    peers: HashMap<ConnId, Peer>,
    pending: HashMap<u64, ConnId>,
    next_ticket: u64,
    actions: Vec<ServerAction>,
}

impl Default for ControlServer {
    fn default() -> ControlServer {
        ControlServer::new()
    }
}

fn line(bytes: Vec<u8>) -> Vec<u8> {
    let mut bytes = bytes;
    bytes.push(b'\n');
    bytes
}

impl ControlServer {
    /// A server that serves connections without a grant and has no handler yet (every request
    /// is answered `not_ready` until [`ControlServer::set_has_handler`]).
    pub fn new() -> ControlServer {
        ControlServer {
            open: true,
            has_handler: false,
            grants: Vec::new(),
            peers: HashMap::new(),
            pending: HashMap::new(),
            next_ticket: 1,
            actions: Vec::new(),
        }
    }

    /// The app handles requests ([`ServerAction::Request`]); without it they are answered
    /// `not_ready`.
    pub fn set_has_handler(&mut self, has_handler: bool) {
        self.has_handler = has_handler;
    }

    /// Serves connections without a grant (true, the default) or only those that showed one's
    /// token; turned off, the connections without one are dropped.
    pub fn set_open(&mut self, open: bool) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            return;
        }
        let mut drop: Vec<ConnId> = self
            .peers
            .iter()
            .filter(|(_, p)| !p.granted)
            .map(|(c, _)| *c)
            .collect();
        drop.sort_unstable();
        for conn in drop {
            self.remove(conn);
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// A new grant for `client` (its name in the app, [`clean_client_name`]): its token, the
    /// eight words in hexadecimal — 256 bits of `random`, which the caller draws from the system.
    pub fn add_grant(&mut self, client: &str, scope: GrantScope, random: [u32; 8]) -> String {
        let token: String = random.iter().map(|w| format!("{w:08x}")).collect();
        let grant = Grant {
            client: clean_client_name(client),
            scope,
        };
        match self.grants.iter_mut().find(|(t, _)| *t == token) {
            Some(slot) => slot.1 = grant,
            None => self.grants.push((token.clone(), grant)),
        }
        token
    }

    /// Ends the grant of `token` and drops the connections that showed it; false when there is
    /// none.
    pub fn revoke_grant(&mut self, token: &str) -> bool {
        let Some(at) = self.grants.iter().position(|(t, _)| t == token) else {
            return false;
        };
        self.grants.remove(at);
        let mut drop: Vec<ConnId> = self
            .peers
            .iter()
            .filter(|(_, p)| p.granted && p.token == token)
            .map(|(c, _)| *c)
            .collect();
        drop.sort_unstable();
        for conn in drop {
            self.remove(conn);
        }
        true
    }

    pub fn grant_count(&self) -> usize {
        self.grants.len()
    }

    /// The grant of `token`, every grant compared in full (the time taken tells nothing of how
    /// much of a token matched).
    fn grant_for(&self, token: &str) -> Option<Grant> {
        let given = token.as_bytes();
        let mut found = None;
        for (known, grant) in &self.grants {
            let known = known.as_bytes();
            let mut diff = u8::from(given.len() != known.len());
            for (i, k) in known.iter().enumerate() {
                diff |= k ^ given.get(i).copied().unwrap_or(0);
            }
            if diff == 0 {
                found = Some(grant.clone());
            }
        }
        found
    }

    /// A connection came in; `peer_uid` is its process's user (-1: it could not be read),
    /// `own_uid` this process's. Another user's is refused ([`ServerAction::Refused`]) and closed.
    pub fn accept(&mut self, conn: ConnId, peer_uid: i64, own_uid: i64) {
        if !trusted_peer(peer_uid, own_uid) {
            self.actions.push(ServerAction::Refused { uid: peer_uid });
            self.actions.push(ServerAction::Close { conn });
            return;
        }
        self.peers.insert(
            conn,
            Peer {
                granted: false,
                client: String::new(),
                token: String::new(),
                scope: GrantScope::Full,
                buffer: Vec::new(),
            },
        );
    }

    /// A connection ended (the transport saw it close): what it asked and was not answered is
    /// answered nowhere.
    pub fn disconnect(&mut self, conn: ConnId) {
        self.peers.remove(&conn);
        self.pending.retain(|_, c| *c != conn);
    }

    /// Drops every connection (the server stops listening). Grants stay.
    pub fn close_all(&mut self) {
        let mut conns: Vec<ConnId> = self.peers.keys().copied().collect();
        conns.sort_unstable();
        for conn in conns {
            self.remove(conn);
        }
    }

    /// The connection is dropped: forgotten, and the transport told to close it.
    fn remove(&mut self, conn: ConnId) {
        self.peers.remove(&conn);
        self.pending.retain(|_, c| *c != conn);
        self.actions.push(ServerAction::Close { conn });
    }

    fn write(&mut self, conn: ConnId, bytes: Vec<u8>) {
        self.actions.push(ServerAction::Write {
            conn,
            bytes: line(bytes),
        });
    }

    /// The connection is still there (a reply's asker has not left).
    pub fn is_connected(&self, reply: &ControlReply) -> bool {
        self.peers.contains_key(&reply.conn)
    }

    /// Answers a request with a result; false when it was answered already or its connection
    /// is gone (nothing is written then).
    pub fn answer_ok(&mut self, reply: &ControlReply, result: &Value) -> bool {
        self.finish(reply, encode_result(&reply.id, result))
    }

    /// Answers a request with an error; as [`ControlServer::answer_ok`].
    pub fn answer_fail(
        &mut self,
        reply: &ControlReply,
        code: &str,
        message: &str,
        details: &Object,
    ) -> bool {
        self.finish(reply, encode_error(&reply.id, code, message, details))
    }

    fn finish(&mut self, reply: &ControlReply, bytes: Vec<u8>) -> bool {
        if self.pending.remove(&reply.ticket).is_none() || !self.peers.contains_key(&reply.conn) {
            return false;
        }
        self.write(reply.conn, bytes);
        true
    }

    /// What the transport is to do now (and the server forgets it).
    pub fn take_actions(&mut self) -> Vec<ServerAction> {
        std::mem::take(&mut self.actions)
    }

    /// Bytes read from a connection: whole lines are parsed, checked and answered or handed to
    /// the app; a line that never ends is refused rather than buffered without limit.
    pub fn receive(&mut self, conn: ConnId, data: &[u8]) {
        match self.peers.get_mut(&conn) {
            Some(peer) => peer.buffer.extend_from_slice(data),
            None => return,
        }
        loop {
            let Some(peer) = self.peers.get_mut(&conn) else {
                return;
            };
            let Some(end) = peer.buffer.iter().position(|&b| b == b'\n') else {
                // A line that never ends: refuse it rather than buffer without limit.
                if peer.buffer.len() > MAX_LINE_BYTES {
                    let failure = encode_error(
                        &Value::Null,
                        control_error::INVALID_REQUEST,
                        &format!("The request is longer than {MAX_LINE_BYTES} bytes"),
                        &Object::new(),
                    );
                    self.write(conn, failure);
                    self.remove(conn);
                }
                return;
            };
            let raw: Vec<u8> = peer.buffer.drain(..=end).collect();
            if raw.iter().all(|b| b.is_ascii_whitespace() || *b == 0x0B) {
                continue;
            }
            self.handle_line(conn, &raw);
        }
    }

    fn unauthorized(&mut self, conn: ConnId, id: &Value, message: &str) {
        let bytes = encode_error(id, control_error::UNAUTHORIZED, message, &Object::new());
        self.write(conn, bytes);
    }

    fn handle_line(&mut self, conn: ConnId, raw: &[u8]) {
        let mut request = match parse_request(raw) {
            Ok(request) => request,
            Err(failure) => {
                self.write(conn, failure.encode());
                return;
            }
        };
        let (peer_granted, peer_scope) = match self.peers.get(&conn) {
            Some(p) => (p.granted, p.scope),
            None => return,
        };
        let hello = request.method == "hello";
        // Not open (only grants): nothing but hello with a token before it showed one.
        if !self.open && !peer_granted && !(hello && request.params.value("token").is_string()) {
            self.unauthorized(
                conn,
                &request.id,
                "The remote control is off: only an agent the app started may connect, with its token (hello {token})",
            );
            return;
        }
        if let Some(problem) = check_request(&request) {
            self.write(conn, problem.encode());
            return;
        }
        if hello && !self.introduce(conn, &request) {
            return;
        }
        let (granted, scope) = match self.peers.get(&conn) {
            Some(p) => (p.granted, p.scope),
            None => (peer_granted, peer_scope),
        };
        // A grant of the chat alone: nothing but its methods.
        let chat_only = granted && scope == GrantScope::Chat;
        let spec = find_control_method(&request.method);
        if chat_only && !hello && !spec.is_some_and(|s| s.chat) {
            self.unauthorized(
                conn,
                &request.id,
                &format!(
                    "This grant covers the AI chat's methods only (chats, chatStart, chatWait …), not {}",
                    request.method
                ),
            );
            return;
        }
        // The agent sharing's grant: nothing but the methods a device needs of the chat.
        let share_only = granted && scope == GrantScope::Share;
        if share_only && !hello && !spec.is_some_and(|s| s.share) {
            self.unauthorized(
                conn,
                &request.id,
                &format!(
                    "This grant covers the agent sharing's methods only (chats, chatLive, chatSend, chatAnswer …), not {}",
                    request.method
                ),
            );
            return;
        }
        // The webhooks' grant: nothing but its method — which no other connection may call.
        let hook_only = granted && scope == GrantScope::Hook;
        if !hello && spec.is_some_and(|s| s.hook != hook_only) {
            let message = if hook_only {
                format!(
                    "This grant covers the webhooks' method only (chatHook), not {}",
                    request.method
                )
            } else {
                format!("Only the app's webhook server calls {}", request.method)
            };
            self.unauthorized(conn, &request.id, &message);
            return;
        }
        if let Some(peer) = self.peers.get(&conn) {
            request.client = peer.client.clone();
            request.granted = peer.granted;
            request.grant = if peer.granted {
                peer.token.clone()
            } else {
                String::new()
            };
        }
        request.chat_only = chat_only;
        request.hook_only = hook_only;
        request.share_only = share_only;
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        let reply = ControlReply {
            conn,
            ticket,
            id: request.id.clone(),
        };
        if self.has_handler {
            self.pending.insert(ticket, conn);
            self.actions.push(ServerAction::Request {
                request: Box::new(request),
                reply,
            });
        } else {
            let bytes = encode_error(
                &request.id,
                control_error::NOT_READY,
                "The app is not ready for requests",
                &Object::new(),
            );
            self.write(conn, bytes);
        }
    }

    /// `hello`'s token and client name taken in by the connection; false (and answered) when the
    /// token is none.
    fn introduce(&mut self, conn: ConnId, request: &ControlRequest) -> bool {
        let token = request.params.value("token");
        if token.is_string() {
            let token = token.to_qstring();
            let Some(grant) = self.grant_for(&token) else {
                self.unauthorized(
                    conn,
                    &request.id,
                    "The token is no grant of this app (its agent stopped, or it was never one)",
                );
                return false;
            };
            if let Some(peer) = self.peers.get_mut(&conn) {
                peer.granted = true;
                peer.token = token;
                peer.client = grant.client;
                peer.scope = grant.scope;
            }
            return true;
        }
        // A name for a connection without a grant (a grant's name stays).
        if request.params.contains_key("client") {
            if let Some(peer) = self.peers.get_mut(&conn) {
                if !peer.granted {
                    peer.client = clean_client_name(&request.params.value("client").to_qstring());
                }
            }
        }
        true
    }
}
