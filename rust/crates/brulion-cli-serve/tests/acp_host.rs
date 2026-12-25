//! Comprehensive integration tests for `acp::host`, `acp::devices`, and `acp::terminals`,
//! porting `tests/cli/tst_cli_acp_host.cpp` over narrow R7 in-memory doubles (fake agent,
//! command, PTY, git, sync, IPC tunnel, and app-chat doubles).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::{
    APP_FEATURE, APP_META_KEY, CODE_FEATURE, CODE_META_KEY, RemoteGitRequest, Scope, Scopes,
    TURN_META_KEY,
};
use brulion_cli_serve::acp::host::{
    AcpHost, AcpHostOptions, AgentProcess, AgentSpawner, CommandProcess, CommandSpawner,
    GitBackend, GitBranchList, GitChangesReport, GitCommitRequest, GitFileChange, GitFileTexts,
    GitFileTextsRequest, GitOp, GitOutcome, GitPullRequest, GitRepoInfo, GitRestoreReport,
    GitStatusReport, GitTicket, GitWorktreeList, HostAgent, HostState, HostStateStore,
    HostTransportAction, HostTurnState, SyncHook, SyncTicket, acp_clients, acp_grant, acp_pair,
    acp_revoke, code_file_path_with, command_program_name, format_cannot_listen,
    format_pairing_code, host_started_envelope, keep_last, load_host_agents, new_device_token,
    new_pairing_code, pairing_link, parse_host_agent, parse_host_agents, parse_host_listen,
    rewrite_for_agent, secret_hash, served_here, split_command, terminal_qr_code, text_lines,
    tools_server,
};
use brulion_cli_serve::acp::terminals::{PtyFactory, PtyProcess};
use brulion_cli_serve::host::{ClockHandle, FsHandle, MemStateFs, StateFs};
use brulion_cli_serve::http::ConnId;
use brulion_gitcli::{Branch, BranchStatus, Change, ForkTarget, Status, Worktree};
use brulion_host::{Clock, testing::FixedClock};
use brulion_ipc::{ClientAction, ServerAction as IpcServerAction};
use brulion_qt::{HostAddress, base64, from_utf8};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use jiff::civil;

// ---- HTTP wire helper ---------------------------------------------------------------------------

struct WireResponse {
    status: u16,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

impl WireResponse {
    fn json(&self) -> Object {
        match parse(&self.body) {
            Ok(Value::Object(o)) => o,
            _ => Object::new(),
        }
    }

    fn header(&self, name: &str) -> &str {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map_or("", String::as_str)
    }

    fn error_code(&self) -> String {
        self.json().value("error").get("code").to_qstring()
    }
}

fn parse_wire_response(raw: &[u8]) -> Option<WireResponse> {
    let sep = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = from_utf8(&raw[..sep]);
    let mut lines = head.split("\r\n");
    let status_line = lines.next()?;
    let status = status_line.split_whitespace().nth(1)?.parse::<u16>().ok()?;
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    let body = raw[sep + 4..].to_vec();
    Some(WireResponse {
        status,
        headers,
        body,
    })
}

fn build_http_request(
    method: &str,
    target: &str,
    port: u16,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) -> Vec<u8> {
    let mut out = format!("{method} {target} HTTP/1.1\r\n");
    let mut has_host = false;
    for (k, v) in extra_headers {
        if k.eq_ignore_ascii_case("Host") {
            has_host = true;
        }
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    if !has_host {
        out.push_str(&format!("Host: 127.0.0.1:{port}\r\n"));
    }
    if !body.is_empty() {
        out.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    out.push_str("Connection: close\r\n\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

// ---- Test doubles -------------------------------------------------------------------------------

#[derive(Default)]
struct FakeAgentLog {
    spawned: Vec<(String, String, Vec<String>, String)>,
    written: HashMap<String, Vec<Object>>,
    terminated: Vec<String>,
}

struct FakeAgentProc {
    stream_id: String,
    log: Rc<RefCell<FakeAgentLog>>,
    running: bool,
}

impl AgentProcess for FakeAgentProc {
    fn write_line(&mut self, bytes: &[u8]) -> bool {
        if let Ok(Value::Object(o)) = parse(bytes) {
            self.log
                .borrow_mut()
                .written
                .entry(self.stream_id.clone())
                .or_default()
                .push(o);
        }
        self.running
    }

    fn terminate(&mut self) {
        self.running = false;
        self.log
            .borrow_mut()
            .terminated
            .push(self.stream_id.clone());
    }

    fn kill(&mut self) {
        self.running = false;
        self.log
            .borrow_mut()
            .terminated
            .push(self.stream_id.clone());
    }

    fn is_running(&self) -> bool {
        self.running
    }
}

struct FakeAgentSpawner {
    log: Rc<RefCell<FakeAgentLog>>,
}

impl AgentSpawner for FakeAgentSpawner {
    fn spawn(
        &mut self,
        stream_id: &str,
        program: &str,
        args: &[String],
        cwd: &str,
    ) -> Result<Box<dyn AgentProcess>, String> {
        self.log.borrow_mut().spawned.push((
            stream_id.to_owned(),
            program.to_owned(),
            args.to_vec(),
            cwd.to_owned(),
        ));
        Ok(Box::new(FakeAgentProc {
            stream_id: stream_id.to_owned(),
            log: self.log.clone(),
            running: true,
        }))
    }
}

#[derive(Default)]
struct FakeCommandLog {
    spawned: Vec<(String, String, String, Vec<String>, String)>,
    killed: Vec<String>,
}

struct FakeCommandProc {
    tid: String,
    log: Rc<RefCell<FakeCommandLog>>,
    running: bool,
}

impl CommandProcess for FakeCommandProc {
    fn kill(&mut self) {
        self.running = false;
        self.log.borrow_mut().killed.push(self.tid.clone());
    }

    fn is_running(&self) -> bool {
        self.running
    }
}

struct FakeCommandSpawner {
    log: Rc<RefCell<FakeCommandLog>>,
}

impl CommandSpawner for FakeCommandSpawner {
    fn spawn(
        &mut self,
        stream_id: &str,
        terminal_id: &str,
        command: &str,
        args: &[String],
        cwd: &str,
        _env: &[(String, String)],
    ) -> Result<Box<dyn CommandProcess>, String> {
        self.log.borrow_mut().spawned.push((
            stream_id.to_owned(),
            terminal_id.to_owned(),
            command.to_owned(),
            args.to_vec(),
            cwd.to_owned(),
        ));
        Ok(Box::new(FakeCommandProc {
            tid: terminal_id.to_owned(),
            log: self.log.clone(),
            running: true,
        }))
    }
}

#[derive(Default)]
struct FakePtyLog {
    spawned: Vec<(String, String, i32, i32)>,
    inputs: HashMap<String, Vec<Vec<u8>>>,
    resizes: HashMap<String, Vec<(i32, i32)>>,
    closed: Vec<String>,
}

struct FakePtyProc {
    id: String,
    log: Rc<RefCell<FakePtyLog>>,
}

impl PtyProcess for FakePtyProc {
    fn write(&mut self, data: &[u8]) -> bool {
        self.log
            .borrow_mut()
            .inputs
            .entry(self.id.clone())
            .or_default()
            .push(data.to_vec());
        true
    }

    fn resize(&mut self, columns: i32, rows: i32) {
        self.log
            .borrow_mut()
            .resizes
            .entry(self.id.clone())
            .or_default()
            .push((columns, rows));
    }

    fn close(&mut self) {
        self.log.borrow_mut().closed.push(self.id.clone());
    }
}

struct FakePtyFactory {
    log: Rc<RefCell<FakePtyLog>>,
}

impl PtyFactory for FakePtyFactory {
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
        self.log
            .borrow_mut()
            .spawned
            .push((id.to_owned(), folder.to_owned(), columns, rows));
        Ok(Box::new(FakePtyProc {
            id: id.to_owned(),
            log: self.log.clone(),
        }))
    }
}

#[derive(Default)]
struct FakeSyncState {
    before_calls: usize,
    after_calls: usize,
    changed_calls: usize,
    hold_ticket: Option<SyncTicket>,
}

struct FakeSyncHook {
    state: Rc<RefCell<FakeSyncState>>,
}

impl SyncHook for FakeSyncHook {
    fn status(&self) -> Object {
        let mut o = Object::new();
        o.insert("enabled", true);
        o.insert("state", "idle");
        o
    }

    fn sync_before_turn(&mut self) -> Option<SyncTicket> {
        let mut st = self.state.borrow_mut();
        st.before_calls += 1;
        st.hold_ticket
    }

    fn sync_after_turn(&mut self) {
        self.state.borrow_mut().after_calls += 1;
    }

    fn changed(&mut self) {
        self.state.borrow_mut().changed_calls += 1;
    }
}

#[derive(Default)]
struct FakeGitState {
    worktrees: Vec<Worktree>,
    /// Local branches that are there without a worktree.
    left_branches: Vec<String>,
    branches: Vec<Branch>,
    changes: Vec<GitFileChange>,
    commits: Vec<GitCommitRequest>,
    pushes: usize,
    prs: Vec<GitPullRequest>,
    restores: Vec<String>,
    pending_checkpoint_ticket: Option<GitTicket>,
    pending_worktree_ticket: Option<GitTicket>,
    checkpoints_taken: Vec<String>,
}

struct FakeGitBackend {
    state: Rc<RefCell<FakeGitState>>,
}

impl FakeGitBackend {
    fn new(state: Rc<RefCell<FakeGitState>>) -> Self {
        Self { state }
    }
}

impl GitBackend for FakeGitBackend {
    fn has_branch(&self, _folder: &str, branch: &str) -> bool {
        self.state
            .borrow()
            .left_branches
            .iter()
            .any(|b| b == branch)
    }

    fn worktrees(&mut self, _folder: &str) -> GitOp<GitWorktreeList> {
        GitOp::Ready(GitWorktreeList {
            ok: true,
            worktrees: self.state.borrow().worktrees.clone(),
            error: String::new(),
        })
    }

    fn add_worktree(
        &mut self,
        _folder: &str,
        target: &str,
        branch: &str,
        _base: &str,
    ) -> GitOp<GitOutcome> {
        self.state.borrow_mut().worktrees.push(Worktree {
            path: target.to_owned(),
            head: "abc1234".to_owned(),
            branch: branch.to_owned(),
            ..Worktree::default()
        });
        if let Some(ticket) = self.state.borrow().pending_worktree_ticket {
            return GitOp::Pending(ticket);
        }
        GitOp::Ready(GitOutcome {
            ok: true,
            message: "worktree created".to_owned(),
            value: branch.to_owned(),
            url: String::new(),
        })
    }

    fn origin_head(&mut self, _folder: &str) -> GitOp<Option<String>> {
        GitOp::Ready(Some("main".to_owned()))
    }

    fn branches(&mut self, _folder: &str) -> GitOp<GitBranchList> {
        GitOp::Ready(GitBranchList {
            ok: true,
            branches: self.state.borrow().branches.clone(),
            error: String::new(),
        })
    }

    fn status(&mut self, _folder: &str) -> GitOp<GitStatusReport> {
        let changes = self.state.borrow().changes.clone();
        GitOp::Ready(GitStatusReport {
            ok: true,
            status: Status {
                branch: BranchStatus {
                    oid: "abc1234".to_owned(),
                    head: "main".to_owned(),
                    ..BranchStatus::default()
                },
                ..Status::default()
            },
            changes,
            error: String::new(),
        })
    }

    fn changes_since(&mut self, _folder: &str, _since: &str) -> GitOp<GitChangesReport> {
        GitOp::Ready(GitChangesReport {
            ok: true,
            changes: self.state.borrow().changes.clone(),
            error: String::new(),
        })
    }

    fn file_texts(&mut self, _folder: &str, req: &GitFileTextsRequest) -> GitOp<GitFileTexts> {
        GitOp::Ready(GitFileTexts {
            ok: true,
            path: req.path.clone(),
            old_text: "old line\n".to_owned(),
            new_text: "new line żółw\n".to_owned(),
            old_exists: true,
            new_exists: true,
            ..GitFileTexts::default()
        })
    }

    fn repository(&mut self, folder: &str) -> GitOp<GitRepoInfo> {
        GitOp::Ready(GitRepoInfo {
            is_repo: true,
            bare: false,
            top_level: folder.to_owned(),
        })
    }

    fn commit(&mut self, _folder: &str, req: &GitCommitRequest) -> GitOp<GitOutcome> {
        self.state.borrow_mut().commits.push(req.clone());
        GitOp::Ready(GitOutcome {
            ok: true,
            message: "committed".to_owned(),
            value: "deadbeef".to_owned(),
            url: String::new(),
        })
    }

    fn push(&mut self, _folder: &str) -> GitOp<GitOutcome> {
        self.state.borrow_mut().pushes += 1;
        GitOp::Ready(GitOutcome {
            ok: true,
            message: "pushed".to_owned(),
            value: "origin/main".to_owned(),
            url: String::new(),
        })
    }

    fn pull_request_target(&mut self, _folder: &str, _head: &str) -> GitOp<ForkTarget> {
        GitOp::Ready(ForkTarget::default())
    }

    fn create_pull_request(&mut self, _folder: &str, req: &GitPullRequest) -> GitOp<GitOutcome> {
        self.state.borrow_mut().prs.push(req.clone());
        GitOp::Ready(GitOutcome {
            ok: true,
            message: "created".to_owned(),
            value: String::new(),
            url: "https://github.com/jan/repo/pull/42".to_owned(),
        })
    }

    fn checkpoint(&mut self, _folder: &str, id: &str) -> GitOp<GitOutcome> {
        self.state
            .borrow_mut()
            .checkpoints_taken
            .push(id.to_owned());
        if let Some(ticket) = self.state.borrow().pending_checkpoint_ticket {
            return GitOp::Pending(ticket);
        }
        GitOp::Ready(GitOutcome {
            ok: true,
            message: String::new(),
            value: id.to_owned(),
            url: String::new(),
        })
    }

    fn drop_checkpoints(&mut self, _folder: &str, _ids: &[String]) {}

    fn restore(&mut self, _folder: &str, id: &str) -> GitOp<GitRestoreReport> {
        self.state.borrow_mut().restores.push(id.to_owned());
        GitOp::Ready(GitRestoreReport {
            ok: true,
            restored: vec!["src/main.rs".to_owned()],
            removed: Vec::new(),
            kept: Vec::new(),
            error: String::new(),
        })
    }
}

// ---- Host harness -------------------------------------------------------------------------------

struct HostHarness {
    mem: Rc<RefCell<MemStateFs>>,
    fs: FsHandle,
    clock: Arc<FixedClock>,
    host: AcpHost,
    agent_log: Rc<RefCell<FakeAgentLog>>,
    cmd_log: Rc<RefCell<FakeCommandLog>>,
    pty_log: Rc<RefCell<FakePtyLog>>,
    port: u16,
    next_conn: u64,
    conn_buffers: HashMap<ConnId, Vec<u8>>,
    state_file: String,
}

impl HostHarness {
    fn new(options: AcpHostOptions) -> Self {
        let mem = Rc::new(RefCell::new(MemStateFs::new()));
        mem.borrow_mut().insert_dir("/vault");
        mem.borrow_mut()
            .insert_file("/vault/Notatka.md", "linia 1\nżółw 2\nlinia 3\n".as_bytes());
        let fs: FsHandle = mem.clone();
        Self::on_fs(options, mem, fs, "/vault")
    }

    /// A harness whose host works on `fs` (e.g. the real disk) with the notebook at `root`;
    /// `mem` is then only a spare in-memory file system nobody writes to.
    fn on_fs(
        mut options: AcpHostOptions,
        mem: Rc<RefCell<MemStateFs>>,
        fs: FsHandle,
        root: &str,
    ) -> Self {
        let clock = Arc::new(FixedClock::new(
            civil::date(2026, 11, 15).at(12, 0, 0, 0),
            1_794_744_000_000,
        ));
        if options.state_file.is_empty() {
            options.state_file = "/state/acp-remote.json".to_owned();
        }
        if options.agents.is_empty() && options.agents_file.is_empty() {
            options.agents.push(HostAgent {
                id: "fake".to_owned(),
                name: "Fake".to_owned(),
                command: "/bin/fake-agent --acp".to_owned(),
            });
        }
        if options.host_name.is_empty() || options.host_name == "localhost" {
            options.host_name = "Biurko".to_owned();
        }
        let port = if options.port == 0 {
            18790
        } else {
            options.port
        };
        let agent_log = Rc::new(RefCell::new(FakeAgentLog::default()));
        let cmd_log = Rc::new(RefCell::new(FakeCommandLog::default()));
        let pty_log = Rc::new(RefCell::new(FakePtyLog::default()));
        let state_file = options.state_file.clone();
        let mut host = AcpHost::new(root, options, fs.clone(), clock.clone());
        host.set_agent_spawner(Box::new(FakeAgentSpawner {
            log: agent_log.clone(),
        }));
        host.set_command_spawner(Box::new(FakeCommandSpawner {
            log: cmd_log.clone(),
        }));
        host.set_pty_factory(Box::new(FakePtyFactory {
            log: pty_log.clone(),
        }));
        Self {
            mem,
            fs,
            clock,
            host,
            agent_log,
            cmd_log,
            pty_log,
            port,
            next_conn: 1,
            conn_buffers: HashMap::new(),
            state_file,
        }
    }

    fn start(&mut self) {
        self.host.start(self.port).expect("start AcpHost");
    }

    fn drain_actions(&mut self) {
        for act in self.host.take_actions() {
            if let HostTransportAction::Write { conn, bytes } = act {
                self.conn_buffers.entry(conn).or_default().extend(bytes);
            }
        }
    }

    fn open_request(
        &mut self,
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> ConnId {
        let conn = self.next_conn;
        self.next_conn += 1;
        let raw = build_http_request(method, target, self.port, headers, body);
        self.host.accept(
            conn,
            HostAddress::parse("127.0.0.1"),
            40000 + self.next_conn as u16,
        );
        self.host.receive(conn, &raw);
        self.drain_actions();
        conn
    }

    fn take_response(&mut self, conn: ConnId) -> Option<WireResponse> {
        self.drain_actions();
        let bytes = self.conn_buffers.get(&conn)?;
        let parsed = parse_wire_response(bytes)?;
        self.conn_buffers.remove(&conn);
        self.host.disconnect(conn);
        Some(parsed)
    }

    fn request(
        &mut self,
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> WireResponse {
        let conn = self.open_request(method, target, headers, body);
        self.take_response(conn)
            .expect("expected immediate HTTP response")
    }

    fn json_req(
        &mut self,
        method: &str,
        target: &str,
        token: Option<&str>,
        body: Option<&Object>,
    ) -> WireResponse {
        let auth = token.map(|t| format!("Bearer {t}"));
        let mut hdrs: Vec<(&str, &str)> = Vec::new();
        if let Some(a) = &auth {
            hdrs.push(("Authorization", a));
        }
        let payload = if let Some(obj) = body {
            hdrs.push(("Content-Type", "application/json"));
            to_json(&Value::Object(obj.clone()), JsonFormat::Compact).into_bytes()
        } else {
            Vec::new()
        };
        self.request(method, target, &hdrs, &payload)
    }

    fn set_pairing_code(&mut self, code: &str) {
        let exp = self.clock.now_utc_ms() + 10 * 60 * 1000;
        let mut store = HostStateStore::new(&self.state_file, self.fs.clone());
        store
            .update(|s| {
                s.pairing_hash = secret_hash(code);
                s.pairing_expires_ms = Some(exp);
                s.pairing_attempts = 0;
                true
            })
            .expect("set pairing code");
    }

    fn pair_device(&mut self, name: &str) -> (String, String) {
        let code = new_pairing_code();
        self.set_pairing_code(&code);
        let mut body = Object::new();
        body.insert("code", format_pairing_code(&code));
        body.insert("name", name);
        let r = self.json_req("POST", "/acp/v1/pair", None, Some(&body));
        assert_eq!(r.status, 200, "pair failed: {}", from_utf8(&r.body));
        let j = r.json();
        let token = j.value("token").to_qstring();
        let id = j.value("device").to_object().value("id").to_qstring();
        (token, id)
    }

    fn open_stream(&mut self, token: &str, agent: &str, features: &[&str]) -> String {
        let mut body = Object::new();
        body.insert("agent", agent);
        if !features.is_empty() {
            body.insert(
                "features",
                Value::Array(features.iter().map(|f| Value::from(*f)).collect()),
            );
        }
        let r = self.json_req("POST", "/acp/v1/streams", Some(token), Some(&body));
        assert_eq!(r.status, 201, "open stream failed: {}", from_utf8(&r.body));
        r.json().value("stream").to_qstring()
    }

    fn send_to_stream(
        &mut self,
        token: &str,
        stream: &str,
        from: i64,
        msgs: Vec<Object>,
    ) -> WireResponse {
        let mut body = Object::new();
        body.insert("from", from);
        body.insert(
            "messages",
            Value::Array(msgs.into_iter().map(Value::Object).collect()),
        );
        self.json_req(
            "POST",
            &format!("/acp/v1/streams/{stream}/send"),
            Some(token),
            Some(&body),
        )
    }

    fn agent_send(&mut self, stream: &str, obj: &Object) {
        let mut line = to_json(&Value::Object(obj.clone()), JsonFormat::Compact).into_bytes();
        line.push(b'\n');
        self.host.on_agent_stdout(stream, &line);
        self.drain_actions();
    }
}

// ---- Tests --------------------------------------------------------------------------------------

/// The agent ended: a message of the user written into its stream is refused, so that the device
/// sends it through a new one. What the stream had before is confirmed still, and so is the rest.
#[test]
fn a_prompt_for_an_agent_that_ended_is_refused() {
    let mut h = HostHarness::new(AcpHostOptions {
        agents: vec![parse_host_agent("claude").expect("preset claude")],
        ..AcpHostOptions::default()
    });
    h.start();
    let (token, _) = h.pair_device("Telefon");
    let stream = h.open_stream(&token, "claude", &[]);
    let prompt = |id: i64, method: &str| {
        let mut message = Object::new();
        message.insert("jsonrpc", "2.0");
        message.insert("id", id);
        message.insert("method", method);
        message
    };
    let first = prompt(1, "session/prompt");
    let sent = h.send_to_stream(&token, &stream, 0, vec![first.clone()]);
    assert_eq!(
        (sent.status, sent.json().value("received").to_int()),
        (200, 1)
    );

    h.host.on_agent_exited(&stream, 1, false);
    h.drain_actions();
    // (Its confirmation was lost: sent again, alone and with a new one behind it.)
    let again = h.send_to_stream(&token, &stream, 0, vec![first.clone()]);
    assert_eq!(
        (again.status, again.json().value("received").to_int()),
        (200, 1)
    );
    let second = prompt(2, "session/prompt");
    for (from, batch) in [(0, vec![first, second.clone()]), (1, vec![second])] {
        let refused = h.send_to_stream(&token, &stream, from, batch);
        assert_eq!(refused.status, 404);
        let error = refused.json().value("error").to_object();
        assert_eq!(error.value("code").to_qstring(), "no_stream");
    }
    let cancel = h.send_to_stream(&token, &stream, 1, vec![prompt(3, "session/cancel")]);
    assert_eq!(
        (cancel.status, cancel.json().value("received").to_int()),
        (200, 2)
    );
}

#[test]
fn agents_parsing_rewriting_and_helpers() {
    let claude = parse_host_agent("claude").expect("preset claude");
    assert_eq!(claude.id, "claude");
    assert_eq!(claude.name, "Claude Code");

    let custom = parse_host_agent("moj:Mój agent=/usr/bin/a --flag \"two words\"").expect("custom");
    assert_eq!(custom.id, "moj");
    assert_eq!(custom.name, "Mój agent");
    assert_eq!(custom.command, "/usr/bin/a --flag \"two words\"");
    assert!(parse_host_agent("").is_err());
    assert!(parse_host_agent("bad id=cmd").is_err());

    assert_eq!(
        split_command(r#"/usr/bin/a "two words" "a""b" plain"#),
        vec!["/usr/bin/a", "two words", r#"a"b"#, "plain"]
    );

    let list = parse_host_agents("codex; moj=/usr/bin/a;").expect("parse_host_agents");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "codex");
    assert_eq!(list[1].command, "/usr/bin/a");

    // tools_server + rewrite_for_agent + served_here.
    let srv = tools_server("/usr/bin/brulion-cli", "/vault");
    assert_eq!(srv.value("name").to_qstring(), "brulion");
    let mut new_req = Object::new();
    new_req.insert("jsonrpc", "2.0");
    new_req.insert("id", 1_i64);
    new_req.insert("method", "session/new");
    let mut params = Object::new();
    params.insert("cwd", "/phone/ignored");
    new_req.insert("params", params);
    let srv_val = Value::Object(srv);
    let rewritten =
        rewrite_for_agent(&new_req, "/vault", std::slice::from_ref(&srv_val)).expect("rewritten");
    assert_eq!(
        rewritten
            .value("params")
            .to_object()
            .value("cwd")
            .to_qstring(),
        "/vault"
    );
    assert_eq!(
        rewritten
            .value("params")
            .to_object()
            .value("mcpServers")
            .items()
            .len(),
        1
    );

    let mut fs_req = Object::new();
    fs_req.insert("id", 1_i64);
    fs_req.insert("method", "fs/read_text_file");
    assert!(served_here(&fs_req));
    let mut term_req = Object::new();
    term_req.insert("id", 2_i64);
    term_req.insert("method", "terminal/create");
    assert!(served_here(&term_req));
    let mut normal_req = Object::new();
    normal_req.insert("id", 3_i64);
    normal_req.insert("method", "session/update");
    assert!(!served_here(&normal_req));

    // text_lines & keep_last.
    assert_eq!(text_lines("a\nb\nc\nd", 2, 2), "b\nc\n");
    let (kept, trunc) = keep_last(b"hello world", 5);
    assert!(trunc);
    assert_eq!(kept, b"world");
    let (all, not_trunc) = keep_last(b"abc", 5);
    assert!(!not_trunc);
    assert_eq!(all, b"abc");
}

fn agents_json(entries: &[(&str, &str, &str)]) -> Vec<u8> {
    let list = entries
        .iter()
        .map(|(id, name, command)| {
            let mut o = Object::new();
            o.insert("id", *id);
            o.insert("name", *name);
            o.insert("command", *command);
            Value::Object(o)
        })
        .collect();
    to_json(&Value::Array(list), JsonFormat::Compact).into_bytes()
}

const AGENTS_FILE: &str = "/state/agents.json";

#[test]
fn agents_file_takes_every_field_as_it_is() {
    let mut mem = MemStateFs::new();
    let long_id = "a".repeat(64);
    mem.insert_file(
        AGENTS_FILE,
        agents_json(&[
            ("moj", "a=b: żółw", "/usr/bin/a --x=y:z"),
            ("claude", "", "/opt/claude-agent-acp"),
            ("codex", "", ""),
            (&long_id, "", "/usr/bin/b"),
        ]),
    );
    let inline = parse_host_agents("inny=/usr/bin/c").expect("inline");
    let agents = load_host_agents(AGENTS_FILE, &inline, &mem).expect("load");
    let fields: Vec<(&str, &str, &str)> = agents
        .iter()
        .map(|a| (a.id.as_str(), a.name.as_str(), a.command.as_str()))
        .collect();
    assert_eq!(
        fields,
        vec![
            ("moj", "a=b: żółw", "/usr/bin/a --x=y:z"),
            ("claude", "Claude Code", "/opt/claude-agent-acp"),
            ("codex", "Codex", "npx -y @agentclientprotocol/codex-acp"),
            (long_id.as_str(), long_id.as_str(), "/usr/bin/b"),
            ("inny", "inny", "/usr/bin/c"),
        ]
    );

    // The same id twice, and entries that are none; no error tells what a command holds.
    let twice = parse_host_agents("claude=/usr/bin/c").expect("inline");
    let err = load_host_agents(AGENTS_FILE, &twice, &mem).unwrap_err();
    assert!(
        err.contains(AGENTS_FILE) && err.contains("entry 2"),
        "{err}"
    );
    mem.insert_file(
        AGENTS_FILE,
        agents_json(&[
            ("moj", "", "/bin/a"),
            ("inny", "", "/bin/a"),
            ("moj", "", "/bin/b"),
        ]),
    );
    let err = load_host_agents(AGENTS_FILE, &[], &mem).unwrap_err();
    assert!(
        err.contains(AGENTS_FILE) && err.contains("entry 3"),
        "{err}"
    );
    let too_long = "a".repeat(65);
    for (id, command) in [
        ("bad id", "/usr/bin/a --key s3cret"),
        ("moj=x", "/usr/bin/a --key s3cret"),
        (too_long.as_str(), "/usr/bin/a --key s3cret"),
        ("nieznany", ""),
    ] {
        mem.insert_file(AGENTS_FILE, agents_json(&[(id, "", command)]));
        let err = load_host_agents(AGENTS_FILE, &[], &mem).expect_err(id);
        assert!(err.contains("entry 1") && !err.contains("s3cret"), "{err}");
    }
    let err = parse_host_agent("bad id=/usr/bin/a --key s3cret").unwrap_err();
    assert!(!err.contains("s3cret"), "{err}");
}

#[test]
fn a_command_is_told_as_its_program_only() {
    for (command, name) in [
        ("/opt/my tools/agent --key s3cret", "my"),
        ("\"/opt/my tools/agent\" --key s3cret", "agent"),
        ("C:\\Tools\\agent.exe --key s3cret", "agent.exe"),
        ("npx -y pkg", "npx"),
        ("", ""),
    ] {
        assert_eq!(command_program_name(command), name);
    }
}

/// The ids and commands `GET info` gives.
fn offered(h: &mut HostHarness, token: &str) -> Vec<(String, String)> {
    let info = h.json_req("GET", "/acp/v1/info", Some(token), None);
    assert_eq!(info.status, 200);
    info.json()
        .value("agents")
        .items()
        .iter()
        .map(|a| (a.get("id").to_qstring(), a.get("command").to_qstring()))
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[test]
fn agents_file_is_read_again_while_the_server_runs() {
    let mut h = HostHarness::new(AcpHostOptions {
        agents: parse_host_agents("staly=/bin/staly").expect("inline"),
        agents_file: AGENTS_FILE.to_owned(),
        ..AcpHostOptions::default()
    });
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let sink = log.clone();
    h.host.set_log(Box::new(move |line| {
        sink.borrow_mut().push(line.to_owned())
    }));
    h.mem.borrow_mut().insert_file(
        AGENTS_FILE,
        agents_json(&[("moj", "Mój", "/opt/bin/moj --key s3cret")]),
    );
    h.start();
    let (token, _) = h.pair_device("Telefon");
    assert_eq!(
        offered(&mut h, &token),
        pairs(&[("moj", "moj"), ("staly", "staly")])
    );
    let stream = h.open_stream(&token, "moj", &[]);

    // An agent added is there for the next request, without `info` asked first.
    h.mem.borrow_mut().insert_file(
        AGENTS_FILE,
        agents_json(&[
            ("moj", "Mój", "/opt/bin/moj --key s3cret"),
            ("nowy", "Nowy", "/opt/bin/nowy"),
        ]),
    );
    h.open_stream(&token, "nowy", &[]);
    assert_eq!(
        offered(&mut h, &token),
        pairs(&[("moj", "moj"), ("nowy", "nowy"), ("staly", "staly")])
    );

    // Changed and removed: the running stream of the removed one goes on.
    h.mem
        .borrow_mut()
        .insert_file(AGENTS_FILE, agents_json(&[("nowy", "Nowy", "/opt/bin/ny")]));
    assert_eq!(
        offered(&mut h, &token),
        pairs(&[("nowy", "ny"), ("staly", "staly")])
    );
    let mut body = Object::new();
    body.insert("agent", "moj");
    assert_eq!(
        h.json_req("POST", "/acp/v1/streams", Some(&token), Some(&body))
            .status,
        404
    );
    let mut msg = Object::new();
    msg.insert("jsonrpc", "2.0");
    msg.insert("id", 1_i64);
    msg.insert("method", "initialize");
    assert_eq!(h.send_to_stream(&token, &stream, 0, vec![msg]).status, 200);
    assert_eq!(h.agent_log.borrow().written[&stream].len(), 1);
    assert!(h.agent_log.borrow().terminated.is_empty());

    // Broken, then gone: the last good list stays, each said once and without the content.
    let kept = pairs(&[("nowy", "ny"), ("staly", "staly")]);
    let said = |log: &Rc<RefCell<Vec<String>>>| {
        log.borrow()
            .iter()
            .filter(|l| l.contains("the agents stay as they were"))
            .count()
    };
    h.mem
        .borrow_mut()
        .insert_file(AGENTS_FILE, b"[{\"id\": \"s3cret");
    assert_eq!(offered(&mut h, &token), kept);
    assert_eq!(offered(&mut h, &token), kept);
    assert_eq!(said(&log), 1);
    h.mem.borrow_mut().remove_file(AGENTS_FILE).expect("remove");
    assert_eq!(offered(&mut h, &token), kept);
    assert_eq!(offered(&mut h, &token), kept);
    assert_eq!(said(&log), 2);

    // Back, and empty: only the agent of the command line.
    h.mem.borrow_mut().insert_file(AGENTS_FILE, b"[]");
    assert_eq!(offered(&mut h, &token), pairs(&[("staly", "staly")]));

    // The log names the agents, never their commands or folders.
    let lines = log.borrow().join("\n");
    assert!(lines.contains(": starting Mój"), "{lines}");
    assert!(!lines.contains("s3cret"), "{lines}");
    assert!(!lines.contains("/opt/bin"), "{lines}");
    assert!(!lines.contains("/vault"), "{lines}");
}

#[test]
fn agents_that_come_later_work_on_a_server_started_with_none() {
    let options = AcpHostOptions {
        agents_file: AGENTS_FILE.to_owned(),
        ..AcpHostOptions::default()
    };
    // Without a link to the app such a server is of no use, and a broken file is said at once.
    let mut alone = HostHarness::new(options.clone());
    alone.mem.borrow_mut().insert_file(AGENTS_FILE, b"[]");
    assert!(alone.host.start(alone.port).is_err());
    alone.mem.borrow_mut().insert_file(AGENTS_FILE, b"{");
    assert!(alone.host.start(alone.port).is_err());

    let mut h = HostHarness::new(AcpHostOptions {
        app_socket: "/run/brulion.sock".to_owned(),
        app_token: "grant".to_owned(),
        ..options
    });
    h.mem.borrow_mut().insert_file(AGENTS_FILE, b"[]");
    h.start();
    let (token, _) = h.pair_device("Telefon");
    assert!(offered(&mut h, &token).is_empty());
    h.mem.borrow_mut().insert_file(
        AGENTS_FILE,
        agents_json(&[("nowy", "Nowy", "\"/opt/my tools/nowy\" --acp")]),
    );
    let stream = h.open_stream(&token, "nowy", &[]);
    assert_eq!(
        h.agent_log.borrow().spawned,
        vec![(
            stream,
            "/opt/my tools/nowy".to_owned(),
            vec!["--acp".to_owned()],
            "/vault".to_owned()
        )]
    );
}

#[test]
fn state_file_pairing_link_qr_and_startup_helpers() {
    let code = new_pairing_code();
    let formatted = format_pairing_code(&code);
    assert_eq!(formatted.len(), 9);
    assert_eq!(&formatted[4..5], "-");

    let tok = new_device_token();
    assert!(tok.len() > 20);
    assert_ne!(secret_hash(&tok), tok);

    let link = pairing_link("https://desk.ts.net:8790", &formatted);
    assert!(link.starts_with("brulion://pair?"));
    assert!(link.contains("desk.ts.net"));
    let qr = terminal_qr_code(&link);
    assert!(!qr.is_empty());

    let mem = Rc::new(RefCell::new(MemStateFs::new()));
    let fs: FsHandle = mem.clone();
    let mut store = HostStateStore::new("/state/acp-remote.json", fs.clone());
    store
        .update(|s| {
            s.public_url = "https://desk.ts.net:8790".to_owned();
            s.pairing_hash = secret_hash(&code);
            s.pairing_expires_ms = Some(1_800_000_000_000);
            true
        })
        .expect("save state");
    let reloaded = HostState::from_json(&store.state().to_json());
    assert_eq!(reloaded.public_url, "https://desk.ts.net:8790");
    assert_eq!(reloaded.pairing_hash, secret_hash(&code));

    assert_eq!(
        parse_host_listen("localhost").expect("localhost"),
        HostAddress::parse("127.0.0.1")
    );
    assert!(parse_host_listen("bad-host").is_err());

    let mut h = HostHarness::new(AcpHostOptions {
        port: 8790,
        ..AcpHostOptions::default()
    });
    h.start();
    let agents = [HostAgent {
        id: "fake".to_owned(),
        name: "Fake".to_owned(),
        command: "/bin/fake".to_owned(),
    }];
    let env = host_started_envelope(
        "acp.serve",
        "/vault",
        &h.host,
        &HostAddress::parse("127.0.0.1"),
        &agents,
        true,
        false,
        false,
        "",
        None,
        "/state/acp-remote.json",
    );
    assert_eq!(env.value("result").to_object().value("port").to_int(), 8790);
    assert!(
        format_cannot_listen(&HostAddress::parse("127.0.0.1"), 8790, "in use").contains("8790")
    );
}

#[test]
fn pairing_attempts_expiry_info_and_refusals() {
    let mut h = HostHarness::new(AcpHostOptions::default());
    h.start();

    // Unpaired 401, unknown path 404, wrong Host 421, wrong Origin 403.
    assert_eq!(h.json_req("GET", "/acp/v1/info", None, None).status, 401);
    assert_eq!(
        h.json_req("GET", "/acp/v1/info", Some("wrong-token"), None)
            .status,
        401
    );
    assert_eq!(h.json_req("GET", "/nowhere", None, None).status, 404);
    assert_eq!(
        h.request("GET", "/", &[("Host", "evil.example:18790")], b"")
            .status,
        421
    );
    assert_eq!(
        h.request("GET", "/", &[("Origin", "https://evil.example")], b"")
            .status,
        403
    );

    // Pairing without code, wrong code x5 invalidates code, expiry rejected, valid code single-use.
    h.set_pairing_code("ABCD2345");
    let mut bad_body = Object::new();
    bad_body.insert("code", "ZZZZ9999");
    bad_body.insert("name", "Telefon");
    for _ in 0..5 {
        let r = h.json_req("POST", "/acp/v1/pair", None, Some(&bad_body));
        assert_eq!(r.status, 403);
    }
    let mut good_body = Object::new();
    good_body.insert("code", "abcd-2345");
    good_body.insert("name", "Telefon");
    assert_eq!(
        h.json_req("POST", "/acp/v1/pair", None, Some(&good_body))
            .status,
        403
    );

    // Valid code works case-insensitively and only once.
    h.set_pairing_code("EFGH6789");
    let mut ok_body = Object::new();
    ok_body.insert("code", "efgh 6789");
    ok_body.insert("name", "Telefon żółw");
    let paired = h.json_req("POST", "/acp/v1/pair", None, Some(&ok_body));
    assert_eq!(paired.status, 200);
    let token = paired.json().value("token").to_qstring();
    assert!(!token.is_empty());
    assert_eq!(
        h.json_req("POST", "/acp/v1/pair", None, Some(&ok_body))
            .status,
        403
    );

    // GET /acp/v1/info reports host, agents, features.
    let info = h.json_req("GET", "/acp/v1/info", Some(&token), None);
    assert_eq!(info.status, 200);
    let ij = info.json();
    assert_eq!(ij.value("host").to_qstring(), "Biurko");
    assert_eq!(ij.value("agents").items().len(), 1);

    // Unknown agent -> 404.
    let mut unk = Object::new();
    unk.insert("agent", "no-such-agent");
    assert_eq!(
        h.json_req("POST", "/acp/v1/streams", Some(&token), Some(&unk))
            .status,
        404
    );
}

#[test]
fn streams_fs_command_terminals_and_eviction() {
    let mut h = HostHarness::new(AcpHostOptions {
        stream_idle_ms: 5_000,
        ..AcpHostOptions::default()
    });
    h.start();

    let (token1, dev1) = h.pair_device("Telefon 1");
    let (token2, _dev2) = h.pair_device("Telefon 2");

    let s1 = h.open_stream(&token1, "fake", &[]);
    assert_eq!(h.host.stream_count(), 1);
    assert_eq!(h.agent_log.borrow().spawned.len(), 1);

    // Device 2 cannot touch Device 1's stream.
    assert_eq!(
        h.json_req(
            "GET",
            &format!("/acp/v1/streams/{s1}/receive?after=0&wait=0"),
            Some(&token2),
            None
        )
        .status,
        404
    );

    // Send with gap -> 409; valid send -> 200; duplicate send -> idempotent.
    let mut init_msg = Object::new();
    init_msg.insert("jsonrpc", "2.0");
    init_msg.insert("id", 1_i64);
    init_msg.insert("method", "initialize");
    assert_eq!(
        h.send_to_stream(&token1, &s1, 2, vec![init_msg.clone()])
            .status,
        409
    );
    let r = h.send_to_stream(&token1, &s1, 0, vec![init_msg.clone()]);
    assert_eq!(r.status, 200);
    assert_eq!(r.json().value("received").to_int(), 1);
    let r_dup = h.send_to_stream(&token1, &s1, 0, vec![init_msg]);
    assert_eq!(r_dup.status, 200);
    assert_eq!(h.agent_log.borrow().written[&s1].len(), 1);

    // Long-poll receive completes as soon as agent writes stdout.
    let auth1 = format!("Bearer {token1}");
    let poll_conn = h.open_request(
        "GET",
        &format!("/acp/v1/streams/{s1}/receive?after=0&wait=5"),
        &[("Authorization", &auth1)],
        b"",
    );
    assert!(h.take_response(poll_conn).is_none());
    let mut init_resp = Object::new();
    init_resp.insert("jsonrpc", "2.0");
    init_resp.insert("id", 1_i64);
    init_resp.insert("result", Value::Object(Object::new()));
    h.agent_send(&s1, &init_resp);
    let recv = h.take_response(poll_conn).expect("long-poll answered");
    assert_eq!(recv.status, 200);
    assert_eq!(recv.json().value("messages").items().len(), 1);

    // Host serves fs/read_text_file and fs/write_text_file locally (and refuses outside vault).
    let mut read_p = Object::new();
    read_p.insert("path", "/vault/Notatka.md");
    read_p.insert("line", 2_i64);
    read_p.insert("limit", 1_i64);
    let mut read_req = Object::new();
    read_req.insert("jsonrpc", "2.0");
    read_req.insert("id", 50_i64);
    read_req.insert("method", "fs/read_text_file");
    read_req.insert("params", read_p);
    h.agent_send(&s1, &read_req);
    let read_ans = h.agent_log.borrow().written[&s1]
        .last()
        .cloned()
        .expect("fs/read answer");
    assert_eq!(
        read_ans
            .value("result")
            .to_object()
            .value("content")
            .to_qstring(),
        "żółw 2\n"
    );

    let mut write_p = Object::new();
    write_p.insert("path", "/vault/Nowa.md");
    write_p.insert("content", "Cześć!\n");
    let mut write_req = Object::new();
    write_req.insert("jsonrpc", "2.0");
    write_req.insert("id", 51_i64);
    write_req.insert("method", "fs/write_text_file");
    write_req.insert("params", write_p);
    h.agent_send(&s1, &write_req);
    assert_eq!(
        h.mem.borrow().file_bytes("/vault/Nowa.md"),
        Some(b"Cze\xc5\x9b\xc4\x87!\n".as_slice())
    );

    let mut bad_write_p = Object::new();
    bad_write_p.insert("path", "/etc/passwd");
    bad_write_p.insert("content", "nope");
    let mut bad_write_req = Object::new();
    bad_write_req.insert("jsonrpc", "2.0");
    bad_write_req.insert("id", 52_i64);
    bad_write_req.insert("method", "fs/write_text_file");
    bad_write_req.insert("params", bad_write_p);
    h.agent_send(&s1, &bad_write_req);
    let bad_ans = h.agent_log.borrow().written[&s1]
        .last()
        .cloned()
        .expect("bad write err");
    assert!(bad_ans.contains_key("error"));

    // Agent command terminal: create -> output -> wait_for_exit -> release.
    let mut tc_p = Object::new();
    tc_p.insert("command", "echo");
    tc_p.insert("args", Value::Array(vec![Value::from("hi")]));
    let mut tc_req = Object::new();
    tc_req.insert("jsonrpc", "2.0");
    tc_req.insert("id", 60_i64);
    tc_req.insert("method", "terminal/create");
    tc_req.insert("params", tc_p);
    h.agent_send(&s1, &tc_req);
    assert_eq!(h.cmd_log.borrow().spawned.len(), 1);
    let tid = h.agent_log.borrow().written[&s1]
        .last()
        .expect("tc ans")
        .value("result")
        .to_object()
        .value("terminalId")
        .to_qstring();
    assert!(!tid.is_empty());
    h.host
        .on_command_output(&s1, &tid, "hello żółw\n".as_bytes());
    h.host.on_command_exited(&s1, &tid, 0, false);

    let mut out_p = Object::new();
    out_p.insert("terminalId", tid.as_str());
    let mut out_req = Object::new();
    out_req.insert("jsonrpc", "2.0");
    out_req.insert("id", 61_i64);
    out_req.insert("method", "terminal/output");
    out_req.insert("params", out_p);
    h.agent_send(&s1, &out_req);
    let out_ans = h.agent_log.borrow().written[&s1]
        .last()
        .cloned()
        .expect("term output");
    assert_eq!(
        out_ans
            .value("result")
            .to_object()
            .value("output")
            .to_qstring(),
        "hello żółw\n"
    );

    // One stream per agent retires old stream; revoking device closes active stream.
    let s1_new = h.open_stream(&token1, "fake", &[]);
    assert_ne!(s1_new, s1);
    assert!(h.agent_log.borrow().terminated.contains(&s1));
    assert!(h.cmd_log.borrow().killed.is_empty());
    let rev = acp_revoke("/state/acp-remote.json", &dev1, false, "", h.fs.clone());
    assert!(rev.ok);
    h.host.maintain();
    assert_eq!(
        h.json_req(
            "GET",
            &format!("/acp/v1/streams/{s1_new}/receive?after=0&wait=0"),
            Some(&token1),
            None
        )
        .status,
        401
    );
}

#[test]
fn kept_turns_and_waiting_questions() {
    let mut h = HostHarness::new(AcpHostOptions {
        question_wait_ms: 10_000,
        ..AcpHostOptions::default()
    });
    h.start();

    let (token, dev_id) = h.pair_device("Telefon");
    let stream = h.open_stream(&token, "fake", &[]);

    // Start a turn via session/prompt.
    let mut p_params = Object::new();
    p_params.insert("sessionId", "sess-1");
    p_params.insert("prompt", Value::Array(Vec::new()));
    let mut prompt = Object::new();
    prompt.insert("jsonrpc", "2.0");
    prompt.insert("id", 10_i64);
    prompt.insert("method", "session/prompt");
    prompt.insert("params", p_params);
    assert_eq!(
        h.send_to_stream(&token, &stream, 0, vec![prompt]).status,
        200
    );

    // Agent emits agent_message_chunk and asks permission while device is away.
    let mut content = Object::new();
    content.insert("type", "text");
    content.insert("text", "Pracuję nad notatką.");
    let mut update = Object::new();
    update.insert("sessionUpdate", "agent_message_chunk");
    update.insert("content", content);
    let mut upd_params = Object::new();
    upd_params.insert("sessionId", "sess-1");
    upd_params.insert("update", update);
    let mut upd_msg = Object::new();
    upd_msg.insert("jsonrpc", "2.0");
    upd_msg.insert("method", "session/update");
    upd_msg.insert("params", upd_params);
    h.agent_send(&stream, &upd_msg);

    // Disconnect/retire stream while turn is running: turn outlives stream!
    assert_eq!(
        h.json_req(
            "DELETE",
            &format!("/acp/v1/streams/{stream}"),
            Some(&token),
            None
        )
        .status,
        204
    );

    // Agent asks a permission question on the retired stream -> held until answered via POST turn.
    let mut opt = Object::new();
    opt.insert("optionId", "opt-yes");
    opt.insert("name", "Zgoda");
    opt.insert("kind", "allow_once");
    let mut perm_p = Object::new();
    perm_p.insert("sessionId", "sess-1");
    perm_p.insert("options", Value::Array(vec![Value::Object(opt)]));
    let mut perm_req = Object::new();
    perm_req.insert("jsonrpc", "2.0");
    perm_req.insert("id", 77_i64);
    perm_req.insert("method", "session/request_permission");
    perm_req.insert("params", perm_p);
    h.agent_send(&stream, &perm_req);

    let turn_get = h.json_req("GET", "/acp/v1/sessions/sess-1/turn", Some(&token), None);
    assert_eq!(turn_get.status, 200);
    assert_eq!(turn_get.json().value("state").to_qstring(), "running");
    assert!(turn_get.json().value("asking").to_bool());
    let question_id = turn_get
        .json()
        .value("question")
        .to_object()
        .value("id")
        .to_qstring();
    assert!(!question_id.is_empty());

    // Device answers the waiting question via POST /acp/v1/sessions/sess-1/turn.
    let mut ans_body = Object::new();
    ans_body.insert("question", question_id.as_str());
    ans_body.insert("optionId", "opt-yes");
    let ans = h.json_req(
        "POST",
        "/acp/v1/sessions/sess-1/turn",
        Some(&token),
        Some(&ans_body),
    );
    assert_eq!(ans.status, 200);
    assert!(h.agent_log.borrow().written[&stream].iter().any(|m| {
        m.value("id").to_int() == 77
            && m.value("result")
                .to_object()
                .value("outcome")
                .to_object()
                .value("optionId")
                .to_qstring()
                == "opt-yes"
    }));

    // Agent finishes turn.
    let mut res = Object::new();
    res.insert("stopReason", "end_turn");
    let mut done_msg = Object::new();
    done_msg.insert("jsonrpc", "2.0");
    done_msg.insert("id", 10_i64);
    done_msg.insert("result", res);
    h.agent_send(&stream, &done_msg);

    let kept = h.host.turn(&dev_id, "sess-1").expect("kept turn");
    assert_eq!(kept.state, HostTurnState::Done);
    assert_eq!(kept.stop_reason, "end_turn");
    assert!(kept.text.contains("Pracuję nad notatką."));
}

#[test]
fn browser_cors_pna_and_sync_hook() {
    let sync_state = Rc::new(RefCell::new(FakeSyncState {
        hold_ticket: Some(555),
        ..FakeSyncState::default()
    }));
    let mut h = HostHarness::new(AcpHostOptions {
        allowed_origins: vec!["https://web.brulion.app".to_owned()],
        sync_before_turn_ms: 5_000,
        ..AcpHostOptions::default()
    });
    h.host.set_sync(Some(Box::new(FakeSyncHook {
        state: sync_state.clone(),
    })));
    h.start();

    // Private Network Access preflight.
    let pre = h.request(
        "OPTIONS",
        "/acp/v1/info",
        &[
            ("Origin", "https://web.brulion.app"),
            ("Access-Control-Request-Method", "GET"),
            ("Access-Control-Request-Private-Network", "true"),
        ],
        b"",
    );
    assert_eq!(pre.status, 204);
    assert_eq!(
        pre.header("Access-Control-Allow-Origin"),
        "https://web.brulion.app"
    );
    assert_eq!(pre.header("Access-Control-Allow-Private-Network"), "true");

    let (token, _dev) = h.pair_device("Web");
    let info = h.json_req("GET", "/acp/v1/info", Some(&token), None);
    assert!(
        info.json()
            .value("sync")
            .to_object()
            .value("enabled")
            .to_bool()
    );

    // Pre-turn sync holds session/prompt until on_sync_done(ticket) fires; post-turn sync fires on completion.
    let stream = h.open_stream(&token, "fake", &[]);
    let mut p_params = Object::new();
    p_params.insert("sessionId", "s-sync");
    let mut prompt = Object::new();
    prompt.insert("jsonrpc", "2.0");
    prompt.insert("id", 1_i64);
    prompt.insert("method", "session/prompt");
    prompt.insert("params", p_params);
    assert_eq!(
        h.send_to_stream(&token, &stream, 0, vec![prompt]).status,
        200
    );
    assert_eq!(sync_state.borrow().before_calls, 1);
    assert!(
        !h.agent_log.borrow().written.contains_key(&stream),
        "prompt should wait for sync"
    );

    h.host.on_sync_done(555);
    assert_eq!(h.agent_log.borrow().written[&stream].len(), 1);

    let mut res = Object::new();
    res.insert("stopReason", "end_turn");
    let mut done_msg = Object::new();
    done_msg.insert("jsonrpc", "2.0");
    done_msg.insert("id", 1_i64);
    done_msg.insert("result", res);
    h.agent_send(&stream, &done_msg);
    assert_eq!(sync_state.borrow().after_calls, 1);
    assert_eq!(sync_state.borrow().changed_calls, 0);
}

#[test]
fn app_tools_tunnel_and_refusals() {
    let mut h = HostHarness::new(AcpHostOptions {
        app_tools: true,
        runtime_dir: "/run".to_owned(),
        tunnel_key: "test-tunnel".to_owned(),
        tools: true,
        tools_program: "/usr/bin/brulion-cli".to_owned(),
        ..AcpHostOptions::default()
    });
    h.start();
    assert!(!h.host.tunnel_socket().is_empty());

    let (token, _dev) = h.pair_device("AppDevice");
    let stream = h.open_stream(&token, "fake", &[APP_FEATURE]);

    // session/new with brulion/app _meta causes host to inject BRULION_APP_SOCKET + grant token into mcpServers.
    let mut app_meta = Object::new();
    app_meta.insert("handle", "h_rozmowa-1");
    app_meta.insert("control", true);
    app_meta.insert("chat", false);
    let mut meta = Object::new();
    meta.insert(APP_META_KEY, app_meta);
    let mut new_p = Object::new();
    new_p.insert("cwd", "/vault");
    new_p.insert("_meta", meta);
    let mut new_req = Object::new();
    new_req.insert("jsonrpc", "2.0");
    new_req.insert("id", 1_i64);
    new_req.insert("method", "session/new");
    new_req.insert("params", new_p);
    assert_eq!(
        h.send_to_stream(&token, &stream, 0, vec![new_req]).status,
        200
    );

    // Extract granted token from rewritten mcpServers env.
    let sent_new = h.agent_log.borrow().written[&stream][0].clone();
    let mcp_env = sent_new
        .value("params")
        .to_object()
        .value("mcpServers")
        .items()[0]
        .to_object()
        .value("env")
        .to_array();
    let grant_tok = mcp_env
        .iter()
        .find(|v| v.to_object().value("name").to_qstring() == "BRULION_APP_TOKEN")
        .map(|v| v.to_object().value("value").to_qstring())
        .expect("BRULION_APP_TOKEN injected");

    // Tunnel connection introduces its grant via `hello {token}`, then calls `quit` (refused)
    // and `state` (relayed to device as `_brulion/app`).
    h.host.tunnel_accept(1, 1000, 1000);
    let hello_line = format!(
        "{{\"id\":\"h0\",\"method\":\"hello\",\"params\":{{\"token\":\"{grant_tok}\"}}}}\n"
    );
    h.host.tunnel_receive(1, hello_line.as_bytes());
    let hello_acts = h.host.take_tunnel_actions();
    let hello_reply = hello_acts.iter().find_map(|a| match a {
        IpcServerAction::Write { bytes, .. } => Some(from_utf8(bytes)),
        _ => None,
    });
    assert!(
        hello_reply
            .as_deref()
            .is_some_and(|s| s.contains("\"id\":\"h0\"")
                && s.contains("\"ok\":true")
                && s.contains("\"granted\":true")),
        "hello must authenticate the grant: {hello_reply:?}"
    );

    let quit_line = "{\"id\":\"q1\",\"method\":\"quit\",\"params\":{}}\n";
    h.host.tunnel_receive(1, quit_line.as_bytes());
    let quit_acts = h.host.take_tunnel_actions();
    let quit_reply = quit_acts.iter().find_map(|a| match a {
        IpcServerAction::Write { bytes, .. } => Some(from_utf8(bytes)),
        _ => None,
    });
    assert!(
        quit_reply
            .as_deref()
            .is_some_and(|s| s.contains("\"ok\":false") && s.contains("refused")),
        "quit must be refused: {quit_reply:?}"
    );

    let state_line = "{\"id\":\"s1\",\"method\":\"state\",\"params\":{}}\n";
    h.host.tunnel_receive(1, state_line.as_bytes());

    // Device receives `_brulion/app` request over its stream.
    let recv = h.json_req(
        "GET",
        &format!("/acp/v1/streams/{stream}/receive?after=0&wait=0"),
        Some(&token),
        None,
    );
    let msgs = recv.json().value("messages").to_array();
    let tunnel_req = msgs
        .iter()
        .map(|v| v.to_object().value("message").to_object())
        .find(|m| m.value("method").to_qstring() == "_brulion/app")
        .expect("_brulion/app relayed to device");
    let rpc_id = tunnel_req.value("id").clone();
    assert_eq!(
        tunnel_req
            .value("params")
            .to_object()
            .value("method")
            .to_qstring(),
        "state"
    );

    // Device answers the `_brulion/app` call; tunnel writes ok response back to caller.
    let mut app_res = Object::new();
    app_res.insert("ok", true);
    let mut result_body = Object::new();
    result_body.insert("app", "Brulion");
    app_res.insert("result", result_body);
    let mut rpc_ans = Object::new();
    rpc_ans.insert("jsonrpc", "2.0");
    rpc_ans.insert("id", rpc_id);
    rpc_ans.insert("result", app_res);
    assert_eq!(
        h.send_to_stream(&token, &stream, 1, vec![rpc_ans]).status,
        200
    );
    let tunnel_out = h.host.take_tunnel_actions();
    assert!(tunnel_out.iter().any(|a| match a {
        IpcServerAction::Write { bytes, .. } => {
            let s = from_utf8(bytes);
            s.contains("\"id\":\"s1\"") && s.contains("\"ok\":true") && s.contains("Brulion")
        }
        _ => false,
    }));
}

#[test]
fn devices_relay_own_app_token_and_companion_commands() {
    let mut h = HostHarness::new(AcpHostOptions {
        own_token: "own-secret-token".to_owned(),
        ..AcpHostOptions::default()
    });
    h.start();

    let (tok_a, id_a) = h.pair_device("Laptop");
    let (tok_b, id_b) = h.pair_device("Telefon");

    // Companion commands: acp_pair, acp_clients, acp_grant, acp_revoke (--scope).
    let clock_h: ClockHandle = h.clock.clone();
    let paired_cmd = acp_pair("/state/acp-remote.json", h.fs.clone(), &clock_h, false);
    assert!(paired_cmd.ok);
    let clients = acp_clients("/state/acp-remote.json", h.fs.clone(), &clock_h);
    assert!(clients.ok);
    assert_eq!(clients.value.value("devices").items().len(), 2);

    // Restrict Device B to `see` only.
    assert!(acp_grant("/state/acp-remote.json", &id_b, "see", h.fs.clone()).ok);
    let bad_grant = acp_grant("/state/acp-remote.json", &id_b, "bogus", h.fs.clone());
    assert!(!bad_grant.ok);

    // Own app token accesses GET /acp/v1/devices and GET /acp/v1/info, but not streams or own chats.
    assert_eq!(
        h.json_req("GET", "/acp/v1/devices", Some("own-secret-token"), None)
            .status,
        200
    );
    assert_eq!(
        h.json_req("GET", "/acp/v1/info", Some("own-secret-token"), None)
            .status,
        200
    );
    let mut own_stream = Object::new();
    own_stream.insert("agent", "fake");
    let own_refused = h.json_req(
        "POST",
        "/acp/v1/streams",
        Some("own-secret-token"),
        Some(&own_stream),
    );
    assert_eq!(own_refused.status, 403);
    assert_eq!(
        own_refused
            .json()
            .value("error")
            .to_object()
            .value("code")
            .to_qstring(),
        "own_app"
    );
    assert_eq!(
        h.json_req(
            "GET",
            "/acp/v1/chats?since=-1",
            Some("own-secret-token"),
            None
        )
        .status,
        403
    );

    // Device A publishes its live chats snapshot and allows paired devices to see/steer/start.
    let mut chat_item = Object::new();
    chat_item.insert("path", "AI/Test.md");
    chat_item.insert("name", "Test żółw");
    chat_item.insert("state", "running");
    let mut allow = Object::new();
    allow.insert(
        "*",
        Value::Array(vec![
            Value::from("see"),
            Value::from("steer"),
            Value::from("start"),
        ]),
    );
    let mut pub_body = Object::new();
    pub_body.insert("revision", 1_i64);
    pub_body.insert("chats", Value::Array(vec![Value::Object(chat_item)]));
    pub_body.insert("allow", allow);
    assert_eq!(
        h.json_req(
            "POST",
            "/acp/v1/devices/publish",
            Some(&tok_a),
            Some(&pub_body)
        )
        .status,
        200
    );

    // Device B (with `see`) lists devices and reads Device A's chats, but cannot steer (403).
    let devs = h.json_req("GET", "/acp/v1/devices", Some(&tok_b), None);
    assert_eq!(devs.status, 200);
    assert!(
        devs.json()
            .value("devices")
            .items()
            .iter()
            .any(|v| v.to_object().value("id").to_qstring() == id_a)
    );
    let chats = h.json_req(
        "GET",
        &format!("/acp/v1/chats?device={id_a}&since=-1&wait=0"),
        Some(&tok_b),
        None,
    );
    assert_eq!(chats.status, 200);
    assert_eq!(chats.json().value("chats").items().len(), 1);

    let mut stop_body = Object::new();
    stop_body.insert("device", id_a.as_str());
    stop_body.insert("path", "AI/Test.md");
    assert_eq!(
        h.json_req("POST", "/acp/v1/chats/stop", Some(&tok_b), Some(&stop_body))
            .status,
        403
    );

    // Grant `see,steer` to Device B -> relay reaches Device A's inbox and Device A completes it!
    assert!(acp_grant("/state/acp-remote.json", &id_b, "see,steer", h.fs.clone()).ok);
    let auth_b = format!("Bearer {tok_b}");
    let stop_bytes = to_json(&Value::Object(stop_body), JsonFormat::Compact).into_bytes();
    let relay_conn = h.open_request(
        "POST",
        "/acp/v1/chats/stop",
        &[
            ("Authorization", &auth_b),
            ("Content-Type", "application/json"),
        ],
        &stop_bytes,
    );
    let inbox = h.json_req("GET", "/acp/v1/devices/inbox?wait=0", Some(&tok_a), None);
    assert_eq!(inbox.status, 200);
    let items = inbox.json().value("requests").to_array();
    assert_eq!(items.len(), 1);
    let cmd_id = items[0].to_object().value("id").to_qstring();

    let mut done_res = Object::new();
    done_res.insert("path", "AI/Test.md");
    done_res.insert("stopped", true);
    let mut done_body = Object::new();
    done_body.insert("id", cmd_id.as_str());
    done_body.insert("ok", true);
    done_body.insert("result", done_res);
    assert_eq!(
        h.json_req(
            "POST",
            "/acp/v1/devices/done",
            Some(&tok_a),
            Some(&done_body)
        )
        .status,
        200
    );

    let relay_resp = h.take_response(relay_conn).expect("relay answered");
    assert_eq!(relay_resp.status, 200);
    assert!(relay_resp.json().value("stopped").to_bool());

    // GET /acp/v1/chats/page?device=<id>&path=<p> relays through Device A's inbox and delivers
    // transcripts > 16 KiB back to Device B!
    let page_relay_conn = h.open_request(
        "GET",
        &format!("/acp/v1/chats/page?device={id_a}&path=AI/Test.md"),
        &[("Authorization", &auth_b)],
        b"",
    );
    let page_inbox = h.json_req("GET", "/acp/v1/devices/inbox?wait=0", Some(&tok_a), None);
    assert_eq!(page_inbox.status, 200);
    let page_items = page_inbox.json().value("requests").to_array();
    assert_eq!(page_items.len(), 1);
    assert_eq!(
        page_items[0].to_object().value("endpoint").to_qstring(),
        "chats/page"
    );
    let page_cmd_id = page_items[0].to_object().value("id").to_qstring();
    let long_transcript = format!("### User\n{}\n", "Zażółć gęślą jaźń ".repeat(1500));
    let mut page_done_res = Object::new();
    page_done_res.insert("path", "AI/Test.md");
    page_done_res.insert("text", long_transcript.as_str());
    let mut page_done_body = Object::new();
    page_done_body.insert("id", page_cmd_id.as_str());
    page_done_body.insert("ok", true);
    page_done_body.insert("result", page_done_res);
    assert_eq!(
        h.json_req(
            "POST",
            "/acp/v1/devices/done",
            Some(&tok_a),
            Some(&page_done_body)
        )
        .status,
        200
    );
    let page_relay_resp = h
        .take_response(page_relay_conn)
        .expect("page relay answered");
    assert_eq!(page_relay_resp.status, 200);
    assert_eq!(
        page_relay_resp.json().value("text").to_qstring(),
        long_transcript
    );

    // Revoke single scope `steer`.
    assert!(
        acp_revoke(
            "/state/acp-remote.json",
            &id_b,
            false,
            "steer",
            h.fs.clone()
        )
        .ok
    );
    let mut store = HostStateStore::new("/state/acp-remote.json", h.fs.clone());
    store.load().expect("load state");
    let b_dev = store
        .state()
        .devices
        .iter()
        .find(|d| d.id == id_b)
        .expect("dev b");
    assert_eq!(b_dev.scopes, Scopes::of(Scope::See));
}

#[test]
fn app_chats_relay_to_desktop_app() {
    let mut h = HostHarness::new(AcpHostOptions {
        app_socket: "desktop-app-sock".to_owned(),
        app_token: "app-chat-tok".to_owned(),
        ..AcpHostOptions::default()
    });
    h.start();
    // Simulate desktop IPC connection established and hello handshake completed.
    let _ = h.host.take_app_actions();
    h.host.app_connected(1000, 1000);
    let hello_acts = h.host.take_app_actions();
    let hello_line = hello_acts
        .iter()
        .find_map(|a| match a {
            ClientAction::Write(b) => Some(from_utf8(b)),
            _ => None,
        })
        .expect("app hello write");
    let hello_obj = parse(hello_line.as_bytes())
        .expect("valid hello json")
        .to_object();
    assert_eq!(hello_obj.value("method").to_qstring(), "hello");
    let hello_id = hello_obj.value("id").to_int();
    let hello_reply = format!(
        "{{\"id\":{hello_id},\"ok\":true,\"result\":{{\"protocol\":1,\"version\":\"0-test\"}}}}\n"
    );
    h.host.app_received(hello_reply.as_bytes());
    assert!(h.host.app_linked());

    let (token, _id) = h.pair_device("Telefon");
    h.mem
        .borrow_mut()
        .insert_file("/vault/AI/Rozmowa.md", "- 🧑 Cześć\n".as_bytes());

    // GET /acp/v1/chats/page reads note directly from vault.
    let page = h.json_req(
        "GET",
        "/acp/v1/chats/page?path=AI/Rozmowa.md",
        Some(&token),
        None,
    );
    assert_eq!(page.status, 200);
    assert!(page.json().value("text").to_qstring().contains("Cześć"));

    // GET /acp/v1/chats relays `chatLive` over AsyncControlClient and answers once app replies.
    let auth = format!("Bearer {token}");
    let conn = h.open_request(
        "GET",
        "/acp/v1/chats?since=-1&wait=5",
        &[("Authorization", &auth)],
        b"",
    );
    let app_acts = h.host.take_app_actions();
    let req_line = app_acts
        .iter()
        .find_map(|a| match a {
            ClientAction::Write(b) => Some(from_utf8(b)),
            _ => None,
        })
        .expect("app IPC write");
    let req_obj = parse(req_line.as_bytes()).expect("valid json").to_object();
    assert_eq!(req_obj.value("method").to_qstring(), "chatLive");
    let ipc_id = req_obj.value("id").to_int();

    let app_reply =
        format!("{{\"id\":{ipc_id},\"ok\":true,\"result\":{{\"revision\":7,\"chats\":[]}}}}\n");
    h.host.app_received(app_reply.as_bytes());
    let resp = h.take_response(conn).expect("chats answered");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.json().value("revision").to_int(), 7);

    // GET /acp/v1/chats/page falls back to IPC `chatRead` when the file is not in `AI/` on disk
    // (e.g. threads persisted in `.brulion/chats/*.json` or live in-memory ACP sessions).
    let page_conn = h.open_request(
        "GET",
        "/acp/v1/chats/page?path=AI/thread_42.md",
        &[("Authorization", &auth)],
        b"",
    );
    let page_acts = h.host.take_app_actions();
    let page_line = page_acts
        .iter()
        .find_map(|a| match a {
            ClientAction::Write(b) => Some(from_utf8(b)),
            _ => None,
        })
        .expect("app IPC chatRead write");
    let page_req = parse(page_line.as_bytes()).expect("valid json").to_object();
    assert_eq!(page_req.value("method").to_qstring(), "chatRead");
    assert_eq!(
        page_req
            .value("params")
            .to_object()
            .value("path")
            .to_qstring(),
        "AI/thread_42.md"
    );
    let page_ipc_id = page_req.value("id").to_int();
    let page_reply = format!(
        "{{\"id\":{page_ipc_id},\"ok\":true,\"result\":{{\"path\":\"AI/thread_42.md\",\"text\":\"- 🧑 Zażółć gęślą\\n- 🤖 Gotowe\\n\"}}}}\n"
    );
    h.host.app_received(page_reply.as_bytes());
    let page_resp = h.take_response(page_conn).expect("page answered via IPC");
    assert_eq!(page_resp.status, 200);
    assert!(
        page_resp
            .json()
            .value("text")
            .to_qstring()
            .contains("Zażółć gęślą")
    );

    // POST /acp/v1/chats/rename forwards to IPC `chatRename` and returns { path, title }.
    let ren_conn = h.open_request(
        "POST",
        "/acp/v1/chats/rename",
        &[
            ("Authorization", &auth),
            ("Content-Type", "application/json"),
        ],
        r#"{"path":"AI/thread_42.md","title":"Nowa nazwa żółwia"}"#.as_bytes(),
    );
    let ren_acts = h.host.take_app_actions();
    let ren_line = ren_acts
        .iter()
        .find_map(|a| match a {
            ClientAction::Write(b) => Some(from_utf8(b)),
            _ => None,
        })
        .expect("app IPC chatRename write");
    let ren_req = parse(ren_line.as_bytes()).expect("valid json").to_object();
    assert_eq!(ren_req.value("method").to_qstring(), "chatRename");
    let ren_ipc_id = ren_req.value("id").to_int();
    let ren_reply = format!(
        "{{\"id\":{ren_ipc_id},\"ok\":true,\"result\":{{\"path\":\"AI/thread_42.md\",\"title\":\"Nowa nazwa żółwia\"}}}}\n"
    );
    h.host.app_received(ren_reply.as_bytes());
    let ren_resp = h.take_response(ren_conn).expect("rename answered via IPC");
    assert_eq!(ren_resp.status, 200);
    assert_eq!(
        ren_resp.json().value("title").to_qstring(),
        "Nowa nazwa żółwia"
    );

    // POST /acp/v1/chats/delete forwards to IPC `chatDelete` and returns { path, deleted }.
    let del_conn = h.open_request(
        "POST",
        "/acp/v1/chats/delete",
        &[
            ("Authorization", &auth),
            ("Content-Type", "application/json"),
        ],
        br#"{"path":"AI/thread_42.md"}"#,
    );
    let del_acts = h.host.take_app_actions();
    let del_line = del_acts
        .iter()
        .find_map(|a| match a {
            ClientAction::Write(b) => Some(from_utf8(b)),
            _ => None,
        })
        .expect("app IPC chatDelete write");
    let del_req = parse(del_line.as_bytes()).expect("valid json").to_object();
    assert_eq!(del_req.value("method").to_qstring(), "chatDelete");
    let del_ipc_id = del_req.value("id").to_int();
    let del_reply = format!(
        "{{\"id\":{del_ipc_id},\"ok\":true,\"result\":{{\"path\":\"AI/thread_42.md\",\"deleted\":true}}}}\n"
    );
    h.host.app_received(del_reply.as_bytes());
    let del_resp = h.take_response(del_conn).expect("delete answered via IPC");
    assert_eq!(del_resp.status, 200);
    assert!(del_resp.json().value("deleted").to_bool());

    // POST /acp/v1/chats/start works without `project` (Notes conversation on desktop).
    let start_conn = h.open_request(
        "POST",
        "/acp/v1/chats/start",
        &[
            ("Authorization", &auth),
            ("Content-Type", "application/json"),
        ],
        br#"{"text":"Podsumuj notatki z dzisiaj"}"#,
    );
    let start_acts = h.host.take_app_actions();
    let start_line = start_acts
        .iter()
        .find_map(|a| match a {
            ClientAction::Write(b) => Some(from_utf8(b)),
            _ => None,
        })
        .expect("app IPC chatStart write");
    let start_req = parse(start_line.as_bytes())
        .expect("valid json")
        .to_object();
    assert_eq!(start_req.value("method").to_qstring(), "chatStart");
    assert_eq!(
        start_req
            .value("params")
            .to_object()
            .value("text")
            .to_qstring(),
        "Podsumuj notatki z dzisiaj"
    );
    assert!(
        start_req
            .value("params")
            .to_object()
            .value("project")
            .is_undefined()
    );
    let start_ipc_id = start_req.value("id").to_int();
    let start_reply = format!(
        "{{\"id\":{start_ipc_id},\"ok\":true,\"result\":{{\"path\":\"AI/thread--notes_1.md\"}}}}\n"
    );
    h.host.app_received(start_reply.as_bytes());
    let start_resp = h.take_response(start_conn).expect("start answered via IPC");
    assert_eq!(start_resp.status, 200);
    assert_eq!(
        start_resp.json().value("path").to_qstring(),
        "AI/thread--notes_1.md"
    );
}

/// A host whose desktop app is linked (the `hello` of its IPC answered).
fn host_with_linked_app() -> HostHarness {
    let mut h = HostHarness::new(AcpHostOptions {
        app_socket: "desktop-app-sock".to_owned(),
        app_token: "app-chat-tok".to_owned(),
        ..AcpHostOptions::default()
    });
    h.start();
    let _ = h.host.take_app_actions();
    h.host.app_connected(1000, 1000);
    let hello = next_app_request(&mut h).expect("app hello write");
    assert_eq!(hello.value("method").to_qstring(), "hello");
    let hello_reply = format!(
        "{{\"id\":{},\"ok\":true,\"result\":{{\"protocol\":1,\"version\":\"0-test\"}}}}\n",
        hello.value("id").to_int()
    );
    h.host.app_received(hello_reply.as_bytes());
    assert!(h.host.app_linked());
    h
}

/// What the host asked of the app since the last look (`None`: nothing).
fn next_app_request(h: &mut HostHarness) -> Option<Object> {
    let line = h.host.take_app_actions().iter().find_map(|a| match a {
        ClientAction::Write(b) => Some(from_utf8(b)),
        _ => None,
    })?;
    Some(parse(line.as_bytes()).expect("valid json").to_object())
}

/// A picture's bytes of `len` in all: the format's signature, then filler.
fn picture_bytes(signature: &[u8], len: usize) -> Vec<u8> {
    let mut data = signature.to_vec();
    data.resize(len.max(signature.len()), b'x');
    data
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0";
const GIF: &[u8] = b"GIF89a";
const WEBP: &[u8] = b"RIFF\x24\0\0\0WEBPVP8 ";

fn picture_json(name: &str, bytes: &[u8]) -> Value {
    let mut o = Object::new();
    o.insert("name", name);
    o.insert("data", base64::encode(bytes).as_str());
    Value::Object(o)
}

fn send_body(text: &str, pictures: Vec<Value>) -> Object {
    let mut body = Object::new();
    body.insert("path", "AI/thread--t1.md");
    body.insert("text", text);
    body.insert("pictures", Value::Array(pictures));
    body
}

#[test]
fn chats_send_takes_pictures_of_four_formats() {
    let mut h = host_with_linked_app();
    let (token, _id) = h.pair_device("Telefon");
    let auth = format!("Bearer {token}");
    let post = |h: &mut HostHarness, body: &Object| {
        let bytes = to_json(&Value::Object(body.clone()), JsonFormat::Compact).into_bytes();
        h.open_request(
            "POST",
            "/acp/v1/chats/send",
            &[
                ("Authorization", &auth),
                ("Content-Type", "application/json"),
            ],
            &bytes,
        )
    };

    // A message with a picture of each format goes to the app as it came.
    let sent = [
        ("Paragon żabki.jpg", JPEG),
        ("EKRAN.PNG", PNG),
        ("kot.gif", GIF),
        ("zrzut.webp", WEBP),
    ];
    let body = send_body(
        "Co tu widać?",
        sent.iter().map(|(n, b)| picture_json(n, b)).collect(),
    );
    let conn = post(&mut h, &body);
    let req = next_app_request(&mut h).expect("chatSend goes to the app");
    assert_eq!(req.value("method").to_qstring(), "chatSend");
    let params = req.value("params").to_object();
    assert_eq!(params.value("path").to_qstring(), "AI/thread--t1.md");
    assert_eq!(params.value("text").to_qstring(), "Co tu widać?");
    let pictures = params.value("pictures").items();
    assert_eq!(pictures.len(), sent.len());
    for (got, (name, bytes)) in pictures.iter().zip(sent) {
        let got = got.to_object();
        assert_eq!(got.value("name").to_qstring(), name);
        assert_eq!(
            base64::decode_strict(got.value("data").to_qstring().as_bytes()).as_deref(),
            Some(bytes)
        );
    }
    let reply = format!(
        "{{\"id\":{},\"ok\":true,\"result\":{{\"path\":\"AI/thread--t1.md\"}}}}\n",
        req.value("id").to_int()
    );
    h.host.app_received(reply.as_bytes());
    let resp = h.take_response(conn).expect("send answered");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.json().value("path").to_qstring(), "AI/thread--t1.md");

    // A picture alone is a message; one called after another format is named after its bytes.
    let conn = post(
        &mut h,
        &send_body("", vec![picture_json("zrzut ekranu.png", JPEG)]),
    );
    let req = next_app_request(&mut h).expect("a picture alone goes to the app");
    let params = req.value("params").to_object();
    assert_eq!(params.value("text").to_qstring(), "");
    assert_eq!(
        params.value("pictures").items()[0]
            .to_object()
            .value("name")
            .to_qstring(),
        "zrzut ekranu.jpg"
    );
    let reply = format!(
        "{{\"id\":{},\"ok\":true,\"result\":{{}}}}\n",
        req.value("id").to_int()
    );
    h.host.app_received(reply.as_bytes());
    assert_eq!(h.take_response(conn).expect("answered").status, 200);

    // What the app says of the pictures (it could not keep them) is a refusal of them.
    let conn = post(&mut h, &send_body("", vec![picture_json("a.png", PNG)]));
    let req = next_app_request(&mut h).expect("goes to the app");
    let reply = format!(
        "{{\"id\":{},\"ok\":false,\"error\":{{\"code\":\"bad_pictures\",\"message\":\"The picture could not be kept\"}}}}\n",
        req.value("id").to_int()
    );
    h.host.app_received(reply.as_bytes());
    let resp = h.take_response(conn).expect("answered");
    assert_eq!(resp.status, 400);
    assert_eq!(resp.error_code(), "bad_pictures");
}

/// The app answers `request` with `answer` (the rest of the line after its id).
fn app_answers(h: &mut HostHarness, request: &Object, answer: &str) {
    let line = format!("{{\"id\":{},{answer}}}\n", request.value("id").to_int());
    h.host.app_received(line.as_bytes());
}

fn json_object(text: &str) -> Object {
    parse(text.as_bytes()).expect("valid json").to_object()
}

fn post_open(h: &mut HostHarness, token: &str, target: &str, body: &str) -> ConnId {
    h.open_request(
        "POST",
        target,
        &[
            ("Authorization", &format!("Bearer {token}")),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    )
}

const SENT: [(&str, &str, &str); 2] = [
    (
        "/acp/v1/chats/send",
        "chatSend",
        r#"{"path":"AI/thread--t1.md","text":"Kup żółty ser","id":"wiadomosc-1"}"#,
    ),
    (
        "/acp/v1/chats/start",
        "chatStart",
        r#"{"text":"Kup żółty ser","id":"wiadomosc-1"}"#,
    ),
];

#[test]
fn a_messages_id_goes_to_the_app_with_the_device_it_is_of() {
    let mut h = host_with_linked_app();
    let (token, device) = h.pair_device("Telefon");
    for (target, method, body) in SENT {
        let conn = post_open(&mut h, &token, target, body);
        let request = next_app_request(&mut h).expect("goes to the app");
        assert_eq!(request.value("method").to_qstring(), method);
        let params = request.value("params").to_object();
        assert_eq!(params.value("id").to_qstring(), "wiadomosc-1");
        assert_eq!(params.value("from").to_qstring(), device);
        app_answers(
            &mut h,
            &request,
            r#""ok":true,"result":{"path":"AI/thread--t1.md"}"#,
        );
        assert_eq!(h.take_response(conn).expect("answered").status, 200);

        // The device cannot say it is another one, and what is no id does not reach the app.
        let conn = post_open(
            &mut h,
            &token,
            target,
            &body.replace("\"id\"", "\"from\":\"dev_obcy\",\"id\""),
        );
        let request = next_app_request(&mut h).expect("goes to the app");
        let params = request.value("params").to_object();
        assert_eq!(params.value("from").to_qstring(), device);
        app_answers(&mut h, &request, r#""ok":true,"result":{"path":"AI/a.md"}"#);
        let _ = h.take_response(conn);
        for bad in ["\"za krótki\"", "\"../../etc/passwd\"", "7"] {
            let conn = post_open(
                &mut h,
                &token,
                target,
                &body.replace("\"wiadomosc-1\"", bad),
            );
            let resp = h.take_response(conn).expect("answered at once");
            assert_eq!(
                (resp.status, resp.error_code().as_str()),
                (400, "bad_request"),
                "{bad}"
            );
            assert!(next_app_request(&mut h).is_none());
        }
    }
}

#[test]
fn an_app_that_knows_no_ids_gets_the_message_without_one() {
    let mut h = host_with_linked_app();
    let (token, _) = h.pair_device("Telefon");
    for (target, method, body) in SENT {
        for param in ["id", "from"] {
            let conn = post_open(&mut h, &token, target, body);
            let request = next_app_request(&mut h).expect("goes to the app");
            app_answers(
                &mut h,
                &request,
                &format!(
                    r#""ok":false,"error":{{"code":"bad_params","message":"{method} takes no parameter {param}","details":{{"param":"{param}"}}}}"#
                ),
            );
            assert!(h.take_response(conn).is_none(), "not refused to the device");
            let again = next_app_request(&mut h).expect("asked again");
            assert_eq!(again.value("method").to_qstring(), method);
            let params = again.value("params").to_object();
            assert_eq!(params.value("text").to_qstring(), "Kup żółty ser");
            assert!(!params.contains_key("id") && !params.contains_key("from"));
            app_answers(
                &mut h,
                &again,
                r#""ok":true,"result":{"path":"AI/thread--t1.md"}"#,
            );
            assert_eq!(h.take_response(conn).expect("answered").status, 200);
        }
        // Refused for anything else, it is refused.
        let conn = post_open(&mut h, &token, target, body);
        let request = next_app_request(&mut h).expect("goes to the app");
        app_answers(
            &mut h,
            &request,
            r#""ok":false,"error":{"code":"bad_params","message":"text is a string","details":{"param":"text"}}"#,
        );
        assert_eq!(h.take_response(conn).expect("answered").status, 400);
        assert!(next_app_request(&mut h).is_none());
    }
}

/// A host with one project, `kod`, and its git.
fn host_with_a_project() -> (HostHarness, Rc<RefCell<FakeGitState>>) {
    let git = Rc::new(RefCell::new(FakeGitState::default()));
    let mut h = HostHarness::new(AcpHostOptions {
        projects_file: "/state/code-projects.json".to_owned(),
        ..AcpHostOptions::default()
    });
    h.mem.borrow_mut().insert_dir("/projects/kod");
    h.mem.borrow_mut().insert_file(
        "/state/code-projects.json",
        r#"[{"id":"kod","name":"Kod żółwia","path":"/projects/kod"}]"#
            .as_bytes()
            .to_vec(),
    );
    h.host.set_git(Box::new(FakeGitBackend::new(git.clone())));
    h.start();
    (h, git)
}

const WORKTREES: &str = "/acp/v1/projects/kod/worktrees";

#[test]
fn a_worktree_asked_for_again_under_its_id_is_made_once() {
    let (mut h, git) = host_with_a_project();
    let (token, _) = h.pair_device("Telefon");
    let (other, _) = h.pair_device("Tablet");
    let made = || git.borrow().worktrees.len();
    let ask = |h: &mut HostHarness, token: &str, id: &str, base: &str| {
        let body = json_object(&format!(r#"{{"title":"Dodaj rabat — żółć"{id}{base}}}"#));
        let resp = h.json_req("POST", WORKTREES, Some(token), Some(&body));
        assert_eq!(resp.status, 201, "{}", from_utf8(&resp.body));
        let folder = resp.json().value("folder").to_qstring();
        assert!(!resp.json().value("branch").to_qstring().is_empty());
        folder
    };
    const ID: &str = r#","id":"start-0001""#;
    let first = ask(&mut h, &token, ID, "");
    h.mem.borrow_mut().insert_dir(&first);
    assert_eq!(ask(&mut h, &token, ID, ""), first);
    assert_eq!(made(), 1);

    // Another device's, one from another branch, and one with no id: each its own.
    assert_ne!(ask(&mut h, &other, ID, ""), first);
    assert_ne!(ask(&mut h, &token, ID, r#","base":"dev""#), first);
    assert_ne!(ask(&mut h, &token, "", ""), first);
    assert_eq!(made(), 4);

    // One whose folder is not there any more is made again, on a branch of its own: git keeps
    // that of the removed one.
    const REMOVED: &str = r#","id":"start-0002""#;
    let removed = ask(&mut h, &token, REMOVED, "");
    let name = removed.rsplit('/').next().unwrap();
    git.borrow_mut()
        .left_branches
        .push(format!("brulion/{name}"));
    let again = ask(&mut h, &token, REMOVED, "");
    assert_ne!(again, removed);
    assert_eq!(made(), 6);

    // One removed with its branch, whose folder another device got since, is not that device's.
    git.borrow_mut().left_branches.clear();
    const LOST: &str = r#","id":"start-0003""#;
    let lost = ask(&mut h, &token, LOST, "");
    assert_eq!(ask(&mut h, &other, LOST, ""), lost);
    h.mem.borrow_mut().insert_dir(&lost);
    assert_eq!(ask(&mut h, &other, LOST, ""), lost);
    assert_ne!(ask(&mut h, &token, LOST, ""), lost);
    assert_eq!(made(), 9);

    let bad = json_object(r#"{"title":"Rabat","id":"zły id"}"#);
    let resp = h.json_req("POST", WORKTREES, Some(&token), Some(&bad));
    assert_eq!(
        (resp.status, resp.error_code().as_str()),
        (400, "bad_request")
    );
    assert_eq!(made(), 9);
}

#[test]
fn a_worktree_asked_for_again_while_it_is_made_waits_for_it() {
    let (mut h, git) = host_with_a_project();
    let (token, _) = h.pair_device("Telefon");
    const BODY: &str = r#"{"title":"Rabat","id":"start-0001"}"#;
    for (ticket, ok, status) in [(71, false, 409), (72, true, 201)] {
        let before = git.borrow().worktrees.len();
        git.borrow_mut().pending_worktree_ticket = Some(ticket);
        let first = post_open(&mut h, &token, WORKTREES, BODY);
        let second = post_open(&mut h, &token, WORKTREES, BODY);
        assert!(h.take_response(second).is_none());
        assert_eq!(git.borrow().worktrees.len(), before + 1);
        h.host.complete_git_outcome(
            ticket,
            GitOutcome {
                ok,
                message: "żółw".to_owned(),
                value: String::new(),
                url: String::new(),
            },
        );
        for conn in [first, second] {
            assert_eq!(h.take_response(conn).expect("answered").status, status);
        }
    }
}

#[test]
fn chats_send_refuses_what_is_no_picture() {
    let mut h = host_with_linked_app();
    let (token, _id) = h.pair_device("Telefon");
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
    let page = b"<!DOCTYPE html><html><script>alert(1)</script></html>";
    let nine: Vec<Value> = (0..9)
        .map(|i| picture_json(&format!("a{i}.png"), PNG))
        .collect();
    let largest = brulion_acp::MAX_REMOTE_PICTURE_BYTES;
    let mut no_base64 = Object::new();
    no_base64.insert("name", "a.png");
    no_base64.insert("data", "!!!*");
    let refused: Vec<(&str, Vec<Value>)> = vec![
        ("a drawing", vec![picture_json("a.svg", svg)]),
        (
            "a drawing called a picture",
            vec![picture_json("a.png", svg)],
        ),
        ("a page called a picture", vec![picture_json("a.jpg", page)]),
        ("text", vec![picture_json("a.gif", "zażółć".as_bytes())]),
        (
            "a bitmap",
            vec![picture_json("a.bmp", b"BM\x46\0\0\0\0\0\0\0")],
        ),
        ("a script", vec![picture_json("skrypt.sh", PNG)]),
        ("no name", vec![picture_json("", PNG)]),
        ("no base64", vec![Value::Object(no_base64)]),
        ("no object", vec![Value::from("a.png")]),
        ("too many", nine),
        (
            "one too large",
            vec![picture_json("a.png", &picture_bytes(PNG, largest + 1))],
        ),
        (
            "too large in all",
            vec![
                picture_json("a.png", &picture_bytes(PNG, largest)),
                picture_json("b.png", &picture_bytes(PNG, largest)),
                picture_json("c.png", PNG),
            ],
        ),
    ];
    for (what, pictures) in refused {
        let resp = h.json_req(
            "POST",
            "/acp/v1/chats/send",
            Some(&token),
            Some(&send_body("Co tu widać?", pictures)),
        );
        assert_eq!(resp.status, 400, "{what}");
        assert_eq!(resp.error_code(), "bad_pictures", "{what}");
        assert!(
            next_app_request(&mut h).is_none(),
            "{what}: the app hears nothing"
        );
    }

    // `pictures` that is no list; neither text nor a picture.
    let mut body = send_body("Co tu widać?", Vec::new());
    body.insert("pictures", "a.png");
    let resp = h.json_req("POST", "/acp/v1/chats/send", Some(&token), Some(&body));
    assert_eq!(
        (resp.status, resp.error_code().as_str()),
        (400, "bad_pictures")
    );
    let resp = h.json_req(
        "POST",
        "/acp/v1/chats/send",
        Some(&token),
        Some(&send_body("  ", Vec::new())),
    );
    assert_eq!(
        (resp.status, resp.error_code().as_str()),
        (400, "bad_request")
    );

    // More than a message's pictures may weigh at all: refused before it is read.
    let resp = h.json_req(
        "POST",
        "/acp/v1/chats/send",
        Some(&token),
        Some(&send_body(
            "",
            (0..3)
                .map(|i| picture_json(&format!("a{i}.png"), &picture_bytes(PNG, largest)))
                .collect(),
        )),
    );
    assert_eq!(resp.status, 413);
    assert!(next_app_request(&mut h).is_none());

    // The first message of a conversation: the same pictures, the same refusals.
    let mut start = Object::new();
    start.insert("text", "Jak na zdjęciu");
    start.insert("pictures", Value::Array(vec![picture_json("a.png", svg)]));
    let resp = h.json_req("POST", "/acp/v1/chats/start", Some(&token), Some(&start));
    assert_eq!(
        (resp.status, resp.error_code().as_str()),
        (400, "bad_pictures")
    );
    assert!(next_app_request(&mut h).is_none());
}

#[test]
fn a_device_that_publishes_takes_no_pictures() {
    let mut h = HostHarness::new(AcpHostOptions::default());
    h.start();
    let (tok_a, id_a) = h.pair_device("Telefon");
    let (tok_b, _id_b) = h.pair_device("Laptop");
    let mut allow = Object::new();
    allow.insert(
        "*",
        Value::Array(vec![Value::from("see"), Value::from("steer")]),
    );
    let mut published = Object::new();
    published.insert("revision", 1_i64);
    published.insert("chats", Value::Array(Vec::new()));
    published.insert("allow", allow);
    let resp = h.json_req(
        "POST",
        "/acp/v1/devices/publish",
        Some(&tok_a),
        Some(&published),
    );
    assert_eq!(resp.status, 200);

    // Its inbox takes a request of a few kilobytes: a picture is refused, and says so.
    for endpoint in ["chats/send", "chats/start"] {
        let mut body = send_body("Co tu widać?", vec![picture_json("a.png", PNG)]);
        body.insert("device", id_a.as_str());
        let resp = h.json_req(
            "POST",
            &format!("/acp/v1/{endpoint}"),
            Some(&tok_b),
            Some(&body),
        );
        assert_eq!(resp.status, 400, "{endpoint}");
        assert_eq!(resp.error_code(), "bad_pictures", "{endpoint}");
    }
    let inbox = h.json_req("GET", "/acp/v1/devices/inbox", Some(&tok_a), None);
    assert_eq!(inbox.status, 200);
    assert!(inbox.json().value("requests").items().is_empty());

    // The text alone goes to its inbox as before.
    let mut body = send_body("Co tu widać?", Vec::new());
    body.insert("device", id_a.as_str());
    let auth = format!("Bearer {tok_b}");
    let bytes = to_json(&Value::Object(body), JsonFormat::Compact).into_bytes();
    let _waiting = h.open_request(
        "POST",
        "/acp/v1/chats/send",
        &[
            ("Authorization", &auth),
            ("Content-Type", "application/json"),
        ],
        &bytes,
    );
    let inbox = h.json_req("GET", "/acp/v1/devices/inbox", Some(&tok_a), None);
    let inbox = inbox.json();
    let requests = inbox.value("requests").items();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].to_object().value("endpoint").to_qstring(),
        "chats/send"
    );

    // Its pictures come with the notebook's sync, as its pages do.
    let resp = h.json_req(
        "GET",
        &format!("/acp/v1/chats/picture?device={id_a}&name=assets/chat-0123456789abcdef-a.png"),
        Some(&tok_b),
        None,
    );
    assert_eq!(resp.status, 404);
}

#[test]
fn chats_picture_gives_only_pictures_sent_to_conversations() {
    let mut h = host_with_linked_app();
    let (token, id) = h.pair_device("Telefon");
    let jpeg = picture_bytes(JPEG, 2048);
    {
        let mut mem = h.mem.borrow_mut();
        mem.insert_dir("/vault/assets");
        mem.insert_dir("/vault/Załączniki");
        mem.insert_file(
            "/vault/assets/chat-0123456789abcdef-Paragon żabki.jpg",
            jpeg.clone(),
        );
        mem.insert_file("/vault/Załączniki/chat-fedcba9876543210-kot.gif", GIF);
        mem.insert_file("/vault/assets/photo.png", PNG);
        mem.insert_file("/vault/assets/chat-photo.png", PNG);
        // (Called as a conversation's picture, but none by its bytes.)
        mem.insert_file(
            "/vault/assets/chat-0123456789abcdef-strona.png",
            b"<!DOCTYPE html><script>alert(1)</script>",
        );
        mem.insert_file(
            "/vault/assets/chat-0123456789abcdef-wielki.png",
            picture_bytes(PNG, brulion_acp::MAX_REMOTE_PICTURE_BYTES + 1),
        );
        mem.insert_file("/secret-chat-0123456789abcdef-a.png", PNG);
    }
    let picture = |h: &mut HostHarness, name: &str, token: Option<&str>| {
        h.json_req(
            "GET",
            &format!("/acp/v1/chats/picture?name={name}"),
            token,
            None,
        )
    };

    // A picture sent to a conversation: its bytes, said to be what they are and nothing else.
    let resp = picture(
        &mut h,
        "assets/chat-0123456789abcdef-Paragon%20%C5%BCabki.jpg",
        Some(&token),
    );
    assert_eq!(resp.status, 200);
    assert_eq!(resp.header("Content-Type"), "image/jpeg");
    assert_eq!(resp.header("X-Content-Type-Options"), "nosniff");
    assert_eq!(resp.body, jpeg);
    // (The notebook's folder of attachments is the user's choice.)
    let resp = picture(
        &mut h,
        "Za%C5%82%C4%85czniki/chat-fedcba9876543210-kot.gif",
        Some(&token),
    );
    assert_eq!(resp.status, 200);
    assert_eq!(resp.header("Content-Type"), "image/gif");
    assert_eq!(resp.body, GIF);

    // Nobody without a pairing, and nothing else of the notebook or beside it.
    assert_eq!(
        picture(
            &mut h,
            "assets/chat-0123456789abcdef-Paragon%20%C5%BCabki.jpg",
            None
        )
        .status,
        401
    );
    for name in [
        "assets/photo.png",
        "assets/chat-photo.png",
        "Notatka.md",
        "assets/chat-0123456789abcdef-brak.png",
        "assets/chat-0123456789abcdef-strona.png",
        "../secret-chat-0123456789abcdef-a.png",
        "/secret-chat-0123456789abcdef-a.png",
        "assets/../../secret-chat-0123456789abcdef-a.png",
        "",
    ] {
        let resp = picture(&mut h, name, Some(&token));
        assert_eq!(resp.status, 404, "{name:?}");
        assert_eq!(resp.error_code(), "not_found", "{name:?}");
    }
    let resp = picture(
        &mut h,
        "assets/chat-0123456789abcdef-wielki.png",
        Some(&token),
    );
    assert_eq!(
        (resp.status, resp.error_code().as_str()),
        (413, "too_large")
    );
    let resp = h.json_req(
        "POST",
        "/acp/v1/chats/picture?name=assets/chat-0123456789abcdef-a.png",
        Some(&token),
        None,
    );
    assert_eq!(resp.status, 405);

    // A device that may not see the conversations sees none of their pictures.
    assert!(acp_grant("/state/acp-remote.json", &id, "steer", h.fs.clone()).ok);
    let resp = picture(
        &mut h,
        "assets/chat-0123456789abcdef-Paragon%20%C5%BCabki.jpg",
        Some(&token),
    );
    assert_eq!((resp.status, resp.error_code().as_str()), (403, "scope"));
}

#[test]
fn app_linked_host_starts_without_cli_agents_configured() {
    let mem = Rc::new(RefCell::new(MemStateFs::new()));
    let clock = std::sync::Arc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 13).at(12, 0, 0, 0),
        1_760_000_000_000,
    ));
    let opts = AcpHostOptions {
        state_file: "/state/acp-remote.json".to_owned(),
        app_socket: "/run/brulion-control.sock".to_owned(),
        app_token: "share_token_123".to_owned(),
        agents: Vec::new(),
        ..AcpHostOptions::default()
    };
    let mut host = AcpHost::new("/vault", opts, mem, clock);
    host.start(8790)
        .expect("app-linked host should start even with no CLI agents");
}

#[test]
fn code_mode_projects_terminals_git_and_cancel_while_checkpointing() {
    let git_state = Rc::new(RefCell::new(FakeGitState {
        worktrees: vec![Worktree {
            path: "/projects/kod".to_owned(),
            head: "1111111".to_owned(),
            branch: "main".to_owned(),
            ..Worktree::default()
        }],
        branches: vec![Branch {
            name: "main".to_owned(),
            ref_name: "refs/heads/main".to_owned(),
            oid: "1111111".to_owned(),
            current: true,
            ..Branch::default()
        }],
        changes: vec![GitFileChange {
            path: "src/main.rs".to_owned(),
            old_path: String::new(),
            change: Change::Modified,
            additions: 3,
            deletions: 1,
            binary: false,
        }],
        ..FakeGitState::default()
    }));

    let mut h = HostHarness::new(AcpHostOptions {
        projects_file: "/state/code-projects.json".to_owned(),
        ..AcpHostOptions::default()
    });
    h.mem.borrow_mut().insert_dir("/projects/kod/src");
    h.mem
        .borrow_mut()
        .insert_file("/projects/kod/src/main.rs", b"fn main() {}\n".to_vec());
    h.mem
        .borrow_mut()
        .insert_file("/etc/passwd", b"root:x:0:0\n".to_vec());
    h.mem
        .borrow_mut()
        .insert_symlink("/projects/kod/escape.rs", "/etc/passwd");
    h.mem
        .borrow_mut()
        .insert_symlink("/projects/kod/dangling.rs", "/etc/missing");
    h.mem.borrow_mut().insert_file(
        "/state/code-projects.json",
        r#"[{"id":"kod","name":"Kod żółwia","path":"/projects/kod"}]"#
            .as_bytes()
            .to_vec(),
    );
    h.host
        .set_git(Box::new(FakeGitBackend::new(git_state.clone())));
    h.start();

    // code_file_path_with security checks (matching C++ `codeFilePath`).
    assert_eq!(
        code_file_path_with(&*h.mem.borrow(), "/projects/kod", "src/main.rs", false),
        "/projects/kod/src/main.rs"
    );
    assert_eq!(
        code_file_path_with(&*h.mem.borrow(), "/projects/kod", ".git/config", false),
        "/projects/kod/.git/config"
    );
    assert!(code_file_path_with(&*h.mem.borrow(), "/projects/kod", ".git/config", true).is_empty());
    assert!(
        code_file_path_with(&*h.mem.borrow(), "/projects/kod", ".GIT/hooks/x", true).is_empty()
    );
    assert!(code_file_path_with(&*h.mem.borrow(), "/projects/kod", ".", true).is_empty());
    assert!(code_file_path_with(&*h.mem.borrow(), "/projects/kod", "../secret", false).is_empty());
    assert!(code_file_path_with(&*h.mem.borrow(), "/projects/kod", "escape.rs", false).is_empty());
    assert!(
        code_file_path_with(&*h.mem.borrow(), "/projects/kod", "dangling.rs", false).is_empty()
    );

    let (token, dev_id) = h.pair_device("KodTelefon");

    // Projects list, branches, changes, diff, commit, push, pr, revert.
    let projs = h.json_req("GET", "/acp/v1/projects", Some(&token), None);
    assert_eq!(projs.status, 200);
    assert_eq!(projs.json().value("projects").items().len(), 1);

    let branches = h.json_req("GET", "/acp/v1/projects/kod/branches", Some(&token), None);
    assert_eq!(branches.status, 200);
    assert_eq!(branches.json().value("branches").items().len(), 1);

    let changes = h.json_req("GET", "/acp/v1/projects/kod/changes", Some(&token), None);
    assert_eq!(changes.status, 200);
    assert_eq!(changes.json().value("changes").items().len(), 1);

    let diff = h.json_req(
        "GET",
        "/acp/v1/projects/kod/diff?path=src/main.rs",
        Some(&token),
        None,
    );
    assert_eq!(diff.status, 200);
    assert!(diff.json().value("newText").to_qstring().contains("żółw"));

    let mut commit_req = Object::new();
    commit_req.insert("message", "Fix żółw");
    commit_req.insert("mode", "all");
    let committed = h.json_req(
        "POST",
        &format!(
            "/acp/v1/projects/kod/{}",
            RemoteGitRequest::endpoint(brulion_acp::GitKind::Commit)
        ),
        Some(&token),
        Some(&commit_req),
    );
    assert_eq!(committed.status, 200);
    assert_eq!(committed.json().value("commit").to_qstring(), "deadbeef");
    assert_eq!(git_state.borrow().commits.len(), 1);

    let pushed = h.json_req(
        "POST",
        "/acp/v1/projects/kod/push",
        Some(&token),
        Some(&Object::new()),
    );
    assert_eq!(pushed.status, 200);
    assert_eq!(git_state.borrow().pushes, 1);

    let mut pr_req = Object::new();
    pr_req.insert("title", "Nowa funkcja");
    pr_req.insert("base", "main");
    let pr = h.json_req(
        "POST",
        "/acp/v1/projects/kod/pr",
        Some(&token),
        Some(&pr_req),
    );
    assert_eq!(pr.status, 200);
    assert_eq!(
        pr.json().value("url").to_qstring(),
        "https://github.com/jan/repo/pull/42"
    );
    assert_eq!(git_state.borrow().prs.len(), 1);

    let mut rev_req = Object::new();
    rev_req.insert("checkpoint", "cp-123456");
    let rev = h.json_req(
        "POST",
        "/acp/v1/projects/kod/revert",
        Some(&token),
        Some(&rev_req),
    );
    assert_eq!(rev.status, 200);
    assert_eq!(git_state.borrow().restores, vec!["cp-123456"]);

    // Interactive PTY project terminal: open -> input -> resize -> output -> delete.
    let mut open_t = Object::new();
    open_t.insert("columns", 80_i64);
    open_t.insert("rows", 24_i64);
    let t_resp = h.json_req(
        "POST",
        "/acp/v1/projects/kod/terminals",
        Some(&token),
        Some(&open_t),
    );
    assert_eq!(t_resp.status, 201);
    let tid = t_resp.json().value("terminal").to_qstring();
    assert_eq!(h.host.terminal_count(), 1);
    assert_eq!(h.pty_log.borrow().spawned.len(), 1);

    let mut inp = Object::new();
    inp.insert("data", base64::encode(b"ls\n"));
    assert_eq!(
        h.json_req(
            "POST",
            &format!("/acp/v1/terminals/{tid}/input"),
            Some(&token),
            Some(&inp)
        )
        .status,
        204
    );
    assert_eq!(h.pty_log.borrow().inputs[&tid], vec![b"ls\n".to_vec()]);

    let mut rsz = Object::new();
    rsz.insert("columns", 120_i64);
    rsz.insert("rows", 40_i64);
    assert_eq!(
        h.json_req(
            "POST",
            &format!("/acp/v1/terminals/{tid}/resize"),
            Some(&token),
            Some(&rsz)
        )
        .status,
        204
    );
    assert_eq!(h.pty_log.borrow().resizes[&tid], vec![(120, 40)]);

    h.host.on_pty_data(&tid, b"main.rs\n");
    let tout = h.json_req(
        "GET",
        &format!("/acp/v1/terminals/{tid}/output?from=0&wait=0"),
        Some(&token),
        None,
    );
    assert_eq!(tout.status, 200);
    assert!(tout.json().value("next").to_int() >= 8);

    assert_eq!(
        h.json_req(
            "DELETE",
            &format!("/acp/v1/terminals/{tid}"),
            Some(&token),
            None
        )
        .status,
        204
    );
    assert_eq!(h.host.terminal_count(), 0);
    assert_eq!(h.pty_log.borrow().closed, vec![tid.clone()]);

    // cancel_while_checkpointing: deferred GitOp::Pending checkpoint holds prompt;
    // DELETE sessions/<sid>/turn queues session/cancel AFTER prompt so cancel never overtakes prompt!
    git_state.borrow_mut().pending_checkpoint_ticket = Some(777);
    let stream = h.open_stream(&token, "fake", &[CODE_FEATURE]);

    let mut code_meta = Object::new();
    code_meta.insert("project", "kod");
    let mut meta = Object::new();
    meta.insert(CODE_META_KEY, code_meta);
    let mut new_p = Object::new();
    new_p.insert("cwd", "/ignored");
    new_p.insert("_meta", meta);
    let mut new_req = Object::new();
    new_req.insert("jsonrpc", "2.0");
    new_req.insert("id", 1_i64);
    new_req.insert("method", "session/new");
    new_req.insert("params", new_p);
    assert_eq!(
        h.send_to_stream(&token, &stream, 0, vec![new_req]).status,
        200
    );

    let mut new_res = Object::new();
    new_res.insert("sessionId", "code-sess-1");
    let mut new_ans = Object::new();
    new_ans.insert("jsonrpc", "2.0");
    new_ans.insert("id", 1_i64);
    new_ans.insert("result", new_res);
    h.agent_send(&stream, &new_ans);

    let mut p_meta = Object::new();
    p_meta.insert(TURN_META_KEY, "turn-1");
    let mut p_params = Object::new();
    p_params.insert("sessionId", "code-sess-1");
    p_params.insert("_meta", p_meta);
    let mut prompt = Object::new();
    prompt.insert("jsonrpc", "2.0");
    prompt.insert("id", 2_i64);
    prompt.insert("method", "session/prompt");
    prompt.insert("params", p_params);
    assert_eq!(
        h.send_to_stream(&token, &stream, 1, vec![prompt]).status,
        200
    );

    // Turn is Running with checkpoint still pending; prompt not yet delivered to agent.
    let turn_before = h.host.turn(&dev_id, "code-sess-1").expect("running turn");
    assert_eq!(turn_before.state, HostTurnState::Running);
    assert!(turn_before.checkpoint.is_empty());
    assert_eq!(h.agent_log.borrow().written[&stream].len(), 1); // only session/new so far

    // Device cancels the turn while checkpoint is still pending.
    assert_eq!(
        h.json_req(
            "DELETE",
            "/acp/v1/sessions/code-sess-1/turn",
            Some(&token),
            None
        )
        .status,
        204
    );
    // Neither prompt nor cancel delivered yet (both held behind pending checkpoint).
    assert_eq!(h.agent_log.borrow().written[&stream].len(), 1);

    // Complete checkpoint -> agent receives session/prompt FIRST, then session/cancel SECOND!
    h.host.complete_git_outcome(
        777,
        GitOutcome {
            ok: true,
            message: String::new(),
            value: "cp-777".to_owned(),
            url: String::new(),
        },
    );
    let delivered = &h.agent_log.borrow().written[&stream];
    assert_eq!(delivered.len(), 3);
    assert_eq!(delivered[1].value("method").to_qstring(), "session/prompt");
    assert_eq!(delivered[2].value("method").to_qstring(), "session/cancel");
    assert!(!git_state.borrow().checkpoints_taken.is_empty());
}

#[test]
fn remote_pty_terminals_scope_reconnect_and_cleanup() {
    let mut h = HostHarness::new(AcpHostOptions {
        projects_file: "/projects.json".to_owned(),
        own_token: "own-secret-tok".to_owned(),
        stream_idle_ms: 60_000,
        ..AcpHostOptions::default()
    });
    h.mem.borrow_mut().insert_file(
        "/projects.json",
        br#"[{"id":"kod","name":"Kod","path":"/repo"}]"#.to_vec(),
    );
    h.mem.borrow_mut().insert_dir("/repo");
    h.mem.borrow_mut().insert_dir("/outside");

    let git_state = Rc::new(RefCell::new(FakeGitState::default()));
    h.host.set_git(Box::new(FakeGitBackend::new(git_state)));
    h.start();

    let (tok_a, id_a) = h.pair_device("Laptop A");
    let (tok_b, id_b) = h.pair_device("Phone B");

    // `own_app` token cannot open remote terminals (403 own_app).
    let mut open_body = Object::new();
    open_body.insert("columns", 80_i64);
    open_body.insert("rows", 24_i64);
    let own_resp = h.json_req(
        "POST",
        "/acp/v1/projects/kod/terminals",
        Some("own-secret-tok"),
        Some(&open_body),
    );
    assert_eq!(own_resp.status, 403);
    assert_eq!(own_resp.error_code(), "own_app");

    // Scope checks: `see` alone or `see,steer` cannot open a terminal (requires `start`).
    assert!(acp_grant("/state/acp-remote.json", &id_a, "see", h.fs.clone()).ok);
    let r = h.json_req(
        "POST",
        "/acp/v1/projects/kod/terminals",
        Some(&tok_a),
        Some(&open_body),
    );
    assert_eq!(r.status, 403);
    assert_eq!(r.error_code(), "scope");

    assert!(acp_grant("/state/acp-remote.json", &id_a, "see,steer", h.fs.clone()).ok);
    let r = h.json_req(
        "POST",
        "/acp/v1/projects/kod/terminals",
        Some(&tok_a),
        Some(&open_body),
    );
    assert_eq!(r.status, 403);
    assert_eq!(r.error_code(), "scope");

    // Restore full scopes for Device A.
    assert!(
        acp_grant(
            "/state/acp-remote.json",
            &id_a,
            "see,steer,start",
            h.fs.clone()
        )
        .ok
    );

    // Project / worktree boundary checks.
    let unknown = h.json_req(
        "POST",
        "/acp/v1/projects/missing/terminals",
        Some(&tok_a),
        Some(&open_body),
    );
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.error_code(), "unknown_project");

    let mut bad_wt = Object::new();
    bad_wt.insert("worktree", "../escape");
    let bad_wt_resp = h.json_req(
        "POST",
        "/acp/v1/projects/kod/terminals",
        Some(&tok_a),
        Some(&bad_wt),
    );
    assert_eq!(bad_wt_resp.status, 400);
    assert_eq!(bad_wt_resp.error_code(), "bad_worktree");

    let mut outside_wt = Object::new();
    outside_wt.insert("worktree", "/outside");
    let outside_resp = h.json_req(
        "POST",
        "/acp/v1/projects/kod/terminals",
        Some(&tok_a),
        Some(&outside_wt),
    );
    assert_eq!(outside_resp.status, 403);
    assert_eq!(outside_resp.error_code(), "not_a_worktree");

    // Open terminal with full scopes.
    let opened = h.json_req(
        "POST",
        "/acp/v1/projects/kod/terminals",
        Some(&tok_a),
        Some(&open_body),
    );
    assert_eq!(opened.status, 201);
    let tid = opened.json().value("terminal").to_qstring();
    assert_eq!(h.host.terminal_count(), 1);

    // Cross-device isolation: Device B cannot touch Device A's terminal.
    assert_eq!(
        h.json_req(
            "GET",
            &format!("/acp/v1/terminals/{tid}/output?from=0&wait=0"),
            Some(&tok_b),
            None,
        )
        .status,
        404
    );
    let mut b_in = Object::new();
    b_in.insert("data", base64::encode(b"rm -rf /\n"));
    assert_eq!(
        h.json_req(
            "POST",
            &format!("/acp/v1/terminals/{tid}/input"),
            Some(&tok_b),
            Some(&b_in),
        )
        .status,
        404
    );
    assert_eq!(
        h.json_req(
            "DELETE",
            &format!("/acp/v1/terminals/{tid}"),
            Some(&tok_b),
            None,
        )
        .status,
        404
    );

    // Polish UTF-8 write + resize.
    let mut pl_in = Object::new();
    pl_in.insert(
        "data",
        base64::encode("echo zażółć gęślą jaźń\n".as_bytes()),
    );
    assert_eq!(
        h.json_req(
            "POST",
            &format!("/acp/v1/terminals/{tid}/input"),
            Some(&tok_a),
            Some(&pl_in),
        )
        .status,
        204
    );
    assert_eq!(
        h.pty_log.borrow().inputs[&tid],
        vec!["echo zażółć gęślą jaźń\n".as_bytes().to_vec()]
    );

    // Revoke `steer` on Device A -> input & resize rejected (403 scope), output still works (`see`).
    assert!(
        acp_revoke(
            "/state/acp-remote.json",
            &id_a,
            false,
            "steer",
            h.fs.clone()
        )
        .ok
    );
    let denied_in = h.json_req(
        "POST",
        &format!("/acp/v1/terminals/{tid}/input"),
        Some(&tok_a),
        Some(&pl_in),
    );
    assert_eq!(denied_in.status, 403);
    assert_eq!(denied_in.error_code(), "scope");

    let mut rsz = Object::new();
    rsz.insert("columns", 110_i64);
    rsz.insert("rows", 35_i64);
    let denied_rsz = h.json_req(
        "POST",
        &format!("/acp/v1/terminals/{tid}/resize"),
        Some(&tok_a),
        Some(&rsz),
    );
    assert_eq!(denied_rsz.status, 403);
    assert_eq!(denied_rsz.error_code(), "scope");

    // Revoke `see` too -> output rejected (403 scope), yet owner DELETE still cleans up!
    assert!(acp_grant("/state/acp-remote.json", &id_a, "", h.fs.clone()).ok);
    let denied_out = h.json_req(
        "GET",
        &format!("/acp/v1/terminals/{tid}/output?from=0&wait=0"),
        Some(&tok_a),
        None,
    );
    assert_eq!(denied_out.status, 403);
    assert_eq!(denied_out.error_code(), "scope");

    // Restore scopes to test disconnect/reconnect & exit semantics.
    assert!(
        acp_grant(
            "/state/acp-remote.json",
            &id_a,
            "see,steer,start",
            h.fs.clone()
        )
        .ok
    );

    // Long-poll waiter disconnected before data arrives -> PTY survives and reconnect resumes cleanly.
    let auth_a = format!("Bearer {tok_a}");
    let poll_conn = h.open_request(
        "GET",
        &format!("/acp/v1/terminals/{tid}/output?from=0&wait=25"),
        &[("Authorization", &auth_a)],
        b"",
    );
    assert!(h.take_response(poll_conn).is_none());
    h.host.disconnect(poll_conn);
    assert_eq!(h.host.terminal_count(), 1);

    let chunk1 = "zażółć ".as_bytes();
    let chunk2 = "gęślą jaźń\n".as_bytes();
    h.host.on_pty_data(&tid, chunk1);
    h.host.on_pty_data(&tid, chunk2);

    let resumed = h.json_req(
        "GET",
        &format!("/acp/v1/terminals/{tid}/output?from=0&wait=0"),
        Some(&tok_a),
        None,
    );
    assert_eq!(resumed.status, 200);
    let decoded = base64::decode_lenient(resumed.json().value("data").to_qstring().as_bytes());
    assert_eq!(decoded, "zażółć gęślą jaźń\n".as_bytes());
    let next_off = resumed.json().value("next").to_int();
    assert_eq!(next_off as usize, chunk1.len() + chunk2.len());
    assert!(!resumed.json().value("exited").to_bool());

    // Process exits -> output delivers exited + exitCode, input returns 409 terminal_ended.
    h.host.on_pty_finished(&tid, 42);
    let fin = h.json_req(
        "GET",
        &format!("/acp/v1/terminals/{tid}/output?from={next_off}&wait=0"),
        Some(&tok_a),
        None,
    );
    assert_eq!(fin.status, 200);
    assert!(fin.json().value("exited").to_bool());
    assert_eq!(fin.json().value("exitCode").to_int(), 42);

    let ended_in = h.json_req(
        "POST",
        &format!("/acp/v1/terminals/{tid}/input"),
        Some(&tok_a),
        Some(&pl_in),
    );
    assert_eq!(ended_in.status, 409);
    assert_eq!(ended_in.error_code(), "terminal_ended");

    // Owner DELETE succeeds even if scopes were stripped to none!
    assert!(acp_grant("/state/acp-remote.json", &id_a, "", h.fs.clone()).ok);
    assert_eq!(
        h.json_req(
            "DELETE",
            &format!("/acp/v1/terminals/{tid}"),
            Some(&tok_a),
            None,
        )
        .status,
        204
    );
    assert_eq!(h.host.terminal_count(), 0);
    assert!(h.pty_log.borrow().closed.contains(&tid));

    // Idle eviction: open a terminal on Device B, let `stream_idle_ms` elapse with no viewer.
    let opened_b = h.json_req(
        "POST",
        "/acp/v1/projects/kod/terminals",
        Some(&tok_b),
        Some(&open_body),
    );
    assert_eq!(opened_b.status, 201);
    let tid_b = opened_b.json().value("terminal").to_qstring();
    assert_eq!(h.host.terminal_count(), 1);

    h.clock.advance(61_000);
    h.host.maintain();
    assert_eq!(
        h.host.terminal_count(),
        0,
        "abandoned remote terminal should be evicted after idle timeout"
    );
    assert!(h.pty_log.borrow().closed.contains(&tid_b));

    // Unpairing a device closes its open terminals on maintain().
    let opened_b2 = h.json_req(
        "POST",
        "/acp/v1/projects/kod/terminals",
        Some(&tok_b),
        Some(&open_body),
    );
    assert_eq!(opened_b2.status, 201);
    let tid_b2 = opened_b2.json().value("terminal").to_qstring();
    assert_eq!(h.host.terminal_count(), 1);
    assert!(acp_revoke("/state/acp-remote.json", &id_b, false, "", h.fs.clone()).ok);
    h.host.maintain();
    assert_eq!(h.host.terminal_count(), 0);
    assert!(h.pty_log.borrow().closed.contains(&tid_b2));
}

/// A folder of its own under the system's temporary folder, removed when dropped.
struct DiskDir {
    path: std::path::PathBuf,
}

impl DiskDir {
    fn new(tag: &str) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("brulion-acp-host-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        let path = std::fs::canonicalize(&path).expect("canonical temp dir");
        Self { path }
    }

    fn file(&self, rel: &str) -> String {
        self.path.join(rel).to_string_lossy().into_owned()
    }
}

impl Drop for DiskDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// `fs/write_text_file` from an agent, on the real disk: an executable project file keeps its
/// mode, a note keeps its mode, and a user's own `<file>.new` sibling is never touched.
#[cfg(unix)]
#[test]
fn agent_writes_on_disk_keep_modes_and_dot_new_siblings() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = DiskDir::new("modes");
    let vault = dir.file("Notatnik");
    let project = dir.file("projekty/kod");
    let state_file = dir.file("stan/acp-remote.json");
    let projects_file = dir.file("stan/code-projects.json");
    std::fs::create_dir_all(dir.file("projekty/kod/scripts")).unwrap();
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::create_dir_all(dir.file("stan")).unwrap();

    let script = dir.file("projekty/kod/scripts/build.sh");
    std::fs::write(&script, "#!/bin/sh\necho stary\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let script_new = format!("{script}.new");
    std::fs::write(&script_new, "kopia użytkownika — nie ruszać\n").unwrap();

    let note = dir.file("Notatnik/Żółw — łąka.md");
    std::fs::write(&note, "stara treść\n").unwrap();
    std::fs::set_permissions(&note, std::fs::Permissions::from_mode(0o644)).unwrap();
    let note_new = format!("{note}.new");
    std::fs::write(&note_new, "zażółć gęślą jaźń\n").unwrap();

    let mut projects = Object::new();
    projects.insert("id", "kod");
    projects.insert("name", "Kod żółwia");
    projects.insert("path", project.as_str());
    std::fs::write(
        &projects_file,
        to_json(
            &Value::Array(vec![Value::Object(projects)]),
            JsonFormat::Compact,
        ),
    )
    .unwrap();

    let git_state = Rc::new(RefCell::new(FakeGitState {
        worktrees: vec![Worktree {
            path: project.clone(),
            head: "1111111".to_owned(),
            branch: "main".to_owned(),
            ..Worktree::default()
        }],
        ..FakeGitState::default()
    }));
    let mem = Rc::new(RefCell::new(MemStateFs::new()));
    let mut h = HostHarness::on_fs(
        AcpHostOptions {
            projects_file: projects_file.clone(),
            state_file: state_file.clone(),
            ..AcpHostOptions::default()
        },
        mem,
        brulion_cli_serve::host::std_fs(),
        &vault,
    );
    h.host
        .set_git(Box::new(FakeGitBackend::new(git_state.clone())));
    h.start();
    let (token, _dev_id) = h.pair_device("Telefon");
    let stream = h.open_stream(&token, "fake", &[CODE_FEATURE]);

    let mut code_meta = Object::new();
    code_meta.insert("project", "kod");
    let mut meta = Object::new();
    meta.insert(CODE_META_KEY, code_meta);
    let mut new_p = Object::new();
    new_p.insert("cwd", "/ignored");
    new_p.insert("_meta", meta);
    let mut new_req = Object::new();
    new_req.insert("jsonrpc", "2.0");
    new_req.insert("id", 1_i64);
    new_req.insert("method", "session/new");
    new_req.insert("params", new_p);
    assert_eq!(
        h.send_to_stream(&token, &stream, 0, vec![new_req]).status,
        200
    );
    let mut new_res = Object::new();
    new_res.insert("sessionId", "kod-1");
    let mut new_ans = Object::new();
    new_ans.insert("jsonrpc", "2.0");
    new_ans.insert("id", 1_i64);
    new_ans.insert("result", new_res);
    h.agent_send(&stream, &new_ans);

    let write = |h: &mut HostHarness, id: i64, session: &str, path: &str, content: &str| {
        let mut p = Object::new();
        if !session.is_empty() {
            p.insert("sessionId", session);
        }
        p.insert("path", path);
        p.insert("content", content);
        let mut req = Object::new();
        req.insert("jsonrpc", "2.0");
        req.insert("id", id);
        req.insert("method", "fs/write_text_file");
        req.insert("params", p);
        h.agent_send(&stream, &req);
        let ans = h.agent_log.borrow().written[&stream]
            .last()
            .cloned()
            .expect("fs/write answer");
        assert!(
            !ans.contains_key("error"),
            "write of {path} failed: {}",
            to_json(&Value::Object(ans), JsonFormat::Compact)
        );
    };

    write(
        &mut h,
        10,
        "kod-1",
        "scripts/build.sh",
        "#!/bin/sh\necho nowy — żółw\n",
    );
    assert_eq!(
        std::fs::read_to_string(&script).unwrap(),
        "#!/bin/sh\necho nowy — żółw\n"
    );
    assert_eq!(
        std::fs::metadata(&script).unwrap().permissions().mode() & 0o7777,
        0o755,
        "an executable project file stays executable"
    );
    assert_eq!(
        std::fs::read_to_string(&script_new).unwrap(),
        "kopia użytkownika — nie ruszać\n",
        "the user's own build.sh.new is kept"
    );

    write(&mut h, 11, "", &note, "nowa treść — łąka\n");
    assert_eq!(
        std::fs::read_to_string(&note).unwrap(),
        "nowa treść — łąka\n"
    );
    assert_eq!(
        std::fs::metadata(&note).unwrap().permissions().mode() & 0o7777,
        0o644,
        "a note keeps its mode"
    );
    assert_eq!(
        std::fs::read_to_string(&note_new).unwrap(),
        "zażółć gęślą jaźń\n",
        "the user's own note .new file is kept"
    );

    // No temporary file is left in either folder.
    let names = |d: &str| -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    };
    assert_eq!(
        names(&dir.file("projekty/kod/scripts")),
        vec!["build.sh".to_owned(), "build.sh.new".to_owned()]
    );
    assert_eq!(
        names(&vault),
        vec!["Żółw — łąka.md".to_owned(), "Żółw — łąka.md.new".to_owned()]
    );

    // Device state stays private.
    assert_eq!(
        std::fs::metadata(&state_file).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

// ---- Device scopes on streams, session turns and projects ---------------------------------------

/// One scoped request of [`device_scopes_guard_streams_turns_and_projects`].
struct ScopedCall {
    method: &'static str,
    target: String,
    body: Option<Object>,
    /// The scope the call needs.
    needs: &'static str,
}

fn scoped_calls(stream: &str) -> Vec<ScopedCall> {
    let call = |method, target: String, body: Option<Object>, needs| ScopedCall {
        method,
        target,
        body,
        needs,
    };
    let mut open = Object::new();
    open.insert("agent", "fake");
    let mut prompt_params = Object::new();
    prompt_params.insert("sessionId", "sess-2");
    prompt_params.insert("prompt", Value::Array(Vec::new()));
    let mut prompt = Object::new();
    prompt.insert("jsonrpc", "2.0");
    prompt.insert("id", 20_i64);
    prompt.insert("method", "session/prompt");
    prompt.insert("params", prompt_params);
    let mut send = Object::new();
    send.insert("from", 1_i64);
    send.insert("messages", Value::Array(vec![Value::Object(prompt)]));
    let mut commit = Object::new();
    commit.insert("message", "poprawka ąćęłńóśźż");
    commit.insert("mode", "all");
    let mut pr = Object::new();
    pr.insert("title", "Nowa funkcja żółwia");
    pr.insert("base", "main");
    let mut revert = Object::new();
    revert.insert("checkpoint", "cp-654321");
    let mut worktree = Object::new();
    worktree.insert("title", "Wątek źdźbła");
    let mut answer = Object::new();
    answer.insert("optionId", "opt-yes");
    vec![
        call("POST", "/acp/v1/streams".to_owned(), Some(open), "start"),
        call(
            "POST",
            format!("/acp/v1/streams/{stream}/send"),
            Some(send),
            "steer",
        ),
        call(
            "GET",
            format!("/acp/v1/streams/{stream}/receive?after=0&wait=0"),
            None,
            "see",
        ),
        call(
            "POST",
            "/acp/v1/sessions/sess-1/turn".to_owned(),
            Some(answer),
            "steer",
        ),
        call("GET", "/acp/v1/projects".to_owned(), None, "see"),
        call(
            "GET",
            "/acp/v1/projects/kod/changes".to_owned(),
            None,
            "see",
        ),
        call(
            "GET",
            "/acp/v1/projects/kod/diff?path=src/main.rs".to_owned(),
            None,
            "see",
        ),
        call(
            "GET",
            "/acp/v1/projects/kod/branches".to_owned(),
            None,
            "see",
        ),
        call(
            "POST",
            "/acp/v1/projects/kod/commit".to_owned(),
            Some(commit),
            "steer",
        ),
        call(
            "POST",
            "/acp/v1/projects/kod/push".to_owned(),
            Some(Object::new()),
            "steer",
        ),
        call(
            "POST",
            "/acp/v1/projects/kod/pr".to_owned(),
            Some(pr),
            "steer",
        ),
        call(
            "POST",
            "/acp/v1/projects/kod/revert".to_owned(),
            Some(revert),
            "steer",
        ),
        call(
            "POST",
            "/acp/v1/projects/kod/worktrees".to_owned(),
            Some(worktree),
            "start",
        ),
        // Last: a GET of a running turn retires the stream it runs on, and a DELETE stops it.
        call(
            "GET",
            "/acp/v1/sessions/sess-1/turn".to_owned(),
            None,
            "see",
        ),
        call(
            "DELETE",
            "/acp/v1/sessions/sess-1/turn".to_owned(),
            None,
            "steer",
        ),
    ]
}

fn scope_refusal(r: &WireResponse) -> Option<String> {
    (r.status == 403 && r.error_code() == "scope")
        .then(|| r.json().value("error").get("message").to_qstring())
}

#[test]
fn device_scopes_guard_streams_turns_and_projects() {
    let git_state = Rc::new(RefCell::new(FakeGitState {
        worktrees: vec![Worktree {
            path: "/projects/kod".to_owned(),
            head: "1111111".to_owned(),
            branch: "main".to_owned(),
            ..Worktree::default()
        }],
        branches: vec![Branch {
            name: "main".to_owned(),
            ref_name: "refs/heads/main".to_owned(),
            oid: "1111111".to_owned(),
            current: true,
            ..Branch::default()
        }],
        changes: vec![GitFileChange {
            path: "src/main.rs".to_owned(),
            old_path: String::new(),
            change: Change::Modified,
            additions: 1,
            deletions: 0,
            binary: false,
        }],
        ..FakeGitState::default()
    }));
    let mut h = HostHarness::new(AcpHostOptions {
        projects_file: "/state/code-projects.json".to_owned(),
        question_wait_ms: 10_000,
        ..AcpHostOptions::default()
    });
    h.mem.borrow_mut().insert_dir("/projects/kod/src");
    h.mem
        .borrow_mut()
        .insert_file("/projects/kod/src/main.rs", "// żółw\n".as_bytes().to_vec());
    h.mem.borrow_mut().insert_file(
        "/state/code-projects.json",
        r#"[{"id":"kod","name":"Kod żółwia","path":"/projects/kod"}]"#
            .as_bytes()
            .to_vec(),
    );
    h.host
        .set_git(Box::new(FakeGitBackend::new(git_state.clone())));
    h.start();

    // With every scope (a new device's default): a stream whose turn runs.
    let (token, id) = h.pair_device("Telefon Zażółć");
    let stream = h.open_stream(&token, "fake", &[]);
    let mut params = Object::new();
    params.insert("sessionId", "sess-1");
    params.insert("prompt", Value::Array(Vec::new()));
    let mut prompt = Object::new();
    prompt.insert("jsonrpc", "2.0");
    prompt.insert("id", 10_i64);
    prompt.insert("method", "session/prompt");
    prompt.insert("params", params);
    assert_eq!(
        h.send_to_stream(&token, &stream, 0, vec![prompt]).status,
        200
    );
    let spawned = h.agent_log.borrow().spawned.len();
    let run = |h: &mut HostHarness, c: &ScopedCall| {
        h.json_req(c.method, &c.target, Some(&token), c.body.as_ref())
    };

    // No scopes: every call is refused, naming the scope it needs; nothing happens.
    assert!(acp_grant("/state/acp-remote.json", &id, "", h.fs.clone()).ok);
    for c in scoped_calls(&stream) {
        let r = run(&mut h, &c);
        assert_eq!(
            scope_refusal(&r).as_deref(),
            Some(c.needs),
            "{} {} without scopes: {} {}",
            c.method,
            c.target,
            r.status,
            from_utf8(&r.body)
        );
    }
    assert_eq!(h.agent_log.borrow().spawned.len(), spawned);
    assert_eq!(h.agent_log.borrow().written[&stream].len(), 1);
    assert!(git_state.borrow().commits.is_empty());
    assert_eq!(git_state.borrow().pushes, 0);
    assert!(git_state.borrow().prs.is_empty());
    assert!(git_state.borrow().restores.is_empty());
    assert_eq!(git_state.borrow().worktrees.len(), 1);
    assert_eq!(h.host.stream_count(), 1);
    assert_eq!(
        h.host.turn(&id, "sess-1").map(|t| t.state),
        Some(HostTurnState::Running)
    );

    // `see` only: what reads answers 200, what changes is refused. (Not yet the turn's GET,
    // which retires the stream: checked once the stream has served `steer`.)
    assert!(acp_grant("/state/acp-remote.json", &id, "see", h.fs.clone()).ok);
    for c in scoped_calls(&stream) {
        if c.target.contains("/sessions/") && c.method == "GET" {
            continue;
        }
        let r = run(&mut h, &c);
        if c.needs == "see" {
            assert_eq!(
                r.status,
                200,
                "{} {} with see: {}",
                c.method,
                c.target,
                from_utf8(&r.body)
            );
        } else {
            assert_eq!(
                scope_refusal(&r).as_deref(),
                Some(c.needs),
                "{} {} with see: {} {}",
                c.method,
                c.target,
                r.status,
                from_utf8(&r.body)
            );
        }
    }
    assert!(git_state.borrow().commits.is_empty());
    assert_eq!(h.host.stream_count(), 1);

    // `see,steer`: sending, answering, git and stopping a turn pass the scope check; a new
    // agent or worktree still needs `start`.
    assert!(acp_grant("/state/acp-remote.json", &id, "see,steer", h.fs.clone()).ok);
    for c in scoped_calls(&stream) {
        let r = run(&mut h, &c);
        let what = format!(
            "{} {} with see,steer: {} {}",
            c.method,
            c.target,
            r.status,
            from_utf8(&r.body)
        );
        if c.needs == "start" {
            assert_eq!(scope_refusal(&r).as_deref(), Some("start"), "{what}");
        } else {
            assert_eq!(scope_refusal(&r), None, "{what}");
            assert!(r.status < 400 || r.error_code() == "no_question", "{what}");
        }
    }
    assert_eq!(h.agent_log.borrow().spawned.len(), spawned);
    assert_eq!(h.agent_log.borrow().written[&stream].len(), 3);
    assert_eq!(git_state.borrow().commits.len(), 1);
    assert_eq!(git_state.borrow().commits[0].message, "poprawka ąćęłńóśźż");
    assert_eq!(git_state.borrow().pushes, 2, "push and pr push");
    assert_eq!(git_state.borrow().prs.len(), 1);
    assert_eq!(git_state.borrow().restores, vec!["cp-654321"]);
    assert_eq!(git_state.borrow().worktrees.len(), 1);

    // All three: everything goes, a new agent and a worktree included.
    assert!(
        acp_grant(
            "/state/acp-remote.json",
            &id,
            "see,steer,start",
            h.fs.clone()
        )
        .ok
    );
    let stream2 = h.open_stream(&token, "fake", &[]);
    for c in scoped_calls(&stream2) {
        let r = run(&mut h, &c);
        assert_eq!(
            scope_refusal(&r),
            None,
            "{} {} with every scope: {} {}",
            c.method,
            c.target,
            r.status,
            from_utf8(&r.body)
        );
    }
    assert_eq!(h.agent_log.borrow().spawned.len(), spawned + 2);
    assert_eq!(git_state.borrow().commits.len(), 2);
    assert_eq!(git_state.borrow().worktrees.len(), 2);

    // `see` alone reads a session's turn too.
    assert!(acp_grant("/state/acp-remote.json", &id, "see", h.fs.clone()).ok);
    let turn = h.json_req("GET", "/acp/v1/sessions/sess-1/turn", Some(&token), None);
    assert_eq!(turn.status, 200, "{}", from_utf8(&turn.body));

    // A device stops its own stream whatever its scopes, as with its terminals.
    assert!(acp_grant("/state/acp-remote.json", &id, "start", h.fs.clone()).ok);
    let stream3 = h.open_stream(&token, "fake", &[]);
    assert!(acp_grant("/state/acp-remote.json", &id, "", h.fs.clone()).ok);
    let stop = h.json_req(
        "DELETE",
        &format!("/acp/v1/streams/{stream3}"),
        Some(&token),
        None,
    );
    assert_eq!(stop.status, 204, "{}", from_utf8(&stop.body));
}
