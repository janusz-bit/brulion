//! Real OS runtime adapters for `brulion-cli acp serve`:
//!
//! * [`AppSocketBridge`] — pumps [`AcpHost::take_app_actions`] over a non-blocking Unix domain
//!   socket (`BRULION_APP_SOCKET`) so `GET /acp/v1/chats`, `chats/page`, `chats/send`,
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
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use brulion_cli_serve::acp::host::{
    AcpHost, AgentProcess, AgentSpawner, CommandProcess, CommandSpawner, GitBackend, GitBranchList,
    GitChangesReport, GitCommitRequest, GitFileChange, GitFileTexts, GitFileTextsRequest, GitOp,
    GitOutcome, GitPullRequest, GitRepoInfo, GitRestoreReport, GitStatusReport, GitWorktreeList,
};
use brulion_gitcli::{
    Change, ForkTarget, branch_format, change_of, fork_target, is_safe_relative_path,
    is_valid_branch_name, is_valid_checkpoint_id, looks_binary, parse_branches, parse_numstat,
    parse_pull_request_url, parse_remotes, parse_status, parse_worktrees,
};
use brulion_ipc::async_client::ClientAction;
use brulion_tailscale::Status as TailscaleStatus;
use brulion_tailscale::local_api::{
    Environment as TsEnv, LocalApi, LocalSocket as TsSocket, ProgramOutput, SocketError,
    SpawnError, Spawner as TsSpawner, default_program as default_ts_program,
    default_socket_path as default_ts_socket,
};

// ---------------------------------------------------------------------------
// Desktop app IPC socket bridge (`BRULION_APP_SOCKET`)
// ---------------------------------------------------------------------------

/// Non-blocking Unix socket bridge driving `AcpHost`'s `AsyncControlClient`.
#[derive(Debug)]
pub(crate) struct AppSocketBridge {
    socket_path: String,
    #[cfg(unix)]
    stream: Option<UnixStream>,
    write_queue: VecDeque<u8>,
}

impl AppSocketBridge {
    pub(crate) fn new(socket_path: String) -> Self {
        Self {
            socket_path,
            #[cfg(unix)]
            stream: None,
            write_queue: VecDeque::new(),
        }
    }

    #[cfg(unix)]
    pub(crate) fn pump(&mut self, host: &mut AcpHost) -> bool {
        let mut did_work = false;
        for action in host.take_app_actions() {
            did_work = true;
            match action {
                ClientAction::Connect => {
                    self.stream = None;
                    self.write_queue.clear();
                    if self.socket_path.is_empty() {
                        host.app_socket_error("empty control socket path");
                        continue;
                    }
                    match UnixStream::connect(&self.socket_path) {
                        Ok(stream) => {
                            let peer = brulion_ipc::transport::peer_uid(&stream);
                            let own = brulion_ipc::transport::own_uid();
                            if let Err(err) = stream.set_nonblocking(true) {
                                host.app_socket_error(&err.to_string());
                                continue;
                            }
                            self.stream = Some(stream);
                            host.app_connected(peer, own);
                        }
                        Err(err) => {
                            host.app_socket_error(&err.to_string());
                        }
                    }
                }
                ClientAction::Write(bytes) => {
                    self.write_queue.extend(bytes);
                }
                ClientAction::Close => {
                    self.stream = None;
                    self.write_queue.clear();
                }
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
        if let Some(stream) = self.stream.as_mut() {
            let mut buf = [0u8; 16384];
            let mut closed = false;
            let mut err_msg: Option<String> = None;
            for _ in 0..8 {
                match stream.read(&mut buf) {
                    Ok(0) => {
                        closed = true;
                        did_work = true;
                        break;
                    }
                    Ok(n) => {
                        host.app_received(&buf[..n]);
                        did_work = true;
                    }
                    Err(err) if err.kind() == ErrorKind::WouldBlock => break,
                    Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                    Err(err) => {
                        err_msg = Some(err.to_string());
                        did_work = true;
                        break;
                    }
                }
            }
            if let Some(msg) = err_msg {
                self.stream = None;
                self.write_queue.clear();
                host.app_socket_error(&msg);
            } else if closed {
                self.stream = None;
                self.write_queue.clear();
                host.app_closed();
            }
        }

        // Pump any follow-up actions produced by `app_connected` / `app_received` (e.g. `hello`).
        let more = host.take_app_actions();
        if !more.is_empty() {
            did_work = true;
            for action in more {
                match action {
                    ClientAction::Write(bytes) => self.write_queue.extend(bytes),
                    ClientAction::Close => {
                        self.stream = None;
                        self.write_queue.clear();
                    }
                    ClientAction::Connect => {}
                }
            }
        }

        did_work
    }

    #[cfg(not(unix))]
    pub(crate) fn pump(&mut self, host: &mut AcpHost) -> bool {
        let mut did_work = false;
        for action in host.take_app_actions() {
            did_work = true;
            if matches!(action, ClientAction::Connect) {
                host.app_socket_error("Unix domain sockets are unavailable on this platform");
            }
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
            .map_err(|e| format!("cannot start {program}: {e}"))?;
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

struct CliTsEnv;
impl TsEnv for CliTsEnv {
    fn var(&self, name: &str) -> Option<String> {
        env::var(name).ok()
    }
    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }
    fn is_executable(&self, path: &str) -> bool {
        fs::metadata(path).is_ok_and(|m| m.is_file())
    }
    fn find_executable(&self, name: &str) -> Option<String> {
        let path_var = env::var_os("PATH")?;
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

struct CliTsSocket;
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

struct CliTsSpawner;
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

pub(crate) fn probe_tailscale() -> Result<TailscaleStatus, String> {
    let env = CliTsEnv;
    let socket_path = default_ts_socket(&env);
    let program_path = default_ts_program(&env);
    if socket_path.is_empty() && program_path.is_empty() {
        return Err("tailscaled is not running".to_owned());
    }
    let mut api = LocalApi::new(socket_path, program_path);
    api.set_timeout_ms(2_500);
    let mut socket = CliTsSocket;
    let mut spawner = CliTsSpawner;
    let status = api.status(&mut socket, &mut spawner)?;
    if !status.running() {
        return Err("tailscaled is not running".to_owned());
    }
    Ok(status)
}
