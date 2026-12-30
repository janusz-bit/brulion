//! Control transport trait, Unix socket server, and Windows/test loopback share server.

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test
))]
use std::sync::atomic::Ordering;

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use brulion_ipc::protocol::ControlRequest;
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use brulion_ipc::server::ControlReply;
#[cfg(any(windows, test))]
use brulion_ipc::server::GrantScope;
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use brulion_qtjson::{Object as QtObject, Value as QtValue};

#[cfg(any(windows, test))]
use super::loopback;
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
use super::runtime::{GrantCommand, IpcShared};

// ---------------------------------------------------------------------------
// The control protocol's loop
// ---------------------------------------------------------------------------

/// A way control requests reach the app: the user's socket (Unix), or — in builds for the app's
/// own end-to-end tests — a loopback port (`crate::e2e_control`).
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(crate) trait ControlTransport: Send {
    /// Whether it is to listen now.
    fn wanted(&self, shared: &IpcShared) -> bool;
    /// The app's own remote control, whose state the settings show (`ipc_get_status`).
    fn is_main(&self) -> bool;
    /// Starts listening; false with [`ControlTransport::error`].
    fn listen(&mut self) -> bool;
    /// Stops listening and drops every connection.
    fn close(&mut self);
    /// Where it listens (a socket's path, a port), for the event log.
    fn address(&self) -> String;
    fn error(&self) -> String;
    /// Reads and writes what is due; the requests the app is to answer.
    fn poll(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)>;
    fn answer_ok(&mut self, reply: &ControlReply, result: &QtValue) -> bool;
    fn answer_fail(
        &mut self,
        reply: &ControlReply,
        code: &str,
        message: &str,
        details: &QtObject,
    ) -> bool;
    /// The client of `reply` is still there.
    fn is_connected(&self, reply: &ControlReply) -> bool;
    /// Updates open/closed status (general remote control vs grant-only) before/during listening.
    fn sync_open(&mut self, _shared: &IpcShared) {}
    /// Applies queued scoped grant add/revoke operations while listening.
    fn process_grant_commands(&mut self, _shared: &IpcShared) {}
    /// It serves the grants of [`IpcRuntime::issue_share_grant`]: when it cannot listen, the
    /// grants asked for are refused at once instead of waiting out their time.
    fn issues_grants(&self) -> bool {
        false
    }
}

/// The remote control's socket in the user's runtime folder, open while the setting (or
/// `--remote-control`) says so, or listening in grant-only mode while scoped share grants are
/// active.
#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
pub(super) struct UnixControl {
    pub(super) server: brulion_ipc::transport::ControlSocketServer,
    pub(super) key: String,
}

#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
impl ControlTransport for UnixControl {
    fn wanted(&self, shared: &IpcShared) -> bool {
        shared.enabled.load(Ordering::Relaxed) || shared.active_grants.load(Ordering::SeqCst) > 0
    }

    fn is_main(&self) -> bool {
        true
    }

    fn listen(&mut self) -> bool {
        self.server.listen(&self.key)
    }

    fn sync_open(&mut self, shared: &IpcShared) {
        self.server.set_open(shared.enabled.load(Ordering::Relaxed));
    }

    fn issues_grants(&self) -> bool {
        true
    }

    fn process_grant_commands(&mut self, shared: &IpcShared) {
        let cmds = std::mem::take(
            &mut *shared
                .grant_commands
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for cmd in cmds {
            match cmd {
                GrantCommand::Add {
                    client,
                    scope,
                    reply,
                } => {
                    let token = self.server.add_grant(&client, scope);
                    let sock = self.server.socket_path().to_owned();
                    let _ = reply.send(Ok((sock, token)));
                }
                GrantCommand::Revoke { token } => {
                    let _ = self.server.revoke_grant(&token);
                }
            }
        }
    }

    fn close(&mut self) {
        self.server.close();
    }

    fn address(&self) -> String {
        self.server.socket_path().to_owned()
    }

    fn error(&self) -> String {
        self.server.error_string().to_owned()
    }

    fn poll(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)> {
        use brulion_ipc::transport::ControlEvent;

        self.server
            .poll()
            .into_iter()
            .filter_map(|event| match event {
                ControlEvent::Request { request, reply } => Some((request, reply)),
                ControlEvent::Refused(_) => None,
            })
            .collect()
    }

    fn answer_ok(&mut self, reply: &ControlReply, result: &QtValue) -> bool {
        self.server.answer_ok(reply, result)
    }

    fn answer_fail(
        &mut self,
        reply: &ControlReply,
        code: &str,
        message: &str,
        details: &QtObject,
    ) -> bool {
        self.server.answer_fail(reply, code, message, details)
    }

    fn is_connected(&self, reply: &ControlReply) -> bool {
        self.server.is_connected(reply)
    }
}

/// The scheme of a loopback address in `BRULION_APP_SOCKET` (`tcp://127.0.0.1:<port>`), which
/// `brulion-cli acp serve` (`serve_runtime.rs`, `AppSocketBridge`) connects to instead of a Unix
/// socket's path.
pub const LOOPBACK_SHARE_SCHEME: &str = "tcp://";

/// 256 random bits from the system (a share grant's token).
#[cfg(any(windows, test))]
fn loopback_random_words() -> [u32; 8] {
    let bytes = brulion_crypto::random_bytes(32, None);
    let mut words = [0u32; 8];
    let (quads, _) = bytes.as_chunks::<4>();
    for (word, quad) in words.iter_mut().zip(quads) {
        *word = u32::from_be_bytes(*quad);
    }
    words
}

/// The agent sharing's grants where the app has no control socket (Windows): the control
/// protocol on `127.0.0.1:<a free port>`, listening only while a share grant is held
/// ([`IpcRuntime::issue_share_grant`]) and closed again when the last one is revoked.
/// Every local user can reach a loopback port and who connects cannot be told there, so the
/// server is never open: a connection is answered nothing but `unauthorized` until its
/// `hello {token}` shows a live grant's token (256 random bits, compared in constant time), and
/// the grants are of [`GrantScope::Share`] alone — `hello` and the methods marked `share`, as on
/// the Unix socket. A revoked grant's connections are dropped and its token refused. The general
/// remote control (the setting, `--remote-control`) is never served here.
#[cfg(any(windows, test))]
pub(crate) struct LoopbackShareControl {
    pub(super) server: brulion_ipc::server::ControlServer,
    listener: Option<std::net::TcpListener>,
    pub(super) connections: loopback::Connections,
    port: u16,
    error: String,
}

#[cfg(any(windows, test))]
impl LoopbackShareControl {
    pub(crate) fn new() -> LoopbackShareControl {
        let mut server = brulion_ipc::server::ControlServer::new();
        server.set_has_handler(true);
        // Never open: only a share grant's holder is answered.
        server.set_open(false);
        LoopbackShareControl {
            server,
            listener: None,
            connections: loopback::Connections::new(),
            port: 0,
            error: String::new(),
        }
    }

    /// Where `brulion-cli acp serve` connects (`BRULION_APP_SOCKET`): "" when not listening.
    fn share_address(&self) -> String {
        if self.listener.is_none() {
            return String::new();
        }
        format!("{LOOPBACK_SHARE_SCHEME}127.0.0.1:{}", self.port)
    }

    /// Does what the server asked: writes and closes; the requests for the app are returned.
    fn carry_out(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)> {
        self.connections.carry_out(&mut self.server)
    }
}

#[cfg(any(windows, test))]
impl ControlTransport for LoopbackShareControl {
    fn wanted(&self, shared: &IpcShared) -> bool {
        shared.active_grants.load(Ordering::SeqCst) > 0
    }

    fn is_main(&self) -> bool {
        false
    }

    fn listen(&mut self) -> bool {
        self.close();
        let bound =
            std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).and_then(|listener| {
                listener.set_nonblocking(true)?;
                let port = listener.local_addr()?.port();
                Ok((listener, port))
            });
        match bound {
            Ok((listener, port)) => {
                self.listener = Some(listener);
                self.port = port;
                self.error.clear();
                true
            }
            Err(e) => {
                self.error = format!("the agent sharing's loopback port: {e}");
                false
            }
        }
    }

    fn process_grant_commands(&mut self, shared: &IpcShared) {
        let cmds = std::mem::take(
            &mut *shared
                .grant_commands
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for cmd in cmds {
            match cmd {
                GrantCommand::Add {
                    client,
                    scope,
                    reply,
                } => {
                    // Whatever is asked, a loopback port carries the agent sharing alone.
                    let scope = match scope {
                        GrantScope::Share => GrantScope::Share,
                        _ => {
                            let _ = reply
                                .send(Err("only the agent sharing is served on the loopback port"
                                    .to_owned()));
                            continue;
                        }
                    };
                    let token = self
                        .server
                        .add_grant(&client, scope, loopback_random_words());
                    let _ = reply.send(Ok((self.share_address(), token)));
                }
                GrantCommand::Revoke { token } => {
                    let _ = self.server.revoke_grant(&token);
                }
            }
        }
    }

    fn issues_grants(&self) -> bool {
        true
    }

    fn close(&mut self) {
        self.connections.clear();
        self.server.close_all();
        let _ = self.server.take_actions();
        self.listener = None;
        self.port = 0;
    }

    fn address(&self) -> String {
        self.share_address()
    }

    fn error(&self) -> String {
        self.error.clone()
    }

    fn poll(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)> {
        self.connections
            .poll(self.listener.as_ref(), &mut self.server)
    }

    fn answer_ok(&mut self, reply: &ControlReply, result: &QtValue) -> bool {
        let sent = self.server.answer_ok(reply, result);
        let _ = self.carry_out();
        sent
    }

    fn answer_fail(
        &mut self,
        reply: &ControlReply,
        code: &str,
        message: &str,
        details: &QtObject,
    ) -> bool {
        let sent = self.server.answer_fail(reply, code, message, details);
        let _ = self.carry_out();
        sent
    }

    fn is_connected(&self, reply: &ControlReply) -> bool {
        self.server.is_connected(reply)
    }
}
