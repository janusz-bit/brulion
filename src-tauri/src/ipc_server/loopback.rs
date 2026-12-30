//! The connections of a control server on a loopback port — the agent sharing's
//! ([`super::LoopbackShareControl`]) and the end-to-end tests' (`crate::e2e_control`) — and the
//! limits that keep any local user from making the app hold what it pleases: every local user can
//! reach a loopback port before showing a token.
//!
//! * At most [`MAX_CONNECTIONS`] connections at once; more are closed as they come.
//! * At most [`MAX_READ_PER_POLL`] bytes read from a connection in one turn.
//! * At most [`MAX_PENDING_OUT`] bytes of a slow reader's unsent output (beyond it the
//!   connection is dropped; only a granted connection's single answer may be larger, when nothing
//!   else waits).
//! * Before its token is shown a connection is closed after [`MAX_UNAUTHENTICATED_ERRORS`] errors,
//!   after [`AUTH_DEADLINE`], or once a line it has not ended passes [`MAX_UNAUTHENTICATED_LINE`].

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use brulion_ipc::protocol::ControlRequest;
use brulion_ipc::server::{ConnId, ControlReply, ControlServer, ServerAction};

/// Connections served at once.
pub(crate) const MAX_CONNECTIONS: usize = 64;
/// A slow reader's unsent output.
pub(crate) const MAX_PENDING_OUT: usize = 1024 * 1024;
/// Bytes read from one connection in one turn.
pub(crate) const MAX_READ_PER_POLL: usize = 256 * 1024;
/// Errors answered to a connection that has not shown its token.
pub(crate) const MAX_UNAUTHENTICATED_ERRORS: u32 = 16;
/// A line not ended yet, before the token was shown (`hello {token}` is far shorter).
pub(crate) const MAX_UNAUTHENTICATED_LINE: usize = 64 * 1024;
/// How long a connection may stay without showing its token.
pub(crate) const AUTH_DEADLINE: Duration = Duration::from_secs(10);

const CHUNK: usize = 16 * 1024;

/// Sends what fits now; false when the connection is gone.
fn flush(stream: &mut TcpStream, out: &mut Vec<u8>) -> bool {
    while !out.is_empty() {
        match stream.write(out) {
            Ok(0) => return false,
            Ok(n) => {
                out.drain(..n);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => return true,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
    true
}

pub(crate) struct Connection {
    stream: TcpStream,
    /// What a slow reader has not taken yet.
    pub(crate) out: Vec<u8>,
    /// Its token was shown (a request of a grant reached the app).
    authenticated: bool,
    /// Errors answered before the token was shown.
    errors: u32,
    accepted: Instant,
    /// Bytes read after its last line break (a line not ended yet).
    open_line: usize,
    /// Bytes read in the last turn.
    pub(crate) read_last_poll: usize,
}

/// A transport's connections; [`ControlServer`] is told of each one that comes and goes.
pub(crate) struct Connections {
    map: HashMap<ConnId, Connection>,
    next: ConnId,
}

impl Connections {
    pub(crate) fn new() -> Connections {
        Connections {
            map: HashMap::new(),
            next: 1,
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn values(&self) -> impl Iterator<Item = &Connection> {
        self.map.values()
    }

    /// Drops every connection (the server forgets them by itself).
    pub(crate) fn clear(&mut self) {
        self.map.clear();
    }

    /// Closes a connection: what is due is sent if it fits, the server forgets it.
    fn drop_conn(&mut self, conn: ConnId, server: &mut ControlServer) {
        if let Some(mut c) = self.map.remove(&conn) {
            let _ = flush(&mut c.stream, &mut c.out);
            let _ = c.stream.shutdown(Shutdown::Both);
        }
        server.disconnect(conn);
    }

    /// Takes in the connections waiting on `listener`, refusing those over the cap.
    pub(crate) fn accept(&mut self, listener: &TcpListener, server: &mut ControlServer) {
        loop {
            match listener.accept() {
                Ok((stream, peer)) => {
                    if !peer.ip().is_loopback() {
                        continue;
                    }
                    if self.map.len() >= MAX_CONNECTIONS {
                        let _ = stream.shutdown(Shutdown::Both);
                        continue;
                    }
                    if stream.set_nonblocking(true).is_err() {
                        continue;
                    }
                    let _ = stream.set_nodelay(true);
                    let conn = self.next;
                    self.next += 1;
                    self.map.insert(
                        conn,
                        Connection {
                            stream,
                            out: Vec::new(),
                            authenticated: false,
                            errors: 0,
                            accepted: Instant::now(),
                            open_line: 0,
                            read_last_poll: 0,
                        },
                    );
                    // Who connects cannot be told on a port: the token lets it in.
                    server.accept(conn, 0, 0);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    }

    /// Reads what came (at most [`MAX_READ_PER_POLL`] a connection) into the server; the
    /// connections that ended are returned.
    pub(crate) fn read(&mut self, server: &mut ControlServer) -> Vec<ConnId> {
        let mut conns: Vec<ConnId> = self.map.keys().copied().collect();
        conns.sort_unstable();
        let mut gone = Vec::new();
        let mut chunk = [0u8; CHUNK];
        for conn in conns {
            let Some(c) = self.map.get_mut(&conn) else {
                continue;
            };
            let mut data = Vec::new();
            let closed = loop {
                let room = MAX_READ_PER_POLL - data.len();
                if room == 0 {
                    break false;
                }
                match c.stream.read(&mut chunk[..room.min(CHUNK)]) {
                    Ok(0) => break true,
                    Ok(n) => data.extend_from_slice(&chunk[..n]),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break false,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => break true,
                }
            };
            c.read_last_poll = data.len();
            if !data.is_empty() {
                c.open_line = match data.iter().rposition(|&b| b == b'\n') {
                    Some(end) => data.len() - end - 1,
                    None => c.open_line.saturating_add(data.len()),
                };
                server.receive(conn, &data);
            }
            if closed {
                gone.push(conn);
            }
        }
        gone
    }

    /// Does what the server asked: writes and closes; the requests for the app are returned.
    pub(crate) fn carry_out(
        &mut self,
        server: &mut ControlServer,
    ) -> Vec<(Box<ControlRequest>, ControlReply)> {
        let mut requests = Vec::new();
        for action in server.take_actions() {
            match action {
                ServerAction::Write { conn, bytes } => {
                    let Some(c) = self.map.get_mut(&conn) else {
                        continue;
                    };
                    // Before the token nothing is written but errors.
                    if !c.authenticated {
                        c.errors += 1;
                    }
                    let mut alive = c.out.is_empty() || flush(&mut c.stream, &mut c.out);
                    // A slow reader holds no more than the cap (one granted answer may be
                    // larger when nothing else waits).
                    let fits = c.out.len() + bytes.len() <= MAX_PENDING_OUT
                        || (c.authenticated && c.out.is_empty());
                    if alive && fits {
                        c.out.extend_from_slice(&bytes);
                        alive = flush(&mut c.stream, &mut c.out);
                    }
                    let too_many = !c.authenticated && c.errors >= MAX_UNAUTHENTICATED_ERRORS;
                    if !alive || !fits || too_many {
                        self.drop_conn(conn, server);
                    }
                }
                ServerAction::Close { conn } => {
                    if let Some(mut c) = self.map.remove(&conn) {
                        let _ = flush(&mut c.stream, &mut c.out);
                        let _ = c.stream.shutdown(Shutdown::Both);
                    }
                }
                ServerAction::Request { request, reply } => {
                    if request.granted
                        && let Some(c) = self.map.get_mut(&reply.conn())
                    {
                        c.authenticated = true;
                    }
                    requests.push((request, reply));
                }
                ServerAction::Refused { .. } => {}
            }
        }
        for c in self.map.values_mut() {
            if !c.out.is_empty() {
                let _ = flush(&mut c.stream, &mut c.out);
            }
        }
        requests
    }

    /// The connection ended.
    pub(crate) fn forget(&mut self, conn: ConnId, server: &mut ControlServer) {
        server.disconnect(conn);
        self.map.remove(&conn);
    }

    /// Closes the connections that have not shown their token by [`AUTH_DEADLINE`] (as of
    /// `now`) or hold a longer line not ended than [`MAX_UNAUTHENTICATED_LINE`].
    pub(crate) fn expire(&mut self, server: &mut ControlServer, now: Instant) {
        let mut due: Vec<ConnId> = self
            .map
            .iter()
            .filter(|(_, c)| {
                !c.authenticated
                    && (now.saturating_duration_since(c.accepted) >= AUTH_DEADLINE
                        || c.open_line > MAX_UNAUTHENTICATED_LINE)
            })
            .map(|(conn, _)| *conn)
            .collect();
        due.sort_unstable();
        for conn in due {
            self.drop_conn(conn, server);
        }
    }

    /// One turn: connections taken in, read, answered, and the stale ones closed; the
    /// requests for the app are returned.
    pub(crate) fn poll(
        &mut self,
        listener: Option<&TcpListener>,
        server: &mut ControlServer,
    ) -> Vec<(Box<ControlRequest>, ControlReply)> {
        if let Some(listener) = listener {
            self.accept(listener, server);
        }
        let gone = self.read(server);
        let requests = self.carry_out(server);
        for conn in gone {
            self.forget(conn, server);
        }
        self.expire(server, Instant::now());
        requests
    }
}
