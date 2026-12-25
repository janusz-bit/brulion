//! Real OS runtime adapters for `brulion-cli acp serve`:
//!
//! * [`AppSocketBridge`] — pumps [`AcpHost::take_app_actions`] over a non-blocking Unix domain
//!   socket, or the app's loopback port (`tcp://127.0.0.1:<port>`, Windows) (`BRULION_APP_SOCKET`) so `GET /acp/v1/chats`, `chats/page`, `chats/send`,
//!   `chats/start`, `chats/stop`, `chats/answer`, `chats/option`, and `chats/resume` relay live
//!   to the running Brulion desktop app.
//! * [`StdAgentSpawner`] / [`StdCommandSpawner`] — spawn real ACP agent processes and
//!   `terminal/create` commands, delivering stdout/stderr/exit back into [`AcpHost`] via an
//!   `mpsc` channel.
//! * [`StdGitBackend`] — executes `git` / `gh` commands directly (never a shell) for remote Code
//!   mode projects (`GET /projects/<id>/branches|changes|diff`, `POST .../worktrees|commit|push|pr|revert`,
//!   and pre-turn checkpoints).
//! * [`probe_tailscale`] — queries local `tailscaled` via `brulion-tailscale::local_api::LocalApi`.

use std::collections::{HashMap, VecDeque};
use std::env;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::context::Context;
use brulion_acp::OWN_APP_TOKEN_VARIABLE;
use brulion_app_terminal::shell::{is_appimage_variable, shell_kind, shell_launch};
use brulion_cli_serve::acp::host::{
    AcpHost, AgentProcess, AgentSpawner, CommandProcess, CommandSpawner, GitBackend, GitBranchList,
    GitChangesReport, GitCommitRequest, GitFileChange, GitFileTexts, GitFileTextsRequest, GitOp,
    GitOutcome, GitPullRequest, GitRepoInfo, GitRestoreReport, GitStatusReport, GitWorktreeList,
    program_file_name,
};
use brulion_cli_serve::acp::terminals::{PtyFactory, PtyProcess};
use brulion_cli_serve::acp::trust::LocalApiWhois;
use brulion_gitcli::{
    Change, ForkTarget, branch_format, change_of, fork_target, is_safe_relative_path,
    is_valid_branch_name, is_valid_checkpoint_id, looks_binary, parse_branches, parse_numstat,
    parse_pull_request_url, parse_remotes, parse_status, parse_worktrees,
};
use brulion_ipc::async_client::ClientAction;
use brulion_ipc::client::{
    CHAT_TOKEN_VARIABLE, CLIENT_VARIABLE, DEVICE_VARIABLE, SHARE_TOKEN_VARIABLE, SOCKET_VARIABLE,
    TOKEN_VARIABLE,
};
use brulion_tailscale::Status as TailscaleStatus;
use brulion_tailscale::local_api::{
    Environment as TsEnv, LocalApi, LocalSocket as TsSocket, ProgramOutput, SocketError,
    SpawnError, Spawner as TsSpawner, default_program as default_ts_program,
    default_socket_path as default_ts_socket,
};

// ---------------------------------------------------------------------------
// Desktop app IPC socket bridge (`BRULION_APP_SOCKET`)
// ---------------------------------------------------------------------------

/// The scheme of a loopback address in `BRULION_APP_SOCKET` (`tcp://127.0.0.1:<port>`): the
/// desktop app's agent-sharing grant where it has no Unix socket (Windows,
/// `src-tauri/src/ipc_server.rs` `LoopbackShareControl`). Anything else is a Unix socket's path.
pub(crate) const LOOPBACK_SHARE_SCHEME: &str = "tcp://";

/// How long connecting to the app's loopback port may take.
const LOOPBACK_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

/// Where `BRULION_APP_SOCKET` points: `Ok(Some(addr))` for a loopback port, `Ok(None)` for a
/// Unix socket's path, and an error for a `tcp://` address that is no loopback `IP:port` — the
/// share grant's token is never sent off this machine.
pub(crate) fn loopback_share_address(socket: &str) -> Result<Option<SocketAddr>, String> {
    let Some(rest) = socket.strip_prefix(LOOPBACK_SHARE_SCHEME) else {
        return Ok(None);
    };
    let addr: SocketAddr = rest
        .parse()
        .map_err(|_| format!("not a loopback IP address and port: {socket}"))?;
    if !addr.ip().is_loopback() || addr.port() == 0 {
        return Err(format!(
            "refusing a desktop app address off this machine: {socket}"
        ));
    }
    Ok(Some(addr))
}

/// The connection to the desktop app: its Unix socket, or its loopback port.
#[derive(Debug)]
enum AppStream {
    #[cfg(unix)]
    Unix(UnixStream),
    Tcp(TcpStream),
}

impl Read for AppStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(unix)]
            AppStream::Unix(s) => s.read(buf),
            AppStream::Tcp(s) => s.read(buf),
        }
    }
}

impl Write for AppStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(unix)]
            AppStream::Unix(s) => s.write(buf),
            AppStream::Tcp(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            #[cfg(unix)]
            AppStream::Unix(s) => s.flush(),
            AppStream::Tcp(s) => s.flush(),
        }
    }
}

/// Connects to the app at `socket`: the stream and the listener's and this process's uids for
/// [`AcpHost::app_connected`].
fn connect_app(socket: &str) -> Result<(AppStream, i64, i64), String> {
    if let Some(addr) = loopback_share_address(socket)? {
        let stream = TcpStream::connect_timeout(&addr, LOOPBACK_CONNECT_TIMEOUT)
            .map_err(|e| e.to_string())?;
        stream.set_nonblocking(true).map_err(|e| e.to_string())?;
        let _ = stream.set_nodelay(true);
        // Who listens on a port cannot be told: the app answers nothing before `hello` shows
        // the share grant's token, and the grant covers the agent sharing's methods alone.
        return Ok((AppStream::Tcp(stream), 0, 0));
    }
    #[cfg(unix)]
    {
        let stream = UnixStream::connect(socket).map_err(|e| e.to_string())?;
        let peer = brulion_ipc::transport::peer_uid(&stream);
        let own = brulion_ipc::transport::own_uid();
        stream.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok((AppStream::Unix(stream), peer, own))
    }
    #[cfg(not(unix))]
    {
        Err(format!(
            "Unix domain sockets are unavailable on this platform; expected {LOOPBACK_SHARE_SCHEME}127.0.0.1:<port>"
        ))
    }
}

/// Minimal host interface driven by [`AppSocketBridge`], implemented by [`AcpHost`] and test
/// doubles in `app_bridge_tests`.
trait AppLinkHost {
    fn take_app_actions(&mut self) -> Vec<ClientAction>;
    fn app_connected(&mut self, peer_uid: i64, own_uid: i64);
    fn app_socket_error(&mut self, why: &str);
    fn app_closed(&mut self);
    fn app_received(&mut self, bytes: &[u8]);
}

impl AppLinkHost for AcpHost {
    fn take_app_actions(&mut self) -> Vec<ClientAction> {
        AcpHost::take_app_actions(self)
    }

    fn app_connected(&mut self, peer_uid: i64, own_uid: i64) {
        AcpHost::app_connected(self, peer_uid, own_uid);
    }

    fn app_socket_error(&mut self, why: &str) {
        AcpHost::app_socket_error(self, why);
    }

    fn app_closed(&mut self) {
        AcpHost::app_closed(self);
    }

    fn app_received(&mut self, bytes: &[u8]) {
        AcpHost::app_received(self, bytes);
    }
}

/// Non-blocking bridge driving `AcpHost`'s `AsyncControlClient` over the desktop app's Unix
/// socket or, where it has none (Windows), its loopback port ([`LOOPBACK_SHARE_SCHEME`]).
#[derive(Debug)]
pub(crate) struct AppSocketBridge {
    socket_path: String,
    stream: Option<AppStream>,
    write_queue: VecDeque<u8>,
    pending_connect: bool,
}

impl AppSocketBridge {
    pub(crate) fn new(socket_path: String) -> Self {
        Self {
            socket_path,
            stream: None,
            write_queue: VecDeque::new(),
            pending_connect: false,
        }
    }

    pub(crate) fn pump(&mut self, host: &mut AcpHost) -> bool {
        self.pump_host(host)
    }

    fn apply_action(&mut self, action: ClientAction) {
        match action {
            ClientAction::Connect => {
                self.stream = None;
                self.write_queue.clear();
                self.pending_connect = true;
            }
            ClientAction::Write(bytes) => {
                if self.stream.is_some() || self.pending_connect {
                    self.write_queue.extend(bytes);
                }
            }
            ClientAction::Close => {
                self.stream = None;
                self.write_queue.clear();
                self.pending_connect = false;
            }
        }
    }

    fn drain_actions<H: AppLinkHost>(&mut self, host: &mut H) -> bool {
        let actions = host.take_app_actions();
        if actions.is_empty() {
            return false;
        }
        for action in actions {
            self.apply_action(action);
        }
        true
    }

    fn connect<H: AppLinkHost>(&mut self, host: &mut H) {
        self.stream = None;
        if self.socket_path.is_empty() {
            self.write_queue.clear();
            host.app_socket_error("empty control socket path");
            return;
        }
        match connect_app(&self.socket_path) {
            Ok((stream, peer, own)) => {
                self.stream = Some(stream);
                host.app_connected(peer, own);
            }
            Err(err) => {
                self.write_queue.clear();
                host.app_socket_error(&err);
            }
        }
    }

    fn pump_host<H: AppLinkHost>(&mut self, host: &mut H) -> bool {
        let mut did_work = self.drain_actions(host);

        if self.pending_connect {
            self.pending_connect = false;
            did_work = true;
            self.connect(host);
            if self.drain_actions(host) {
                did_work = true;
            }
        }

        // Flush queued writes without blocking.
        if let Some(stream) = self.stream.as_mut() {
            while !self.write_queue.is_empty() {
                let (head, _) = self.write_queue.as_slices();
                if head.is_empty() {
                    self.write_queue.make_contiguous();
                    continue;
                }
                match stream.write(head) {
                    Ok(0) => {
                        self.stream = None;
                        self.write_queue.clear();
                        host.app_closed();
                        did_work = true;
                        break;
                    }
                    Ok(n) => {
                        self.write_queue.drain(..n);
                        did_work = true;
                    }
                    Err(err) if err.kind() == ErrorKind::WouldBlock => break,
                    Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                    Err(err) => {
                        self.stream = None;
                        self.write_queue.clear();
                        host.app_socket_error(&err.to_string());
                        did_work = true;
                        break;
                    }
                }
            }
        }

        // Read available responses without blocking.
        let mut buf = [0u8; 16384];
        for _ in 0..8 {
            let read_res = match self.stream.as_mut() {
                Some(stream) => stream.read(&mut buf),
                None => break,
            };
            match read_res {
                Ok(0) => {
                    self.stream = None;
                    self.write_queue.clear();
                    host.app_closed();
                    did_work = true;
                    break;
                }
                Ok(n) => {
                    host.app_received(&buf[..n]);
                    did_work = true;
                    if self.drain_actions(host) && self.stream.is_none() {
                        break;
                    }
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(err) => {
                    self.stream = None;
                    self.write_queue.clear();
                    host.app_socket_error(&err.to_string());
                    did_work = true;
                    break;
                }
            }
        }

        // Pump any follow-up actions produced by `app_closed` / `app_socket_error` (or late
        // `app_connected` / `app_received` callbacks); any `Connect` stays pending for the next
        // pump so failed zero-delay retries cannot spin unboundedly inside one call.
        if self.drain_actions(host) {
            did_work = true;
        }

        did_work
    }
}

// ---------------------------------------------------------------------------
// Real subprocess spawners for ACP agents and terminal/create commands
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub(crate) enum ProcEvent {
    AgentStdout {
        stream_id: String,
        bytes: Vec<u8>,
    },
    AgentStderr {
        stream_id: String,
        bytes: Vec<u8>,
    },
    AgentExited {
        stream_id: String,
        exit_code: i32,
        crashed: bool,
    },
    CommandOutput {
        stream_id: String,
        terminal_id: String,
        bytes: Vec<u8>,
    },
    CommandExited {
        stream_id: String,
        terminal_id: String,
        exit_code: i32,
        crashed: bool,
    },
    PtyData {
        terminal_id: String,
        bytes: Vec<u8>,
    },
    PtyFinished {
        terminal_id: String,
        exit_code: i32,
    },
}

pub(crate) fn drain_proc_events(rx: &mpsc::Receiver<ProcEvent>, host: &mut AcpHost) -> bool {
    let mut did_work = false;
    while let Ok(ev) = rx.try_recv() {
        did_work = true;
        match ev {
            ProcEvent::AgentStdout { stream_id, bytes } => {
                host.on_agent_stdout(&stream_id, &bytes);
            }
            ProcEvent::AgentStderr { stream_id, bytes } => {
                host.on_agent_stderr(&stream_id, &bytes);
            }
            ProcEvent::AgentExited {
                stream_id,
                exit_code,
                crashed,
            } => {
                host.on_agent_exited(&stream_id, exit_code, crashed);
            }
            ProcEvent::CommandOutput {
                stream_id,
                terminal_id,
                bytes,
            } => {
                host.on_command_output(&stream_id, &terminal_id, &bytes);
            }
            ProcEvent::CommandExited {
                stream_id,
                terminal_id,
                exit_code,
                crashed,
            } => {
                host.on_command_exited(&stream_id, &terminal_id, exit_code, crashed);
            }
            ProcEvent::PtyData { terminal_id, bytes } => {
                host.on_pty_data(&terminal_id, &bytes);
            }
            ProcEvent::PtyFinished {
                terminal_id,
                exit_code,
            } => {
                host.on_pty_finished(&terminal_id, exit_code);
            }
        }
    }
    did_work
}

#[derive(Debug)]
struct StdAgentProcess {
    stdin: Option<ChildStdin>,
    child: Arc<Mutex<Option<Child>>>,
}

impl AgentProcess for StdAgentProcess {
    fn write_line(&mut self, bytes: &[u8]) -> bool {
        let Some(stdin) = self.stdin.as_mut() else {
            return false;
        };
        stdin.write_all(bytes).and_then(|()| stdin.flush()).is_ok()
    }

    fn close_stdin(&mut self) {
        self.stdin = None;
    }

    fn terminate(&mut self) {
        self.stdin = None;
        if let Ok(mut guard) = self.child.lock()
            && let Some(child) = guard.as_mut()
        {
            let _ = child.kill();
        }
    }

    fn kill(&mut self) {
        self.stdin = None;
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn is_running(&self) -> bool {
        if let Ok(mut guard) = self.child.lock()
            && let Some(child) = guard.as_mut()
        {
            return matches!(child.try_wait(), Ok(None));
        }
        false
    }
}

#[derive(Debug)]
pub(crate) struct StdAgentSpawner {
    tx: mpsc::Sender<ProcEvent>,
}

impl StdAgentSpawner {
    pub(crate) fn new(tx: mpsc::Sender<ProcEvent>) -> Self {
        Self { tx }
    }
}

impl AgentSpawner for StdAgentSpawner {
    fn spawn(
        &mut self,
        stream_id: &str,
        program: &str,
        args: &[String],
        cwd: &str,
    ) -> Result<Box<dyn AgentProcess>, String> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if !cwd.is_empty() && Path::new(cwd).is_dir() {
            cmd.current_dir(cwd);
        }
        let mut child = cmd
            .spawn()
            // The device and the log hear this: no folder of this computer.
            .map_err(|e| format!("cannot start {}: {e}", program_file_name(program)))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let child_arc = Arc::new(Mutex::new(Some(child)));

        if let Some(mut out) = stdout {
            let tx = self.tx.clone();
            let sid = stream_id.to_owned();
            let child_wait = Arc::clone(&child_arc);
            thread::spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match out.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx
                                .send(ProcEvent::AgentStdout {
                                    stream_id: sid.clone(),
                                    bytes: buf[..n].to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let (code, crashed) = if let Ok(mut guard) = child_wait.lock()
                    && let Some(mut ch) = guard.take()
                {
                    match ch.wait() {
                        Ok(status) => (status.code().unwrap_or(-1), status.code().is_none()),
                        Err(_) => (-1, true),
                    }
                } else {
                    (0, false)
                };
                let _ = tx.send(ProcEvent::AgentExited {
                    stream_id: sid,
                    exit_code: code,
                    crashed,
                });
            });
        }

        if let Some(mut err) = stderr {
            let tx = self.tx.clone();
            let sid = stream_id.to_owned();
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match err.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx
                                .send(ProcEvent::AgentStderr {
                                    stream_id: sid.clone(),
                                    bytes: buf[..n].to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        Ok(Box::new(StdAgentProcess {
            stdin,
            child: child_arc,
        }))
    }
}

#[derive(Debug)]
struct StdCommandProcess {
    child: Arc<Mutex<Option<Child>>>,
}

impl CommandProcess for StdCommandProcess {
    fn kill(&mut self) {
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn is_running(&self) -> bool {
        if let Ok(mut guard) = self.child.lock()
            && let Some(child) = guard.as_mut()
        {
            return matches!(child.try_wait(), Ok(None));
        }
        false
    }
}

#[derive(Debug)]
pub(crate) struct StdCommandSpawner {
    tx: mpsc::Sender<ProcEvent>,
}

impl StdCommandSpawner {
    pub(crate) fn new(tx: mpsc::Sender<ProcEvent>) -> Self {
        Self { tx }
    }
}

impl CommandSpawner for StdCommandSpawner {
    fn spawn(
        &mut self,
        stream_id: &str,
        terminal_id: &str,
        command: &str,
        args: &[String],
        cwd: &str,
        env_vars: &[(String, String)],
    ) -> Result<Box<dyn CommandProcess>, String> {
        let mut cmd = Command::new(command);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if !cwd.is_empty() && Path::new(cwd).is_dir() {
            cmd.current_dir(cwd);
        }
        for (k, v) in env_vars {
            cmd.env(k, v);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("cannot run {command}: {e}"))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let child_arc = Arc::new(Mutex::new(Some(child)));

        if let Some(mut out) = stdout {
            let tx = self.tx.clone();
            let sid = stream_id.to_owned();
            let tid = terminal_id.to_owned();
            let child_wait = Arc::clone(&child_arc);
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match out.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx
                                .send(ProcEvent::CommandOutput {
                                    stream_id: sid.clone(),
                                    terminal_id: tid.clone(),
                                    bytes: buf[..n].to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let (code, crashed) = if let Ok(mut guard) = child_wait.lock()
                    && let Some(mut ch) = guard.take()
                {
                    match ch.wait() {
                        Ok(status) => (status.code().unwrap_or(-1), status.code().is_none()),
                        Err(_) => (-1, true),
                    }
                } else {
                    (0, false)
                };
                let _ = tx.send(ProcEvent::CommandExited {
                    stream_id: sid,
                    terminal_id: tid,
                    exit_code: code,
                    crashed,
                });
            });
        }

        if let Some(mut err) = stderr {
            let tx = self.tx.clone();
            let sid = stream_id.to_owned();
            let tid = terminal_id.to_owned();
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match err.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx
                                .send(ProcEvent::CommandOutput {
                                    stream_id: sid.clone(),
                                    terminal_id: tid.clone(),
                                    bytes: buf[..n].to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        Ok(Box::new(StdCommandProcess { child: child_arc }))
    }
}

// ---------------------------------------------------------------------------
// Interactive remote PTY factory for `POST /acp/v1/projects/<id>/terminals`
// ---------------------------------------------------------------------------

#[cfg(unix)]
const PTY_RESIZE_SENTINEL_PREFIX: &str = "\x1b]9999;brulion-resize;";
#[cfg(unix)]
const PTY_RESIZE_SENTINEL_SUFFIX: &str = "\x07";

#[cfg(unix)]
const UNIX_PTY_BRIDGE_PY: &str = r#"
import fcntl, os, pty, select, signal, struct, subprocess, sys, termios

rows = int(sys.argv[1])
cols = int(sys.argv[2])
prog = sys.argv[3]
args = sys.argv[4:]

master, slave = pty.openpty()
def set_size(fd, r, c):
    try:
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", r, c, 0, 0))
    except OSError:
        pass

def setup_ctty():
    try:
        fcntl.ioctl(0, termios.TIOCSCTTY, 0)
    except OSError:
        pass

set_size(slave, rows, cols)
proc = subprocess.Popen(
    [prog] + args,
    stdin=slave,
    stdout=slave,
    stderr=slave,
    start_new_session=True,
    preexec_fn=setup_ctty,
    close_fds=True,
)
os.close(slave)

def hangup_child_group():
    if proc.poll() is None:
        try:
            os.killpg(proc.pid, signal.SIGHUP)
        except OSError:
            pass

stop_requested = False

def on_term_signal(_signum, _frame):
    global stop_requested
    stop_requested = True
    hangup_child_group()

for _sig in (signal.SIGTERM, signal.SIGHUP):
    try:
        signal.signal(_sig, on_term_signal)
    except (OSError, ValueError):
        pass

in_fd = sys.stdin.fileno()
out_fd = sys.stdout.fileno()
os.set_blocking(master, False)
os.set_blocking(in_fd, False)

def write_all(fd, data):
    view = memoryview(data)
    written = 0
    total = len(view)
    while written < total:
        try:
            n = os.write(fd, view[written:])
            if n <= 0:
                return False
            written += n
        except BlockingIOError:
            if fd == master and proc.poll() is not None:
                return False
            try:
                _, wready, _ = select.select([], [fd], [], 0.1)
                if not wready and fd == master and proc.poll() is not None:
                    return False
            except (OSError, ValueError):
                return False
        except InterruptedError:
            continue
        except OSError:
            return False
    return True

PREFIX = b"\x1b]9999;brulion-resize;"
buf = b""
stdin_open = True

def handle_stdin(chunk):
    global buf
    buf += chunk
    while True:
        idx = buf.find(PREFIX)
        if idx < 0:
            keep = 0
            for k in range(1, min(len(PREFIX), len(buf)) + 1):
                if PREFIX.startswith(buf[-k:]):
                    keep = k
            send = buf[:-keep] if keep else buf
            buf = buf[-keep:] if keep else b""
            if send:
                write_all(master, send)
            return
        if idx > 0:
            write_all(master, buf[:idx])
            buf = buf[idx:]
        bel = buf.find(b"\x07", len(PREFIX))
        if bel < 0:
            return
        payload = buf[len(PREFIX):bel].decode("ascii", "ignore")
        buf = buf[bel + 1:]
        parts = payload.split(";")
        if len(parts) == 2:
            try:
                r = max(1, min(500, int(parts[0])))
                c = max(1, min(1000, int(parts[1])))
                set_size(master, r, c)
                try:
                    os.killpg(proc.pid, signal.SIGWINCH)
                except OSError:
                    pass
            except ValueError:
                pass

try:
    while not stop_requested:
        rlist = [master] + ([in_fd] if stdin_open else [])
        try:
            ready, _, _ = select.select(rlist, [], [], 0.1)
        except InterruptedError:
            continue
        except (OSError, ValueError):
            break
        if master in ready:
            try:
                data = os.read(master, 8192)
                if not data:
                    break
                if not write_all(out_fd, data):
                    break
            except BlockingIOError:
                pass
            except OSError:
                break
        if stdin_open and in_fd in ready:
            try:
                chunk = os.read(in_fd, 4096)
                if not chunk:
                    stdin_open = False
                    hangup_child_group()
                    break
                else:
                    handle_stdin(chunk)
            except BlockingIOError:
                pass
            except OSError:
                stdin_open = False
                hangup_child_group()
                break
        if proc.poll() is not None:
            for _ in range(16):
                try:
                    data = os.read(master, 8192)
                    if not data:
                        break
                    write_all(out_fd, data)
                except BlockingIOError:
                    break
                except OSError:
                    break
            break
finally:
    hangup_child_group()
    try:
        os.close(master)
    except OSError:
        pass
try:
    rc = proc.wait(timeout=1.0)
except subprocess.TimeoutExpired:
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except OSError:
        pass
    try:
        rc = proc.wait(timeout=0.5)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except OSError:
            pass
        rc = proc.wait()
sys.exit(rc or 0)
"#;

fn is_privileged_daemon_env(name: &str) -> bool {
    matches!(
        name,
        SOCKET_VARIABLE
            | TOKEN_VARIABLE
            | SHARE_TOKEN_VARIABLE
            | CHAT_TOKEN_VARIABLE
            | CLIENT_VARIABLE
            | DEVICE_VARIABLE
            | OWN_APP_TOKEN_VARIABLE
    )
}

fn default_pty_shell() -> String {
    #[cfg(unix)]
    {
        env::var("SHELL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "/bin/sh".to_owned())
    }
    #[cfg(windows)]
    {
        env::var("COMSPEC")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "powershell.exe".to_owned())
    }
}

#[cfg(unix)]
fn probe_pty_python3() -> Option<&'static str> {
    ["python3", "/usr/bin/python3"]
        .into_iter()
        .find(|&candidate| {
            Command::new(candidate)
                .arg("--version")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
}

enum PtyWriteMsg {
    Bytes(Vec<u8>),
    #[cfg(unix)]
    Resize {
        cols: i32,
        rows: i32,
    },
}

struct StdPtyProcess {
    writer_tx: Option<mpsc::Sender<PtyWriteMsg>>,
    child: Arc<Mutex<Option<Child>>>,
    closed: Arc<AtomicBool>,
    #[cfg(unix)]
    uses_pty: bool,
}

impl StdPtyProcess {
    fn shutdown(&mut self) {
        self.closed.store(true, Ordering::SeqCst);
        // Dropping the sender ends the writer thread and closes stdin -> SIGHUP to child group.
        self.writer_tx.take();
        let taken = self.child.lock().ok().and_then(|mut g| g.take());
        if let Some(mut child) = taken {
            let mut exited = false;
            for _ in 0..15 {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        exited = true;
                        break;
                    }
                    Ok(None) => thread::sleep(Duration::from_millis(10)),
                    Err(_) => break,
                }
            }
            if !exited {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

impl Drop for StdPtyProcess {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl PtyProcess for StdPtyProcess {
    fn write(&mut self, data: &[u8]) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        if data.is_empty() {
            return true;
        }
        self.writer_tx
            .as_ref()
            .is_some_and(|tx| tx.send(PtyWriteMsg::Bytes(data.to_vec())).is_ok())
    }

    fn resize(&mut self, columns: i32, rows: i32) {
        #[cfg(unix)]
        if self.uses_pty
            && !self.closed.load(Ordering::SeqCst)
            && let Some(ref tx) = self.writer_tx
        {
            let _ = tx.send(PtyWriteMsg::Resize {
                cols: columns.clamp(1, 1000),
                rows: rows.clamp(1, 500),
            });
        }
        #[cfg(not(unix))]
        let _ = (columns, rows);
    }

    fn close(&mut self) {
        self.shutdown();
    }
}

#[derive(Debug)]
pub(crate) struct StdPtyFactory {
    tx: mpsc::Sender<ProcEvent>,
}

impl StdPtyFactory {
    pub(crate) fn new(tx: mpsc::Sender<ProcEvent>) -> Self {
        Self { tx }
    }

    fn spawn_pipe_fallback(
        shell: &str,
        args: &[String],
        cwd: &str,
        filtered_env: &[(String, String)],
    ) -> Result<Child, String> {
        let mut cmd = Command::new(shell);
        for arg in args {
            if arg != "-i" && arg != "-l" {
                cmd.arg(arg);
            }
        }
        if !cwd.is_empty() && Path::new(cwd).is_dir() {
            cmd.current_dir(cwd);
        }
        cmd.env_clear()
            .envs(filtered_env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start {shell}: {e}"))
    }
}

impl PtyFactory for StdPtyFactory {
    fn available(&self) -> bool {
        true
    }

    fn spawn(
        &mut self,
        id: &str,
        folder: &str,
        columns: i32,
        rows: i32,
    ) -> Result<Box<dyn PtyProcess>, String> {
        let cols = columns.clamp(1, 1000);
        let rows = rows.clamp(1, 500);
        let shell = default_pty_shell();
        let kind = shell_kind(&shell);
        let launch = shell_launch(kind, "");

        let mut filtered_env: Vec<(String, String)> = env::vars()
            .filter(|(k, v)| {
                !is_appimage_variable(&format!("{k}={v}"))
                    && !is_privileged_daemon_env(k)
                    && !matches!(k.as_str(), "COLUMNS" | "LINES" | "TERMCAP")
            })
            .collect();
        let has_locale = filtered_env
            .iter()
            .any(|(k, v)| matches!(k.as_str(), "LC_ALL" | "LC_CTYPE" | "LANG") && !v.is_empty());
        if !has_locale {
            filtered_env.push(("LC_CTYPE".to_owned(), "C.UTF-8".to_owned()));
        }

        #[cfg(unix)]
        let (mut child, uses_pty) = if let Some(py) = probe_pty_python3() {
            let mut cmd = Command::new(py);
            cmd.arg("-u")
                .arg("-c")
                .arg(UNIX_PTY_BRIDGE_PY)
                .arg(rows.to_string())
                .arg(cols.to_string())
                .arg(&shell);
            for arg in &launch.arguments {
                cmd.arg(arg);
            }
            if !folder.is_empty() && Path::new(folder).is_dir() {
                cmd.current_dir(folder);
            }
            cmd.env_clear()
                .envs(filtered_env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .env("TERM", "xterm-256color")
                .env("COLORTERM", "truecolor")
                .env("CLICOLOR", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            match cmd.spawn() {
                Ok(c) => (c, true),
                Err(_) => (
                    Self::spawn_pipe_fallback(&shell, &launch.arguments, folder, &filtered_env)?,
                    false,
                ),
            }
        } else {
            (
                Self::spawn_pipe_fallback(&shell, &launch.arguments, folder, &filtered_env)?,
                false,
            )
        };
        #[cfg(not(unix))]
        let mut child =
            Self::spawn_pipe_fallback(&shell, &launch.arguments, folder, &filtered_env)?;

        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let closed = Arc::new(AtomicBool::new(false));

        let (writer_tx, writer_rx) = mpsc::channel::<PtyWriteMsg>();
        if let Some(mut child_stdin) = stdin {
            let writer_closed = Arc::clone(&closed);
            thread::spawn(move || {
                for msg in writer_rx {
                    if writer_closed.load(Ordering::SeqCst) {
                        break;
                    }
                    let payload = match msg {
                        PtyWriteMsg::Bytes(b) => b,
                        #[cfg(unix)]
                        PtyWriteMsg::Resize { cols, rows } => format!(
                            "{PTY_RESIZE_SENTINEL_PREFIX}{rows};{cols}{PTY_RESIZE_SENTINEL_SUFFIX}"
                        )
                        .into_bytes(),
                    };
                    if child_stdin
                        .write_all(&payload)
                        .and_then(|()| child_stdin.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }

        if let Some(mut out) = stdout {
            let tx = self.tx.clone();
            let tid = id.to_owned();
            let child_wait = Arc::clone(&child_arc);
            let out_closed = Arc::clone(&closed);
            thread::spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match out.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx
                                .send(ProcEvent::PtyData {
                                    terminal_id: tid.clone(),
                                    bytes: buf[..n].to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let mut exit_code = 0_i32;
                for _ in 0..200 {
                    let step = {
                        let mut guard = child_wait.lock().unwrap_or_else(|e| e.into_inner());
                        match guard.as_mut() {
                            Some(ch) => match ch.try_wait() {
                                Ok(Some(status)) => {
                                    let code = status.code().unwrap_or(-1);
                                    *guard = None;
                                    Ok(Some(code))
                                }
                                Ok(None) => Ok(None),
                                Err(_) => Err(()),
                            },
                            None => Err(()),
                        }
                    };
                    match step {
                        Ok(Some(code)) => {
                            exit_code = code;
                            break;
                        }
                        Ok(None) => thread::sleep(Duration::from_millis(10)),
                        Err(()) => break,
                    }
                }
                out_closed.store(true, Ordering::SeqCst);
                let _ = tx.send(ProcEvent::PtyFinished {
                    terminal_id: tid,
                    exit_code,
                });
            });
        }

        if let Some(mut err) = stderr {
            let tx = self.tx.clone();
            let tid = id.to_owned();
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match err.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx
                                .send(ProcEvent::PtyData {
                                    terminal_id: tid.clone(),
                                    bytes: buf[..n].to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        Ok(Box::new(StdPtyProcess {
            writer_tx: Some(writer_tx),
            child: child_arc,
            closed,
            #[cfg(unix)]
            uses_pty,
        }))
    }
}

// ---------------------------------------------------------------------------
// Real Git / gh backend for remote Code mode projects
// ---------------------------------------------------------------------------

const MAX_DIFF_BYTES: usize = 512 * 1024;
const GIT_TIMEOUT: Duration = Duration::from_secs(30);

fn run_program(
    program: &str,
    folder: &str,
    args: &[&str],
    extra_env: &[(&str, &str)],
) -> Result<(bool, Vec<u8>, String), String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(folder)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let out_thread = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = stdout_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let err_thread = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = stderr_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + GIT_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program} timed out"));
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(format!("{program} wait error: {e}")),
        }
    };
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = String::from_utf8_lossy(&err_thread.join().unwrap_or_default())
        .trim()
        .to_owned();
    Ok((status.success(), stdout, stderr))
}

fn run_git(folder: &str, args: &[&str]) -> Result<(bool, Vec<u8>, String), String> {
    run_program("git", folder, args, &[])
}

#[derive(Debug, Default)]
pub(crate) struct StdGitBackend;

impl GitBackend for StdGitBackend {
    fn has_branch(&self, folder: &str, branch: &str) -> bool {
        let name = format!("refs/heads/{branch}");
        run_git(folder, &["show-ref", "--verify", "--quiet", &name]).is_ok_and(|(ok, ..)| ok)
    }

    fn worktrees(&mut self, folder: &str) -> GitOp<GitWorktreeList> {
        match run_git(folder, &["worktree", "list", "--porcelain"]) {
            Ok((true, out, _)) => GitOp::Ready(GitWorktreeList {
                ok: true,
                worktrees: parse_worktrees(&out),
                error: String::new(),
            }),
            Ok((false, _, err)) => GitOp::Ready(GitWorktreeList {
                ok: false,
                worktrees: Vec::new(),
                error: err,
            }),
            Err(err) => GitOp::Ready(GitWorktreeList {
                ok: false,
                worktrees: Vec::new(),
                error: err,
            }),
        }
    }

    fn add_worktree(
        &mut self,
        folder: &str,
        target: &str,
        branch: &str,
        base: &str,
    ) -> GitOp<GitOutcome> {
        if !is_valid_branch_name(branch) {
            return GitOp::Ready(GitOutcome {
                ok: false,
                message: format!("Invalid branch name: {branch}"),
                ..GitOutcome::default()
            });
        }
        if let Some(parent) = Path::new(target).parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut args = vec!["worktree", "add", "-b", branch, "--", target];
        if !base.is_empty() {
            args.push(base);
        }
        match run_git(folder, &args) {
            Ok((true, _, _)) => GitOp::Ready(GitOutcome {
                ok: true,
                value: branch.to_owned(),
                ..GitOutcome::default()
            }),
            Ok((false, _, err)) => GitOp::Ready(GitOutcome {
                ok: false,
                message: err,
                ..GitOutcome::default()
            }),
            Err(err) => GitOp::Ready(GitOutcome {
                ok: false,
                message: err,
                ..GitOutcome::default()
            }),
        }
    }

    fn origin_head(&mut self, folder: &str) -> GitOp<Option<String>> {
        match run_git(
            folder,
            &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
        ) {
            Ok((true, out, _)) => {
                let s = String::from_utf8_lossy(&out).trim().to_owned();
                let stripped = s.strip_prefix("origin/").unwrap_or(&s).to_owned();
                GitOp::Ready((!stripped.is_empty()).then_some(stripped))
            }
            _ => GitOp::Ready(None),
        }
    }

    fn branches(&mut self, folder: &str) -> GitOp<GitBranchList> {
        let fmt = branch_format();
        let format_arg = format!("--format={fmt}");
        match run_git(
            folder,
            &["for-each-ref", &format_arg, "refs/heads", "refs/remotes"],
        ) {
            Ok((true, out, _)) => GitOp::Ready(GitBranchList {
                ok: true,
                branches: parse_branches(&out),
                error: String::new(),
            }),
            Ok((false, _, err)) => GitOp::Ready(GitBranchList {
                ok: false,
                branches: Vec::new(),
                error: err,
            }),
            Err(err) => GitOp::Ready(GitBranchList {
                ok: false,
                branches: Vec::new(),
                error: err,
            }),
        }
    }

    fn status(&mut self, folder: &str) -> GitOp<GitStatusReport> {
        let (ok, out, err) = match run_git(
            folder,
            &["status", "--porcelain=v2", "--branch", "-z", "-uall"],
        ) {
            Ok(v) => v,
            Err(e) => {
                return GitOp::Ready(GitStatusReport {
                    ok: false,
                    error: e,
                    ..GitStatusReport::default()
                });
            }
        };
        if !ok {
            return GitOp::Ready(GitStatusReport {
                ok: false,
                error: err,
                ..GitStatusReport::default()
            });
        }
        let status = parse_status(&out);
        let mut stats: HashMap<String, (i32, i32, bool)> = HashMap::new();
        if let Ok((true, num_out, _)) = run_git(folder, &["diff", "--numstat", "-z", "HEAD"]) {
            for entry in parse_numstat(&num_out) {
                stats.insert(
                    entry.path,
                    (
                        i32::try_from(entry.additions).unwrap_or(i32::MAX),
                        i32::try_from(entry.deletions).unwrap_or(i32::MAX),
                        entry.binary,
                    ),
                );
            }
        }
        let changes = status
            .entries
            .iter()
            .map(|e| {
                let (additions, deletions, binary) =
                    stats.get(&e.path).copied().unwrap_or((-1, -1, false));
                GitFileChange {
                    path: e.path.clone(),
                    old_path: e.old_path.clone(),
                    change: change_of(e),
                    additions,
                    deletions,
                    binary,
                }
            })
            .collect();
        GitOp::Ready(GitStatusReport {
            ok: true,
            status,
            changes,
            error: String::new(),
        })
    }

    fn changes_since(&mut self, folder: &str, since: &str) -> GitOp<GitChangesReport> {
        let rev = if since.is_empty() {
            "HEAD".to_owned()
        } else if is_valid_checkpoint_id(since) {
            self.checkpoint_ref(since)
        } else {
            since.to_owned()
        };
        let (ok, out, err) = match run_git(folder, &["diff", "--name-status", "-z", &rev]) {
            Ok(v) => v,
            Err(e) => {
                return GitOp::Ready(GitChangesReport {
                    ok: false,
                    changes: Vec::new(),
                    error: e,
                });
            }
        };
        if !ok {
            return GitOp::Ready(GitChangesReport {
                ok: false,
                changes: Vec::new(),
                error: err,
            });
        }
        let mut stats: HashMap<String, (i32, i32, bool)> = HashMap::new();
        if let Ok((true, num_out, _)) = run_git(folder, &["diff", "--numstat", "-z", &rev]) {
            for entry in parse_numstat(&num_out) {
                stats.insert(
                    entry.path,
                    (
                        i32::try_from(entry.additions).unwrap_or(i32::MAX),
                        i32::try_from(entry.deletions).unwrap_or(i32::MAX),
                        entry.binary,
                    ),
                );
            }
        }
        let mut changes = Vec::new();
        let parts: Vec<&[u8]> = out.split(|&b| b == 0).collect();
        let mut idx = 0;
        while idx < parts.len() {
            let code = String::from_utf8_lossy(parts[idx]);
            if code.is_empty() {
                idx += 1;
                continue;
            }
            let first = code.chars().next().unwrap_or('M');
            if (first == 'R' || first == 'C') && idx + 2 < parts.len() {
                let old_path = String::from_utf8_lossy(parts[idx + 1]).into_owned();
                let path = String::from_utf8_lossy(parts[idx + 2]).into_owned();
                let (additions, deletions, binary) =
                    stats.get(&path).copied().unwrap_or((-1, -1, false));
                changes.push(GitFileChange {
                    path,
                    old_path,
                    change: if first == 'R' {
                        Change::Renamed
                    } else {
                        Change::Added
                    },
                    additions,
                    deletions,
                    binary,
                });
                idx += 3;
            } else if idx + 1 < parts.len() {
                let path = String::from_utf8_lossy(parts[idx + 1]).into_owned();
                let (additions, deletions, binary) =
                    stats.get(&path).copied().unwrap_or((-1, -1, false));
                let change = match first {
                    'A' => Change::Added,
                    'D' => Change::Deleted,
                    'U' => Change::Conflicted,
                    _ => Change::Modified,
                };
                changes.push(GitFileChange {
                    path,
                    old_path: String::new(),
                    change,
                    additions,
                    deletions,
                    binary,
                });
                idx += 2;
            } else {
                break;
            }
        }
        GitOp::Ready(GitChangesReport {
            ok: true,
            changes,
            error: String::new(),
        })
    }

    fn file_texts(&mut self, folder: &str, req: &GitFileTextsRequest) -> GitOp<GitFileTexts> {
        if !is_safe_relative_path(&req.path) {
            return GitOp::Ready(GitFileTexts {
                ok: false,
                error: "Invalid relative path".to_owned(),
                ..GitFileTexts::default()
            });
        }
        let old_rel = if req.old_path.is_empty() {
            &req.path
        } else {
            &req.old_path
        };
        let rev = if req.base.is_empty() {
            "HEAD".to_owned()
        } else if is_valid_checkpoint_id(&req.base) {
            self.checkpoint_ref(&req.base)
        } else {
            req.base.clone()
        };
        let spec = format!("{rev}:{old_rel}");
        let (old_exists, old_bytes) = match run_git(folder, &["show", &spec]) {
            Ok((true, bytes, _)) => (true, bytes),
            _ => (false, Vec::new()),
        };
        let full = Path::new(folder).join(&req.path);
        let (new_exists, new_bytes) = match fs::read(&full) {
            Ok(bytes) => (true, bytes),
            Err(_) => (false, Vec::new()),
        };
        let too_large = old_bytes.len() > MAX_DIFF_BYTES || new_bytes.len() > MAX_DIFF_BYTES;
        let binary = !too_large && (looks_binary(&old_bytes) || looks_binary(&new_bytes));
        let (old_text, new_text) = if too_large || binary {
            (String::new(), String::new())
        } else {
            (
                String::from_utf8_lossy(&old_bytes).into_owned(),
                String::from_utf8_lossy(&new_bytes).into_owned(),
            )
        };
        GitOp::Ready(GitFileTexts {
            ok: true,
            path: req.path.clone(),
            old_text,
            new_text,
            old_exists,
            new_exists,
            binary,
            too_large,
            error: String::new(),
        })
    }

    fn repository(&mut self, folder: &str) -> GitOp<GitRepoInfo> {
        let Ok((true, out, _)) = run_git(folder, &["rev-parse", "--show-toplevel"]) else {
            return GitOp::Ready(GitRepoInfo::default());
        };
        let top_level = String::from_utf8_lossy(&out).trim().to_owned();
        let bare = run_git(folder, &["rev-parse", "--is-bare-repository"])
            .ok()
            .is_some_and(|(ok, b, _)| ok && String::from_utf8_lossy(&b).trim() == "true");
        GitOp::Ready(GitRepoInfo {
            is_repo: !top_level.is_empty(),
            bare,
            top_level,
        })
    }

    fn commit(&mut self, folder: &str, req: &GitCommitRequest) -> GitOp<GitOutcome> {
        let stage_res = if req.paths.is_empty() && req.untracked.is_empty() {
            run_git(folder, &["add", "-A"])
        } else {
            let mut args = vec!["add", "--"];
            for p in &req.paths {
                args.push(p.as_str());
            }
            for p in &req.untracked {
                args.push(p.as_str());
            }
            run_git(folder, &args)
        };
        match stage_res {
            Ok((true, _, _)) => {}
            Ok((false, _, err)) => {
                return GitOp::Ready(GitOutcome {
                    ok: false,
                    message: err,
                    ..GitOutcome::default()
                });
            }
            Err(err) => {
                return GitOp::Ready(GitOutcome {
                    ok: false,
                    message: err,
                    ..GitOutcome::default()
                });
            }
        }
        match run_git(folder, &["commit", "-m", &req.message]) {
            Ok((true, out, _)) => GitOp::Ready(GitOutcome {
                ok: true,
                message: String::from_utf8_lossy(&out).trim().to_owned(),
                ..GitOutcome::default()
            }),
            Ok((false, out, err)) => {
                let msg = if err.is_empty() {
                    String::from_utf8_lossy(&out).trim().to_owned()
                } else {
                    err
                };
                GitOp::Ready(GitOutcome {
                    ok: false,
                    message: msg,
                    ..GitOutcome::default()
                })
            }
            Err(err) => GitOp::Ready(GitOutcome {
                ok: false,
                message: err,
                ..GitOutcome::default()
            }),
        }
    }

    fn push(&mut self, folder: &str) -> GitOp<GitOutcome> {
        match run_git(folder, &["push", "-u", "origin", "HEAD"]) {
            Ok((true, out, err)) => GitOp::Ready(GitOutcome {
                ok: true,
                message: if err.is_empty() {
                    String::from_utf8_lossy(&out).trim().to_owned()
                } else {
                    err
                },
                ..GitOutcome::default()
            }),
            Ok((false, _, err)) => GitOp::Ready(GitOutcome {
                ok: false,
                message: err,
                ..GitOutcome::default()
            }),
            Err(err) => GitOp::Ready(GitOutcome {
                ok: false,
                message: err,
                ..GitOutcome::default()
            }),
        }
    }

    fn pull_request_target(&mut self, folder: &str, head: &str) -> GitOp<ForkTarget> {
        let remotes = run_git(folder, &["remote", "-v"])
            .ok()
            .filter(|(ok, _, _)| *ok)
            .map(|(_, out, _)| parse_remotes(&out))
            .unwrap_or_default();
        GitOp::Ready(fork_target(&remotes, "origin", head))
    }

    fn create_pull_request(&mut self, folder: &str, req: &GitPullRequest) -> GitOp<GitOutcome> {
        let mut args = vec!["pr", "create", "--title", &req.title, "--body", &req.body];
        if !req.base.is_empty() {
            args.push("--base");
            args.push(&req.base);
        }
        if !req.head.is_empty() {
            args.push("--head");
            args.push(&req.head);
        }
        if !req.repo.is_empty() {
            args.push("--repo");
            args.push(&req.repo);
        }
        if req.draft {
            args.push("--draft");
        }
        match run_program("gh", folder, &args, &[]) {
            Ok((true, out, _)) => {
                let text = String::from_utf8_lossy(&out);
                let url = parse_pull_request_url(&text);
                GitOp::Ready(GitOutcome {
                    ok: true,
                    message: text.trim().to_owned(),
                    url,
                    ..GitOutcome::default()
                })
            }
            Ok((false, _, err)) => GitOp::Ready(GitOutcome {
                ok: false,
                message: err,
                ..GitOutcome::default()
            }),
            Err(err) => GitOp::Ready(GitOutcome {
                ok: false,
                message: err,
                ..GitOutcome::default()
            }),
        }
    }

    fn checkpoint(&mut self, folder: &str, id: &str) -> GitOp<GitOutcome> {
        if !is_valid_checkpoint_id(id) {
            return GitOp::Ready(GitOutcome {
                ok: false,
                message: "invalid checkpoint id".to_owned(),
                ..GitOutcome::default()
            });
        }
        let tmp_index = env::temp_dir().join(format!("brulion-cp-{}-{id}.idx", std::process::id()));
        let idx_str = tmp_index.to_string_lossy().into_owned();
        let _ = fs::remove_file(&tmp_index);
        let env_pair = [("GIT_INDEX_FILE", idx_str.as_str())];
        let add_ok = run_program("git", folder, &["add", "-A"], &env_pair);
        let tree_res = match add_ok {
            Ok((true, _, _)) => run_program("git", folder, &["write-tree"], &env_pair),
            Ok((false, _, err)) => {
                let _ = fs::remove_file(&tmp_index);
                return GitOp::Ready(GitOutcome {
                    ok: false,
                    message: err,
                    ..GitOutcome::default()
                });
            }
            Err(err) => {
                let _ = fs::remove_file(&tmp_index);
                return GitOp::Ready(GitOutcome {
                    ok: false,
                    message: err,
                    ..GitOutcome::default()
                });
            }
        };
        let _ = fs::remove_file(&tmp_index);
        let tree_oid = match tree_res {
            Ok((true, out, _)) => String::from_utf8_lossy(&out).trim().to_owned(),
            Ok((false, _, err)) => {
                return GitOp::Ready(GitOutcome {
                    ok: false,
                    message: err,
                    ..GitOutcome::default()
                });
            }
            Err(err) => {
                return GitOp::Ready(GitOutcome {
                    ok: false,
                    message: err,
                    ..GitOutcome::default()
                });
            }
        };
        let ref_name = self.checkpoint_ref(id);
        match run_git(folder, &["update-ref", &ref_name, &tree_oid]) {
            Ok((true, _, _)) => GitOp::Ready(GitOutcome {
                ok: true,
                value: id.to_owned(),
                ..GitOutcome::default()
            }),
            Ok((false, _, err)) => GitOp::Ready(GitOutcome {
                ok: false,
                message: err,
                ..GitOutcome::default()
            }),
            Err(err) => GitOp::Ready(GitOutcome {
                ok: false,
                message: err,
                ..GitOutcome::default()
            }),
        }
    }

    fn drop_checkpoints(&mut self, folder: &str, ids: &[String]) {
        for id in ids {
            if is_valid_checkpoint_id(id) {
                let ref_name = self.checkpoint_ref(id);
                let _ = run_git(folder, &["update-ref", "-d", &ref_name]);
            }
        }
    }

    fn restore(&mut self, folder: &str, id: &str) -> GitOp<GitRestoreReport> {
        if !is_valid_checkpoint_id(id) {
            return GitOp::Ready(GitRestoreReport {
                ok: false,
                error: "invalid checkpoint id".to_owned(),
                ..GitRestoreReport::default()
            });
        }
        let ref_name = self.checkpoint_ref(id);
        match run_git(folder, &["checkout", &ref_name, "--", "."]) {
            Ok((true, _, _)) => GitOp::Ready(GitRestoreReport {
                ok: true,
                ..GitRestoreReport::default()
            }),
            Ok((false, _, err)) => GitOp::Ready(GitRestoreReport {
                ok: false,
                error: err,
                ..GitRestoreReport::default()
            }),
            Err(err) => GitOp::Ready(GitRestoreReport {
                ok: false,
                error: err,
                ..GitRestoreReport::default()
            }),
        }
    }
}

// ---------------------------------------------------------------------------
// Local Tailscale probe for `--tailscale` / `--tailscale-serve`
// ---------------------------------------------------------------------------

struct CliTsEnv<'a> {
    ctx: &'a Context,
}
impl TsEnv for CliTsEnv<'_> {
    fn var(&self, name: &str) -> Option<String> {
        self.ctx.env(name)
    }
    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }
    fn is_executable(&self, path: &str) -> bool {
        fs::metadata(path).is_ok_and(|m| m.is_file())
    }
    fn find_executable(&self, name: &str) -> Option<String> {
        let path_var = self.ctx.env("PATH")?;
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
        None
    }
    fn is_windows(&self) -> bool {
        cfg!(windows)
    }
}

pub(crate) struct CliTsSocket;
impl TsSocket for CliTsSocket {
    fn exchange(
        &mut self,
        path: &str,
        request: &[u8],
        max_bytes: u64,
        timeout_ms: u64,
    ) -> Result<Vec<u8>, SocketError> {
        #[cfg(unix)]
        {
            let timeout = Some(Duration::from_millis(timeout_ms.max(100)));
            let mut stream =
                UnixStream::connect(path).map_err(|e| SocketError::NotReached(e.to_string()))?;
            let _ = stream.set_read_timeout(timeout);
            let _ = stream.set_write_timeout(timeout);
            stream.write_all(request).map_err(|e| {
                if e.kind() == ErrorKind::TimedOut || e.kind() == ErrorKind::WouldBlock {
                    SocketError::Timeout
                } else {
                    SocketError::NotReached(e.to_string())
                }
            })?;
            let _ = stream.flush();
            let mut out = Vec::new();
            let limit = usize::try_from(max_bytes).unwrap_or(usize::MAX);
            let mut buf = [0u8; 8192];
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if out.len().saturating_add(n) > limit {
                            return Err(SocketError::TooLarge);
                        }
                        out.extend_from_slice(&buf[..n]);
                    }
                    Err(e)
                        if e.kind() == ErrorKind::TimedOut || e.kind() == ErrorKind::WouldBlock =>
                    {
                        return Err(SocketError::Timeout);
                    }
                    Err(e) => return Err(SocketError::NotReached(e.to_string())),
                }
            }
            Ok(out)
        }
        #[cfg(not(unix))]
        {
            let _ = (path, request, max_bytes, timeout_ms);
            Err(SocketError::NotReached(
                "Unix local socket unavailable on this platform".to_owned(),
            ))
        }
    }
}

pub(crate) struct CliTsSpawner;
impl TsSpawner for CliTsSpawner {
    fn run(
        &mut self,
        program: &str,
        arguments: &[String],
        timeout_ms: u64,
    ) -> Result<ProgramOutput, SpawnError> {
        let mut child = Command::new(program)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| SpawnError::FailedToStart(e.to_string()))?;
        let mut stdout_pipe = child.stdout.take();
        let mut stderr_pipe = child.stderr.take();
        let out_t = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(ref mut r) = stdout_pipe {
                let _ = r.read_to_end(&mut buf);
            }
            buf
        });
        let err_t = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(ref mut r) = stderr_pipe {
                let _ = r.read_to_end(&mut buf);
            }
            buf
        });
        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(200));
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    return Ok(ProgramOutput {
                        normal_exit: status.code().is_some(),
                        exit_code: status.code().unwrap_or(-1),
                        stdout: out_t.join().unwrap_or_default(),
                        stderr: err_t.join().unwrap_or_default(),
                    });
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = out_t.join();
                        let _ = err_t.join();
                        return Err(SpawnError::Timeout);
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_t.join();
                    let _ = err_t.join();
                    return Err(SpawnError::FailedToStart(e.to_string()));
                }
            }
        }
    }
}

fn tailscale_local_api(ctx: &Context) -> Option<LocalApi> {
    let env = CliTsEnv { ctx };
    let socket_path = default_ts_socket(&env);
    let program_path = default_ts_program(&env);
    if socket_path.is_empty() && program_path.is_empty() {
        return None;
    }
    let mut api = LocalApi::new(socket_path, program_path);
    api.set_timeout_ms(2_500);
    Some(api)
}

pub(crate) fn probe_tailscale(ctx: &Context) -> Result<TailscaleStatus, String> {
    let Some(api) = tailscale_local_api(ctx) else {
        return Err("tailscaled is not running".to_owned());
    };
    let mut socket = CliTsSocket;
    let mut spawner = CliTsSpawner;
    let status = api.status(&mut socket, &mut spawner)?;
    if !status.running() {
        return Err("tailscaled is not running".to_owned());
    }
    Ok(status)
}

pub(crate) fn build_tailscale_whois(ctx: &Context) -> LocalApiWhois<CliTsSocket, CliTsSpawner> {
    let api = tailscale_local_api(ctx).unwrap_or_else(|| {
        let mut empty = LocalApi::new(String::new(), String::new());
        empty.set_timeout_ms(2_500);
        empty
    });
    LocalApiWhois::new(api, CliTsSocket, CliTsSpawner)
}

#[cfg(test)]
mod app_bridge_tests {
    use std::cell::RefCell;
    use std::net::TcpListener;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use brulion_cli_serve::acp::host::AcpHostOptions;
    use brulion_cli_serve::host::{FsHandle, MemStateFs, SystemClock};
    use brulion_ipc::async_client::AsyncControlClient;
    use brulion_ipc::server::{ConnId, ControlServer, GrantScope, ServerAction};
    use brulion_qtjson::{Object, Value};

    use super::*;

    /// A stand-in for the desktop app's loopback share port (Windows): the control server, never
    /// open, holding one share grant; every request that reaches "the app" is noted and answered.
    struct FakeApp {
        address: String,
        token: String,
        reached: Arc<Mutex<Vec<String>>>,
        revoke: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        worker: Option<thread::JoinHandle<()>>,
    }

    impl FakeApp {
        fn start() -> FakeApp {
            Self::start_with_drop_first(false)
        }

        fn start_dropping_first() -> FakeApp {
            Self::start_with_drop_first(true)
        }

        fn start_with_drop_first(drop_first: bool) -> FakeApp {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let address = format!("{LOOPBACK_SHARE_SCHEME}{}", listener.local_addr().unwrap());
            let mut server = ControlServer::new();
            server.set_has_handler(true);
            server.set_open(false);
            let token = server.add_grant(
                "acp-serve",
                GrantScope::Share,
                [0x5a5a_5a5a, 1, 2, 3, 4, 5, 6, 0x0123_4567],
            );
            let reached = Arc::new(Mutex::new(Vec::new()));
            let revoke = Arc::new(AtomicBool::new(false));
            let drop_first = Arc::new(AtomicBool::new(drop_first));
            let stop = Arc::new(AtomicBool::new(false));
            let worker = {
                let (reached, revoke, drop_first, stop, token) = (
                    reached.clone(),
                    revoke.clone(),
                    drop_first.clone(),
                    stop.clone(),
                    token.clone(),
                );
                thread::spawn(move || {
                    serve(
                        listener,
                        server,
                        &token,
                        &reached,
                        &revoke,
                        &drop_first,
                        &stop,
                    );
                })
            };
            FakeApp {
                address,
                token,
                reached,
                revoke,
                stop,
                worker: Some(worker),
            }
        }

        fn reached(&self) -> Vec<String> {
            self.reached.lock().unwrap().clone()
        }
    }

    impl Drop for FakeApp {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    fn serve(
        listener: TcpListener,
        mut server: ControlServer,
        token: &str,
        reached: &Mutex<Vec<String>>,
        revoke: &AtomicBool,
        drop_first: &AtomicBool,
        stop: &AtomicBool,
    ) {
        let mut conns: HashMap<ConnId, TcpStream> = HashMap::new();
        let mut next: ConnId = 1;
        while !stop.load(Ordering::SeqCst) {
            if revoke.swap(false, Ordering::SeqCst) {
                let _ = server.revoke_grant(token);
            }
            while let Ok((stream, _)) = listener.accept() {
                if drop_first.swap(false, Ordering::SeqCst) {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    continue;
                }
                stream.set_nonblocking(true).unwrap();
                conns.insert(next, stream);
                server.accept(next, 0, 0);
                next += 1;
            }
            let mut gone = Vec::new();
            for (conn, stream) in &mut conns {
                let mut buf = [0u8; 4096];
                match stream.read(&mut buf) {
                    Ok(0) => gone.push(*conn),
                    Ok(n) => server.receive(*conn, &buf[..n]),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => gone.push(*conn),
                }
            }
            for conn in gone {
                server.disconnect(conn);
                conns.remove(&conn);
            }
            loop {
                let actions = server.take_actions();
                if actions.is_empty() {
                    break;
                }
                for action in actions {
                    match action {
                        ServerAction::Write { conn, bytes } => {
                            if let Some(stream) = conns.get_mut(&conn) {
                                let _ = stream.write_all(&bytes);
                            }
                        }
                        ServerAction::Close { conn } => {
                            if let Some(stream) = conns.remove(&conn) {
                                let _ = stream.shutdown(std::net::Shutdown::Both);
                            }
                        }
                        ServerAction::Request { request, reply } => {
                            assert!(request.share_only, "{}", request.method);
                            reached.lock().unwrap().push(request.method.clone());
                            let mut result = Object::new();
                            result.insert("app", "Brulion");
                            result.insert("note", "Zażółć gęślą jaźń");
                            let _ = server.answer_ok(&reply, &Value::Object(result));
                        }
                        ServerAction::Refused { .. } => {}
                    }
                }
            }
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn host(address: &str, token: &str) -> AcpHost {
        let mem = Rc::new(RefCell::new(MemStateFs::new()));
        mem.borrow_mut().insert_dir("/vault");
        let fs: FsHandle = mem;
        let options = AcpHostOptions {
            app_socket: address.to_owned(),
            app_token: token.to_owned(),
            state_file: "/state/acp-remote.json".to_owned(),
            ..AcpHostOptions::default()
        };
        let mut host = AcpHost::new("/vault", options, fs, Arc::new(SystemClock::new()));
        host.start(18790).expect("an app link is enough to serve");
        host
    }

    /// Pumps the bridge until `done` or `wait` is over; whether `done` came.
    fn pump_until(
        bridge: &mut AppSocketBridge,
        host: &mut AcpHost,
        wait: Duration,
        done: impl Fn(&AcpHost) -> bool,
    ) -> bool {
        let deadline = Instant::now() + wait;
        while Instant::now() < deadline {
            bridge.pump(host);
            if done(host) {
                return true;
            }
            thread::sleep(Duration::from_millis(2));
        }
        false
    }

    #[test]
    fn the_share_grant_links_to_the_apps_loopback_port() {
        let app = FakeApp::start();
        let mut host = host(&app.address, &app.token);
        let mut bridge = AppSocketBridge::new(app.address.clone());
        assert!(
            pump_until(&mut bridge, &mut host, Duration::from_secs(10), |h| h
                .app_linked()),
            "the bridge never linked to {}",
            app.address
        );
        assert_eq!(app.reached(), ["hello"]);

        // The grant revoked (the share stopped): the app drops the link.
        app.revoke.store(true, Ordering::SeqCst);
        assert!(
            pump_until(&mut bridge, &mut host, Duration::from_secs(10), |h| !h
                .app_linked()),
            "the link outlived its grant"
        );
    }

    #[test]
    fn a_wrong_or_missing_token_never_links() {
        let app = FakeApp::start();
        for token in ["0".repeat(64), app.token.replace('5', "6"), " ".to_owned()] {
            let mut host = host(&app.address, &token);
            let mut bridge = AppSocketBridge::new(app.address.clone());
            assert!(
                !pump_until(&mut bridge, &mut host, Duration::from_millis(600), |h| h
                    .app_linked()),
                "linked with {token:?}"
            );
        }
        assert!(app.reached().is_empty(), "{:?}", app.reached());
    }

    #[test]
    fn only_a_loopback_ip_and_port_is_a_loopback_address() {
        let local = |s: &str| loopback_share_address(s).unwrap().unwrap();
        assert_eq!(local("tcp://127.0.0.1:5000").port(), 5000);
        assert!(local("tcp://[::1]:5000").ip().is_loopback());
        assert_eq!(
            loopback_share_address("/run/user/1000/brulion-control").unwrap(),
            None,
            "a Unix socket's path"
        );
        for refused in [
            "tcp://192.0.2.7:5000",
            "tcp://0.0.0.0:5000",
            "tcp://localhost:5000",
            "tcp://127.0.0.1:0",
            "tcp://127.0.0.1",
            "tcp://zażółć:1",
            "tcp://",
        ] {
            assert!(loopback_share_address(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn an_address_off_this_machine_is_never_connected_to() {
        // The share grant's token is never sent off this machine: no connection is even tried.
        let mut host = host("tcp://192.0.2.7:9", "a".repeat(64).as_str());
        let mut bridge = AppSocketBridge::new("tcp://192.0.2.7:9".to_owned());
        assert!(!pump_until(
            &mut bridge,
            &mut host,
            Duration::from_millis(300),
            |h| h.app_linked()
        ));
        assert!(bridge.stream.is_none());
    }

    /// Drives a real [`AsyncControlClient`] configured with a zero retry delay and immediate
    /// `poll(now)` on drop so follow-up actions contain `[Close, Connect]`.
    struct ZeroDelayAppHost {
        client: AsyncControlClient,
        drops: usize,
    }

    impl ZeroDelayAppHost {
        fn new(address: &str, token: &str) -> Self {
            let mut client = AsyncControlClient::new(address, token, "agent sharing");
            client.set_retry_delays(&[0]);
            client.start(0);
            Self { client, drops: 0 }
        }
    }

    impl AppLinkHost for ZeroDelayAppHost {
        fn take_app_actions(&mut self) -> Vec<ClientAction> {
            self.client.take_actions()
        }

        fn app_connected(&mut self, peer_uid: i64, own_uid: i64) {
            self.client.connected(peer_uid, own_uid, 0);
            self.client.poll(0);
        }

        fn app_socket_error(&mut self, why: &str) {
            self.drops += 1;
            self.client.socket_error(why, 0);
            self.client.poll(0);
        }

        fn app_closed(&mut self) {
            self.drops += 1;
            self.client.closed(0);
            self.client.poll(0);
        }

        fn app_received(&mut self, bytes: &[u8]) {
            self.client.received(bytes, 0);
            self.client.poll(0);
        }
    }

    /// Scriptable [`AppLinkHost`] mirroring [`AcpHost`]'s action queue for deterministic ordering
    /// tests of follow-up `ClientAction` batches.
    #[derive(Default)]
    struct ScriptedHost {
        queued: Vec<ClientAction>,
        on_connected: VecDeque<Vec<ClientAction>>,
        on_received: VecDeque<Vec<ClientAction>>,
        on_closed: VecDeque<Vec<ClientAction>>,
        on_socket_error: VecDeque<Vec<ClientAction>>,
        connected_count: usize,
        closed_count: usize,
        socket_errors: Vec<String>,
        received: Vec<u8>,
    }

    impl AppLinkHost for ScriptedHost {
        fn take_app_actions(&mut self) -> Vec<ClientAction> {
            std::mem::take(&mut self.queued)
        }

        fn app_connected(&mut self, _peer_uid: i64, _own_uid: i64) {
            self.connected_count += 1;
            if let Some(actions) = self.on_connected.pop_front() {
                self.queued.extend(actions);
            }
        }

        fn app_socket_error(&mut self, why: &str) {
            self.socket_errors.push(why.to_owned());
            if let Some(actions) = self.on_socket_error.pop_front() {
                self.queued.extend(actions);
            }
        }

        fn app_closed(&mut self) {
            self.closed_count += 1;
            if let Some(actions) = self.on_closed.pop_front() {
                self.queued.extend(actions);
            }
        }

        fn app_received(&mut self, bytes: &[u8]) {
            self.received.extend_from_slice(bytes);
            if let Some(actions) = self.on_received.pop_front() {
                self.queued.extend(actions);
            }
        }
    }

    fn loopback_listener() -> (TcpListener, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("{LOOPBACK_SHARE_SCHEME}{}", listener.local_addr().unwrap());
        (listener, address)
    }

    fn read_from_peer(stream: &mut TcpStream, expected: &[u8]) -> Vec<u8> {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut received = Vec::new();
        let mut buf = [0u8; 1024];
        while received.len() < expected.len() {
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0, "peer closed before sending expected bytes");
            received.extend_from_slice(&buf[..n]);
        }
        received
    }

    #[test]
    fn followup_connect_from_zero_retry_delay_reconnects_to_fake_app() {
        let app = FakeApp::start_dropping_first();
        let mut host = ZeroDelayAppHost::new(&app.address, &app.token);
        let mut bridge = AppSocketBridge::new(app.address.clone());

        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            bridge.pump_host(&mut host);
            if host.client.is_ready() {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }

        assert!(
            host.drops >= 1,
            "first connection should have been dropped to trigger a follow-up reconnect"
        );
        assert!(
            host.client.is_ready(),
            "zero-delay follow-up Connect stalled instead of reconnecting to {}",
            app.address
        );
        assert_eq!(app.reached(), ["hello"]);
    }

    #[test]
    fn followup_close_then_connect_reconnects_on_next_pump() {
        let (listener, address) = loopback_listener();
        let mut bridge = AppSocketBridge::new(address);
        let mut host = ScriptedHost::default();
        host.queued.push(ClientAction::Connect);
        host.on_received
            .push_back(vec![ClientAction::Close, ClientAction::Connect]);

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 1);
        let (mut first_peer, _) = listener.accept().unwrap();
        first_peer.write_all(b"reconnect-now\n").unwrap();
        first_peer.flush().unwrap();

        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && host.received.is_empty() {
            bridge.pump_host(&mut host);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(host.received, b"reconnect-now\n");
        // Follow-up `[Close, Connect]` closes the old stream now and defers reconnect to next pump.
        assert!(bridge.stream.is_none());
        assert_eq!(host.connected_count, 1);

        // Next pump reconnects without any new actions from the host.
        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 2);
        assert!(bridge.stream.is_some());
        let (_second_peer, _) = listener.accept().unwrap();
    }

    #[test]
    fn followup_connect_then_close_cancels_pending_reconnect() {
        let (listener, address) = loopback_listener();
        listener.set_nonblocking(true).unwrap();
        let mut bridge = AppSocketBridge::new(address);
        let mut host = ScriptedHost::default();
        host.queued.push(ClientAction::Connect);
        host.on_connected
            .push_back(vec![ClientAction::Connect, ClientAction::Close]);

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 1);
        assert!(bridge.stream.is_none());
        let (_first_peer, _) = listener.accept().unwrap();

        // `Close` after `Connect` cancels the pending reconnect; the next pump stays idle.
        assert!(!bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 1);
        assert!(bridge.stream.is_none());
        assert!(matches!(
            listener.accept(),
            Err(err) if err.kind() == ErrorKind::WouldBlock
        ));

        // `[Close, Connect, Close]` also cancels; `[Connect, Close, Connect]` reconnects.
        host.queued.push(ClientAction::Connect);
        host.on_connected.push_back(vec![
            ClientAction::Close,
            ClientAction::Connect,
            ClientAction::Close,
        ]);
        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 2);
        let (_second_peer, _) = listener.accept().unwrap();
        assert!(!bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 2);
        assert!(matches!(
            listener.accept(),
            Err(err) if err.kind() == ErrorKind::WouldBlock
        ));

        host.queued.push(ClientAction::Connect);
        host.on_connected.push_back(vec![
            ClientAction::Connect,
            ClientAction::Close,
            ClientAction::Connect,
        ]);
        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 3);
        assert!(bridge.stream.is_none());
        let (_third_peer, _) = listener.accept().unwrap();

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 4);
        assert!(bridge.stream.is_some());
        let (_fourth_peer, _) = listener.accept().unwrap();
    }

    #[test]
    fn followup_write_and_connect_ordering() {
        let (listener, address) = loopback_listener();
        let mut bridge = AppSocketBridge::new(address);
        let mut host = ScriptedHost::default();

        // 1. `[Write(stale), Connect]` discards bytes queued before `Connect`.
        host.queued.push(ClientAction::Connect);
        host.on_connected.push_back(vec![
            ClientAction::Write("stale-zażółć\n".as_bytes().to_vec()),
            ClientAction::Connect,
        ]);
        host.on_connected.push_back(vec![ClientAction::Write(
            "fresh-gęślą\n".as_bytes().to_vec(),
        )]);

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 1);
        assert!(bridge.stream.is_none());
        assert!(bridge.pending_connect);
        assert!(bridge.write_queue.is_empty());
        let (mut first_peer, _) = listener.accept().unwrap();
        first_peer
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut stale_check = Vec::new();
        first_peer.read_to_end(&mut stale_check).unwrap();
        assert!(
            stale_check.is_empty(),
            "stale bytes leaked before reconnect: {stale_check:?}"
        );

        // Next pump reconnects and flushes only the fresh payload.
        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 2);
        let (mut second_peer, _) = listener.accept().unwrap();
        bridge.pump_host(&mut host);
        assert_eq!(
            read_from_peer(&mut second_peer, "fresh-gęślą\n".as_bytes()),
            "fresh-gęślą\n".as_bytes()
        );

        // 2. `[Connect, Write(after)]` keeps bytes queued after `Connect` for the new socket.
        host.on_received.push_back(vec![
            ClientAction::Connect,
            ClientAction::Write("after-connect-jaźń\n".as_bytes().to_vec()),
        ]);
        second_peer.write_all(b"swap\n").unwrap();
        second_peer.flush().unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && host.received.is_empty() {
            bridge.pump_host(&mut host);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(host.received, b"swap\n");
        assert!(bridge.stream.is_none());

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 3);
        let (mut third_peer, _) = listener.accept().unwrap();
        assert_eq!(
            read_from_peer(&mut third_peer, "after-connect-jaźń\n".as_bytes()),
            "after-connect-jaźń\n".as_bytes()
        );

        // 3. `[Connect, Write(dropped), Close]` clears bytes and cancels the reconnect.
        host.on_received.push_back(vec![
            ClientAction::Connect,
            ClientAction::Write(b"dropped-by-close\n".to_vec()),
            ClientAction::Close,
        ]);
        third_peer.write_all(b"stop\n").unwrap();
        third_peer.flush().unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && host.received.len() < b"swap\nstop\n".len() {
            bridge.pump_host(&mut host);
            thread::sleep(Duration::from_millis(2));
        }
        assert!(bridge.stream.is_none());
        assert!(bridge.write_queue.is_empty());
        assert!(!bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 3);
    }

    #[test]
    fn pending_connect_cancelled_by_close_on_next_pump() {
        let (listener, address) = loopback_listener();
        listener.set_nonblocking(true).unwrap();
        let mut bridge = AppSocketBridge::new(address);
        let mut host = ScriptedHost::default();
        host.queued.push(ClientAction::Connect);
        host.on_connected
            .push_back(vec![ClientAction::Close, ClientAction::Connect]);

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 1);
        assert!(bridge.stream.is_none());
        assert!(bridge.pending_connect);
        let (_first_peer, _) = listener.accept().unwrap();

        // Host stops before the next pump: `Close` must cancel the pending reconnect without
        // opening a second socket.
        host.queued.push(ClientAction::Close);
        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 1);
        assert!(bridge.stream.is_none());
        assert!(!bridge.pending_connect);
        assert!(matches!(
            listener.accept(),
            Err(err) if err.kind() == ErrorKind::WouldBlock
        ));
        assert!(!bridge.pump_host(&mut host));
    }

    #[test]
    fn followup_connect_after_socket_error_retries_once_per_pump_without_looping() {
        let mut bridge = AppSocketBridge::new(String::new());
        let mut host = ScriptedHost::default();
        host.queued.push(ClientAction::Connect);
        host.on_socket_error
            .push_back(vec![ClientAction::Close, ClientAction::Connect]);
        host.on_socket_error
            .push_back(vec![ClientAction::Close, ClientAction::Connect]);

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.socket_errors.len(), 1);

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.socket_errors.len(), 2);

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.socket_errors.len(), 3);

        assert!(!bridge.pump_host(&mut host));
        assert_eq!(host.socket_errors.len(), 3);
    }

    #[test]
    fn followup_connect_from_app_received_when_peer_also_closes_socket() {
        let (listener, address) = loopback_listener();
        let mut bridge = AppSocketBridge::new(address);
        let mut host = ScriptedHost::default();
        host.queued.push(ClientAction::Connect);
        host.on_received
            .push_back(vec![ClientAction::Close, ClientAction::Connect]);

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 1);
        let (mut first_peer, _) = listener.accept().unwrap();
        first_peer.write_all(b"refused\n").unwrap();
        first_peer.flush().unwrap();
        let _ = first_peer.shutdown(std::net::Shutdown::Both);
        drop(first_peer);

        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && host.received.is_empty() {
            bridge.pump_host(&mut host);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(host.received, b"refused\n");
        // Closing the stream immediately after `app_received` must prevent a spurious `app_closed`
        // from the old socket's EOF.
        assert_eq!(host.closed_count, 0);
        assert!(bridge.stream.is_none());

        assert!(bridge.pump_host(&mut host));
        assert_eq!(host.connected_count, 2);
        assert!(bridge.stream.is_some());
        let (_second_peer, _) = listener.accept().unwrap();
    }
}
