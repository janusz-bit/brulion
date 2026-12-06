//! The transport on Unix (`QLocalServer` / `QLocalSocket` of the C++): `std::os::unix::net`
//! sockets and `rustix`'s safe API for what `std` lacks — the peer's credentials (`SO_PEERCRED`)
//! and `kill(pid, 0)` for a lock file's process. No threads, no runtime: sockets are non-blocking
//! and the host calls `poll()` from its loop; the blocking [`ControlClient`] is for the command
//! line. Windows' named pipes with the SID check are left for later.
//!
//! Where a socket may be and who may talk to it is the C++'s: only in a folder of this user that
//! nobody else can write to (a real folder, no symbolic link), the socket file owner-only
//! (0600), connections of other users refused, and a client talks only to this user's process.
//!
//! | Here | C++ |
//! |---|---|
//! | [`SingleInstance`] | `SingleInstance` (the lock file is [`LockFile`], a `QLockFile` with `setStaleLockTime(0)`) |
//! | [`ControlSocketServer`] | `ControlServer`'s `QLocalServer` half, over [`crate::ControlServer`] |
//! | [`ControlClient`] | `ControlClient` (blocking), over [`crate::ClientSession`] |
//! | [`connect_trusted`], [`peer_uid`], [`own_uid`], [`socket_folder_problem`] | `connectToTrusted`, `peerUid`, `ownUid`, `socketFolderProblem` |
//!
//! Known differences: other Unixes than Linux and Android tell no peer uid (`-1`), and are
//! served as Qt serves them there (any peer; the socket file's mode decides); the lock file's
//! stale takeover has a small race a second `.rmlock` file would close.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::{Duration, Instant};

use brulion_qtjson::{Object, Value};

use crate::client::{
    CLIENT_VARIABLE, ClientSession, Response, SOCKET_VARIABLE, TOKEN_VARIABLE, answer_to,
};
use crate::protocol::{
    ControlRequest, FolderFacts, folder_problem, listener_problem, trusted_peer,
    trusted_peer_lenient,
};
use crate::server::{ConnId, ControlReply, ControlServer, GrantScope, ServerAction};

/// Does this system tell the uid of a socket's peer?
const KNOWS_PEERS: bool = cfg!(any(target_os = "linux", target_os = "android"));

/// This process's effective uid.
pub fn own_uid() -> i64 {
    i64::from(rustix::process::geteuid().as_raw())
}

/// The uid of the process at the other end of a connected socket (Linux: `SO_PEERCRED`); -1
/// when it cannot be told.
pub fn peer_uid(stream: &UnixStream) -> i64 {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        if let Ok(credentials) = rustix::net::sockopt::socket_peercred(stream) {
            return i64::from(credentials.uid.as_raw());
        }
    }
    let _ = stream;
    -1
}

/// May the peer talk with this user's process: [`trusted_peer`] where uids are known, else
/// [`trusted_peer_lenient`].
fn trusted(uid: i64, own: i64) -> bool {
    if KNOWS_PEERS {
        trusted_peer(uid, own)
    } else {
        trusted_peer_lenient(uid, own)
    }
}

/// Why a socket of the app must not be at `key` ("" when it may): [`folder_problem`] of the
/// folder as `lstat` finds it.
pub fn socket_folder_problem(key: &str, what: &str) -> String {
    let facts = Path::new(key)
        .parent()
        .and_then(|folder| std::fs::symlink_metadata(folder).ok())
        .map(|m| FolderFacts {
            is_dir: m.file_type().is_dir(),
            uid: i64::from(m.uid()),
            mode: m.mode(),
        });
    folder_problem(key, what, facts, own_uid(), true)
}

/// Connects to the local server at `key`, but only to this user's process: `Ok(None)` when
/// nothing listens there, `Err(why)` when another user's process does (it is told nothing: it
/// could answer in the app's place). The stream has `timeout` as its read and write timeout.
pub fn connect_trusted(key: &str, timeout: Duration) -> Result<Option<UnixStream>, String> {
    let Ok(stream) = UnixStream::connect(key) else {
        return Ok(None);
    };
    let uid = peer_uid(&stream);
    if !trusted(uid, own_uid()) {
        let _ = stream.shutdown(Shutdown::Both);
        return Err(listener_problem(uid, own_uid(), key));
    }
    let timeout = timeout.max(Duration::from_millis(1));
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    Ok(Some(stream))
}

/// 256 random bits from the system (a grant's token).
pub fn random_words() -> [u32; 8] {
    let mut bytes = [0u8; 32];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_err()
    {
        // (No system source: the time and the process make a token no one outside can guess
        // from nothing, though no strong one; a grant is for programs of this user.)
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = ((seed >> ((i % 16) * 8)) as u8)
                ^ (std::process::id() as u8).wrapping_mul(i as u8 | 1);
        }
    }
    let mut words = [0u32; 8];
    for (word, chunk) in words.iter_mut().zip(bytes.chunks_exact(4)) {
        *word = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    words
}

/// A non-blocking listener at `key` (a socket file only the user can use): the folder checked
/// (`what` names the socket in the reason), a live server there kept (`Err`), a socket file left
/// by a crashed run replaced.
fn listen_at(key: &str, what: &str) -> Result<UnixListener, String> {
    let problem = socket_folder_problem(key, what);
    if !problem.is_empty() {
        return Err(problem);
    }
    if UnixStream::connect(key).is_ok() {
        return Err(format!("Another program already listens at {key}"));
    }
    match std::fs::remove_file(key) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Cannot replace {key}: {e}")),
    }
    let listener = UnixListener::bind(key).map_err(|e| format!("Cannot listen at {key}: {e}"))?;
    // Owner only: read and write for the user, nothing for anybody else.
    std::fs::set_permissions(key, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("Cannot restrict {key}: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Cannot listen at {key}: {e}"))?;
    Ok(listener)
}

/// Writes what the socket takes now; what it does not stays in `out`.
fn flush(stream: &mut UnixStream, out: &mut Vec<u8>) -> bool {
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

/// What non-blocking reads gave.
enum Reading {
    Data(Vec<u8>),
    Closed(Vec<u8>),
}

fn read_available(stream: &mut UnixStream) -> Reading {
    let mut data = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return Reading::Closed(data),
            Ok(n) => data.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Reading::Data(data),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Reading::Closed(data),
        }
    }
}

// ---- Lock file ------------------------------------------------------------------------------------

/// Why a lock could not be taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockError {
    /// A live process holds it.
    Held,
    /// The file cannot be made.
    Failed(String),
}

/// A lock file as `QLockFile` keeps one (`<pid>`, the application, the host, one per line),
/// stale only when its process is gone (no age limit: `setStaleLockTime(0)`); released (the file
/// removed) on drop.
#[derive(Debug)]
pub struct LockFile {
    path: String,
}

impl LockFile {
    /// Takes the lock at `path`: a lock left by a crashed process is taken over, a live one never.
    pub fn try_lock(path: &str) -> Result<LockFile, LockError> {
        for _ in 0..3 {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)
            {
                Ok(mut file) => {
                    let host =
                        std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
                    let host = if host.trim().is_empty() {
                        "localhost"
                    } else {
                        host.trim()
                    };
                    let body = format!("{}\nbrulion\n{host}\n", std::process::id());
                    if let Err(e) = file.write_all(body.as_bytes()) {
                        let _ = std::fs::remove_file(path);
                        return Err(LockError::Failed(e.to_string()));
                    }
                    return Ok(LockFile {
                        path: path.to_owned(),
                    });
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    let content = std::fs::read_to_string(path).unwrap_or_default();
                    // (An empty file: its maker is writing it right now.)
                    let pid = content
                        .lines()
                        .next()
                        .and_then(|l| l.trim().parse::<i32>().ok());
                    let Some(pid) = pid.and_then(rustix::process::Pid::from_raw) else {
                        return Err(LockError::Held);
                    };
                    match rustix::process::test_kill_process(pid) {
                        Err(rustix::io::Errno::SRCH) => {
                            // Stale: taken over — if nobody did meanwhile.
                            if std::fs::read_to_string(path).unwrap_or_default() == content {
                                let _ = std::fs::remove_file(path);
                            }
                        }
                        _ => return Err(LockError::Held),
                    }
                }
                Err(e) => return Err(LockError::Failed(e.to_string())),
            }
        }
        Err(LockError::Held)
    }
}

impl Drop for LockFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

// ---- Single instance ------------------------------------------------------------------------------

/// What [`SingleInstance::poll`] saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SingleInstanceEvent {
    /// A message line (trimmed, not empty) of a second launch or `brulion-cli`.
    Message(Vec<u8>),
    /// The primary dropped a connection of another user (`uid`; -1: its credentials could not be
    /// read).
    Refused(i64),
}

#[derive(Debug)]
struct Incoming {
    stream: UnixStream,
    buffer: Vec<u8>,
}

/// One Brulion per user session on the desktop. Messages are short lines of UTF-8 (`activate`,
/// `capture`, `open {…}`: [`crate::appmessage`]). The primary holds a lock file next to the
/// socket; a crashed instance's stale lock and socket are replaced, a live primary is never taken
/// over. The socket lives in the user's runtime folder and nowhere else
/// ([`socket_folder_problem`]); both ends talk only to this user's processes.
#[derive(Debug)]
pub struct SingleInstance {
    key: String,
    error: String,
    listener: Option<UnixListener>,
    lock: Option<LockFile>,
    incoming: Vec<Incoming>,
}

impl SingleInstance {
    pub fn new(key: &str) -> SingleInstance {
        SingleInstance {
            key: key.to_owned(),
            error: String::new(),
            listener: None,
            lock: None,
            incoming: Vec::new(),
        }
    }

    /// `SingleInstance::keyFor` in the process's runtime folder.
    pub fn key_for(app_data_dir: &str) -> String {
        crate::instance::key_for(app_data_dir, &crate::instance::runtime_folder())
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// Why the last [`SingleInstance::send_to_primary`], [`SingleInstance::is_primary_running`] or
    /// [`SingleInstance::listen`] failed, when not because no primary listened or another one is
    /// the primary; "" otherwise.
    pub fn error_string(&self) -> &str {
        &self.error
    }

    /// Delivers `message` to a running primary instance of this user. False when there is none,
    /// or with [`SingleInstance::error_string`] when another user's process listens at the key
    /// (nothing sent).
    pub fn send_to_primary(&mut self, message: &[u8], timeout: Duration) -> bool {
        let mut stream = match self.connect(timeout) {
            Some(stream) => stream,
            None => return false,
        };
        let mut line = message.to_vec();
        line.push(b'\n');
        let _ = stream.write_all(&line);
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Both);
        true
    }

    /// Does a primary instance of this user listen at this key? (Connects without sending
    /// anything; another user's process: false, with the error.)
    pub fn is_primary_running(&mut self, timeout: Duration) -> bool {
        match self.connect(timeout) {
            Some(stream) => {
                let _ = stream.shutdown(Shutdown::Both);
                true
            }
            None => false,
        }
    }

    fn connect(&mut self, timeout: Duration) -> Option<UnixStream> {
        self.error.clear();
        match connect_trusted(&self.key, timeout) {
            Ok(stream) => stream,
            Err(problem) => {
                self.error = problem;
                None
            }
        }
    }

    /// Becomes the primary instance. False when another instance is the primary already (it won
    /// a simultaneous start: send it the message instead; the error is empty), or with the error
    /// when the single instance cannot be had here: the key is not in a folder only this user
    /// can change, or the lock file or the socket cannot be created — run without it.
    pub fn listen(&mut self) -> bool {
        if self.listener.is_some() {
            return true;
        }
        self.error = socket_folder_problem(&self.key, "the single-instance socket");
        if !self.error.is_empty() {
            return false;
        }
        // The lock decides who is primary: the socket alone cannot (two launches at the same
        // moment would both "win").
        let lock_path = format!("{}.lock", self.key);
        let lock = match LockFile::try_lock(&lock_path) {
            Ok(lock) => lock,
            Err(LockError::Held) => return false, // another instance is the primary (or becoming it)
            Err(LockError::Failed(_)) => {
                self.error = format!("Cannot create the lock file {lock_path}");
                return false;
            }
        };
        let _ = std::fs::remove_file(&self.key); // a socket file left behind by a crashed instance
        match UnixListener::bind(&self.key).and_then(|l| {
            std::fs::set_permissions(&self.key, std::fs::Permissions::from_mode(0o600))?;
            l.set_nonblocking(true)?;
            Ok(l)
        }) {
            Ok(listener) => {
                self.listener = Some(listener);
                self.lock = Some(lock);
                true
            }
            Err(e) => {
                self.error = format!("Cannot listen at {}: {e}", self.key);
                false
            }
        }
    }

    pub fn is_listening(&self) -> bool {
        self.listener.is_some()
    }

    /// Accepts what came and reads what was sent: the message lines, and the connections of other
    /// users that were dropped unheard.
    pub fn poll(&mut self) -> Vec<SingleInstanceEvent> {
        let mut events = Vec::new();
        let Some(listener) = &self.listener else {
            return events;
        };
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    let uid = peer_uid(&stream);
                    if !trusted(uid, own_uid()) {
                        events.push(SingleInstanceEvent::Refused(uid));
                        continue;
                    }
                    if stream.set_nonblocking(true).is_ok() {
                        self.incoming.push(Incoming {
                            stream,
                            buffer: Vec::new(),
                        });
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        let mut open = Vec::new();
        for mut conn in std::mem::take(&mut self.incoming) {
            let (data, closed) = match read_available(&mut conn.stream) {
                Reading::Data(data) => (data, false),
                Reading::Closed(data) => (data, true),
            };
            conn.buffer.extend_from_slice(&data);
            // The sender disconnects right after writing: read what is left first.
            while let Some(end) = conn.buffer.iter().position(|&b| b == b'\n') {
                let raw: Vec<u8> = conn.buffer.drain(..=end).collect();
                let trimmed = raw.trim_ascii();
                if !trimmed.is_empty() {
                    events.push(SingleInstanceEvent::Message(trimmed.to_vec()));
                }
            }
            if !closed {
                open.push(conn);
            }
        }
        self.incoming = open;
        events
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // The socket goes before the lock (released after this): a launch that took the lock in
        // between would lose its own new socket file to this server's removal of it.
        if self.listener.take().is_some() {
            let _ = std::fs::remove_file(&self.key);
        }
        self.incoming.clear();
        self.lock = None;
    }
}

// ---- The control socket's server ------------------------------------------------------------------

/// What [`ControlSocketServer::poll`] saw.
#[derive(Debug, PartialEq)]
pub enum ControlEvent {
    /// A request the app is to answer through [`ControlSocketServer::answer_ok`] /
    /// [`ControlSocketServer::answer_fail`].
    Request {
        request: Box<ControlRequest>,
        reply: ControlReply,
    },
    /// A connection of another user was refused (its uid).
    Refused(i64),
}

#[derive(Debug)]
struct Connection {
    stream: UnixStream,
    out: Vec<u8>,
}

/// The remote control's socket: a [`ControlServer`] on a Unix socket at
/// `controlKeyFor(<single-instance key>)` in the user's runtime folder — only there, never in
/// the shared temp folder —, the socket file owner-only (0600), connections of other users
/// refused. It never takes over a socket another live server holds (a second Brulion run with
/// `--no-single-instance`): [`ControlSocketServer::listen`] fails then.
#[derive(Debug)]
pub struct ControlSocketServer {
    server: ControlServer,
    listener: Option<UnixListener>,
    path: String,
    connections: HashMap<ConnId, Connection>,
    next_conn: ConnId,
    error: String,
}

impl Default for ControlSocketServer {
    fn default() -> ControlSocketServer {
        ControlSocketServer::new()
    }
}

impl ControlSocketServer {
    /// Not listening, with a handler (the app answers every request).
    pub fn new() -> ControlSocketServer {
        let mut server = ControlServer::new();
        server.set_has_handler(true);
        ControlSocketServer {
            server,
            listener: None,
            path: String::new(),
            connections: HashMap::new(),
            next_conn: 1,
            error: String::new(),
        }
    }

    /// The server's state (for [`ControlServer::set_has_handler`], grants …).
    pub fn server_mut(&mut self) -> &mut ControlServer {
        &mut self.server
    }

    /// Listens at `key` (a socket path in a folder only this user can change). False with
    /// [`ControlSocketServer::error_string`] for a bare name or a folder others can write to,
    /// when another server answers there or the socket cannot be created.
    pub fn listen(&mut self, key: &str) -> bool {
        self.close();
        match listen_at(key, "the remote control") {
            Ok(listener) => {
                self.listener = Some(listener);
                self.path = key.to_owned();
                self.error.clear();
                true
            }
            Err(e) => {
                self.error = e;
                false
            }
        }
    }

    /// Stops listening and drops every connection (the socket file is removed). Grants stay.
    pub fn close(&mut self) {
        self.connections.clear();
        self.server.close_all();
        let _ = self.server.take_actions();
        if self.listener.take().is_some() {
            let _ = std::fs::remove_file(&self.path);
        }
        self.path.clear();
    }

    pub fn is_listening(&self) -> bool {
        self.listener.is_some()
    }

    /// The socket file ("" when not listening).
    pub fn socket_path(&self) -> &str {
        &self.path
    }

    pub fn error_string(&self) -> &str {
        &self.error
    }

    /// [`ControlServer::set_open`].
    pub fn set_open(&mut self, open: bool) {
        self.server.set_open(open);
    }

    /// A new grant for `client`: its token (256 random bits, hex).
    pub fn add_grant(&mut self, client: &str, scope: GrantScope) -> String {
        self.server.add_grant(client, scope, random_words())
    }

    /// [`ControlServer::revoke_grant`].
    pub fn revoke_grant(&mut self, token: &str) -> bool {
        self.server.revoke_grant(token)
    }

    /// Answers a request with a result; false when it was answered already or its client left.
    pub fn answer_ok(&mut self, reply: &ControlReply, result: &Value) -> bool {
        let sent = self.server.answer_ok(reply, result);
        self.carry_out(&mut Vec::new());
        sent
    }

    /// Answers a request with an error.
    pub fn answer_fail(
        &mut self,
        reply: &ControlReply,
        code: &str,
        message: &str,
        details: &Object,
    ) -> bool {
        let sent = self.server.answer_fail(reply, code, message, details);
        self.carry_out(&mut Vec::new());
        sent
    }

    /// The client of `reply` is still connected.
    pub fn is_connected(&self, reply: &ControlReply) -> bool {
        self.server.is_connected(reply)
    }

    /// Accepts connections, reads what they sent and writes what is to go: the requests the app
    /// is to answer, and the refusals.
    pub fn poll(&mut self) -> Vec<ControlEvent> {
        let mut events = Vec::new();
        if let Some(listener) = &self.listener {
            let own = own_uid();
            loop {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if stream.set_nonblocking(true).is_err() {
                            continue;
                        }
                        let conn = self.next_conn;
                        self.next_conn += 1;
                        let uid = if KNOWS_PEERS { peer_uid(&stream) } else { own };
                        self.connections.insert(
                            conn,
                            Connection {
                                stream,
                                out: Vec::new(),
                            },
                        );
                        self.server.accept(conn, uid, own);
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        }
        let mut ids: Vec<ConnId> = self.connections.keys().copied().collect();
        ids.sort_unstable();
        let mut gone = Vec::new();
        for conn in ids {
            let Some(c) = self.connections.get_mut(&conn) else {
                continue;
            };
            match read_available(&mut c.stream) {
                Reading::Data(data) => {
                    if !data.is_empty() {
                        self.server.receive(conn, &data);
                    }
                }
                Reading::Closed(data) => {
                    if !data.is_empty() {
                        self.server.receive(conn, &data);
                    }
                    gone.push(conn);
                }
            }
        }
        self.carry_out(&mut events);
        for conn in gone {
            self.server.disconnect(conn);
            self.connections.remove(&conn);
        }
        events
    }

    /// Does what the server asked: writes, closes; requests and refusals into `events`.
    fn carry_out(&mut self, events: &mut Vec<ControlEvent>) {
        for action in self.server.take_actions() {
            match action {
                ServerAction::Write { conn, bytes } => {
                    if let Some(c) = self.connections.get_mut(&conn) {
                        c.out.extend_from_slice(&bytes);
                        if !flush(&mut c.stream, &mut c.out) {
                            self.connections.remove(&conn);
                            self.server.disconnect(conn);
                        }
                    }
                }
                ServerAction::Close { conn } => {
                    if let Some(mut c) = self.connections.remove(&conn) {
                        let _ = flush(&mut c.stream, &mut c.out);
                        let _ = c.stream.shutdown(Shutdown::Both);
                    }
                }
                ServerAction::Request { request, reply } => {
                    events.push(ControlEvent::Request { request, reply })
                }
                ServerAction::Refused { uid } => events.push(ControlEvent::Refused(uid)),
            }
        }
        // What a slow reader has not taken yet.
        for c in self.connections.values_mut() {
            if !c.out.is_empty() {
                let _ = flush(&mut c.stream, &mut c.out);
            }
        }
    }
}

impl Drop for ControlSocketServer {
    fn drop(&mut self) {
        self.close();
    }
}

// ---- The blocking client ----------------------------------------------------------------------------

/// One connection to the running app's control socket, requests answered in turn (blocking: for
/// `brulion-cli` and tests, never inside the app). Who it is: the environment's
/// `BRULION_APP_TOKEN` / `BRULION_APP_CLIENT` or [`ControlClient::set_identity`]; `connect` then
/// sends them in a `hello` first.
#[derive(Debug)]
pub struct ControlClient {
    key: String,
    error: String,
    session: ClientSession,
    stream: Option<UnixStream>,
    buffer: Vec<u8>,
}

impl ControlClient {
    /// A client of the socket at `key`, with the process environment's identity.
    pub fn new(key: &str) -> ControlClient {
        ControlClient::with_environment(key, |name| std::env::var(name).ok())
    }

    /// A client whose identity is read through `get` (an environment of its own).
    pub fn with_environment(key: &str, get: impl Fn(&str) -> Option<String>) -> ControlClient {
        ControlClient {
            key: key.to_owned(),
            error: String::new(),
            session: ClientSession::from_environment(get),
            stream: None,
            buffer: Vec::new(),
        }
    }

    /// The tunnel's socket from the environment ("" none: the app of this desktop).
    pub fn tunnel_socket() -> String {
        std::env::var(SOCKET_VARIABLE)
            .unwrap_or_default()
            .trim()
            .to_owned()
    }

    /// Who [`ControlClient::connect`] says it is; "" sends nothing of it.
    pub fn set_identity(&mut self, token: &str, client: &str) {
        self.session.set_identity(token, client);
    }

    pub fn token(&self) -> &str {
        self.session.token()
    }

    pub fn client(&self) -> &str {
        self.session.client()
    }

    /// Why [`ControlClient::connect`] refused the socket ("" when nothing listened or it
    /// connected).
    pub fn error_string(&self) -> &str {
        &self.error
    }

    pub fn is_connected(&self) -> bool {
        self.stream.is_some()
    }

    /// Connects to the app. False when nothing listens (no app, or its remote control is off), or
    /// with the error when another user's process listens there (never talked to).
    pub fn connect(&mut self, timeout: Duration) -> bool {
        self.session.reset();
        self.buffer.clear();
        self.error.clear();
        self.stream = match connect_trusted(&self.key, timeout) {
            Ok(stream) => stream,
            Err(problem) => {
                self.error = problem;
                None
            }
        };
        if self.stream.is_none() {
            return false;
        }
        if let Some(who) = self.session.hello_params() {
            let hello = self.send("hello", &who, timeout.max(Duration::from_secs(5)));
            if !hello.ok && !hello.transport_error {
                self.session.refuse(hello);
            }
        }
        true
    }

    /// Sends one request and waits for its response (other responses are skipped). `timeout`:
    /// how long to wait for it (a `waitFor` request should allow its own time and a margin).
    pub fn call(&mut self, method: &str, params: &Object, timeout: Duration) -> Response {
        if let Some(refusal) = self.session.refusal() {
            return refusal.clone();
        }
        self.send(method, params, timeout)
    }

    fn send(&mut self, method: &str, params: &Object, timeout: Duration) -> Response {
        let (id, line) = self.session.next_request(method, params);
        let Some(stream) = self.stream.as_mut() else {
            return Response::transport_failure("disconnected", "Not connected to the app");
        };
        let _ = stream.set_write_timeout(Some(timeout.max(Duration::from_millis(1))));
        if stream.write_all(&line).is_err() {
            return Response::transport_failure("disconnected", "The request could not be sent");
        }
        let deadline = Instant::now() + timeout;
        loop {
            while let Some(end) = self.buffer.iter().position(|&b| b == b'\n') {
                let raw: Vec<u8> = self.buffer.drain(..=end).collect();
                if let Some(response) = answer_to(&raw, id) {
                    return response;
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return Response::transport_failure("no_answer", "The app did not answer in time");
            }
            let Some(stream) = self.stream.as_mut() else {
                return Response::transport_failure(
                    "disconnected",
                    "The app closed the connection",
                );
            };
            let _ = stream.set_read_timeout(Some((deadline - now).max(Duration::from_millis(1))));
            let mut chunk = [0u8; 16 * 1024];
            match stream.read(&mut chunk) {
                Ok(0) => {
                    self.stream = None;
                    return Response::transport_failure(
                        "disconnected",
                        "The app closed the connection",
                    );
                }
                Ok(n) => self.buffer.extend_from_slice(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) => {}
                Err(_) => {
                    self.stream = None;
                    return Response::transport_failure(
                        "disconnected",
                        "The app closed the connection",
                    );
                }
            }
        }
    }
}

impl Drop for ControlClient {
    fn drop(&mut self) {
        if let Some(stream) = self.stream.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// The names of the environment variables a client reads (`BRULION_APP_TOKEN`,
/// `BRULION_APP_CLIENT`), for hosts that set them for a program they start.
pub const IDENTITY_VARIABLES: [&str; 2] = [TOKEN_VARIABLE, CLIENT_VARIABLE];
