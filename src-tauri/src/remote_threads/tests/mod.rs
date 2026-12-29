//! Shared test helpers and structural checks for `remote_threads`.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use brulion_acp::appchats::{
    MAX_REMOTE_PAGE_BYTES, RemoteChatPartner, RemoteChats, chat_picture_file_name,
    is_remote_chat_path, with_chat_pictures,
};
use brulion_acp::isotime::iso_ms;
use brulion_acp::{DeviceKind, MAX_INBOX_RESULT_BYTES, SCRATCH_PROJECT};
use brulion_app_shell::{
    AgentMessageRole, AgentMode, AgentThread, AgentThreadState, AgentsListResult,
};
use brulion_chat::{Role as ChatRole, format_message};
use brulion_ipc::protocol::control_error;
use brulion_qt::base64;
use brulion_qtjson::{JsonFormat, Value as QtValue, to_json as qt_to_json};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use crate::acp_agents::{
    AcpAgentInfoDto, AcpAgentsRuntime, AcpApprovalRequestDto, AcpConfigChoiceDto,
    AcpConfigOptionDto, AcpLiveSessionSnapshot, AcpMessageDto, AcpPermissionOptionDto,
    AcpSessionInfoDto, build_no_redirect_http_client,
};
use crate::backend::AppBackend;
use crate::code_mode::CodeModeRuntime;
use crate::code_pty::PtyKeyModifiersDto;
use crate::paths::PersistedAcpDevice;
use crate::send_failure::SendFailure;

use super::cache::*;
use super::client::*;
use super::client_http::*;
use super::dto::*;
use super::host_chat::*;
use super::host_format::*;
use super::host_start_send::*;
use super::links::*;
use super::orchestrator::*;
use super::orchestrator_workspace::*;
use super::paths::*;
use super::publisher::*;
use super::terminal::*;
use super::*;

mod half_answer_and_quit;
mod host_ipc;
mod offline_cache;
mod orchestrator;
mod pictures_and_idempotency;
mod publisher;
mod routing_and_format;
mod terminal;

fn make_live_session(
    session_id: &str,
    agent_id: &str,
    agent_name: &str,
    project: &str,
    working_dir: &str,
    status: &str,
) -> AcpLiveSessionSnapshot {
    AcpLiveSessionSnapshot {
        session_id: session_id.to_owned(),
        agent_id: agent_id.to_owned(),
        agent_name: agent_name.to_owned(),
        working_dir: working_dir.to_owned(),
        project: project.to_owned(),
        branch: "main".to_owned(),
        status: status.to_owned(),
        messages: Vec::new(),
        pending_approvals: Vec::new(),
        session_info: None,
        activity: None,
        error: None,
        ended_at_ms: None,
        queued_prompts: Vec::new(),
        queue_held: false,
    }
}

const THREAD_PATH: &str = "AI/thread--zakupy.md";

#[derive(Debug, Clone)]
struct HostRequest {
    method: String,
    /// The path with its query, without the `/acp/v1/` in front.
    target: String,
    auth: String,
    body: Value,
}

fn read_host_request(stream: &mut TcpStream) -> Option<HostRequest> {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.lines();
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_owned();
    let target = first.next()?.trim_start_matches("/acp/v1/").to_owned();
    let mut auth = String::new();
    let mut length = 0usize;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "authorization" => auth = value.trim().to_owned(),
            "content-length" => length = value.trim().parse().unwrap_or(0),
            _ => {}
        }
    }
    while buf.len() < head_end + 4 + length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = serde_json::from_slice(&buf[head_end + 4..]).unwrap_or(Value::Null);
    Some(HostRequest {
        method,
        target,
        auth,
        body,
    })
}

/// An `acp serve` of a test: answers each request with what `handler` says (which may take
/// its time, as a long poll does) and remembers what it was asked.
struct FakeHost {
    url: String,
    log: Arc<Mutex<Vec<HostRequest>>>,
}

impl FakeHost {
    fn start(handler: impl Fn(&HostRequest) -> (u16, Value) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let log: Arc<Mutex<Vec<HostRequest>>> = Arc::default();
        let handler = Arc::new(handler);
        let server_log = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    continue;
                };
                let (log, handler) = (server_log.clone(), handler.clone());
                std::thread::spawn(move || {
                    let Some(request) = read_host_request(&mut stream) else {
                        return;
                    };
                    log.lock().unwrap().push(request.clone());
                    let (status, body) = handler(&request);
                    if body == no_answer() {
                        return;
                    }
                    let response = if status == 204 {
                        b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n".to_vec()
                    } else if let Some(raw) = body.get("__raw").and_then(Value::as_str) {
                        // (A body that is no JSON: `raw_body`.)
                        let bytes = base64::decode_strict(raw.as_bytes()).unwrap_or_default();
                        let kind = body["__type"].as_str().unwrap_or_default();
                        let mut response = format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            bytes.len()
                        )
                        .into_bytes();
                        response.extend_from_slice(&bytes);
                        response
                    } else {
                        let body = body.to_string();
                        format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .into_bytes()
                    };
                    let _ = stream.write_all(&response);
                });
            }
        });
        Self { url, log }
    }

    fn device(&self, id: &str, name: &str) -> PersistedAcpDevice {
        PersistedAcpDevice {
            id: id.to_owned(),
            name: name.to_owned(),
            host: "127.0.0.1".to_owned(),
            url: self.url.clone(),
            token: "bat_phone_token".to_owned(),
            tailnet_trusted: false,
            trust_reason: String::new(),
            device_kind: "computer".to_owned(),
            agents: Vec::new(),
            paired_at: "2026-12-15T10:00:00Z".to_owned(),
        }
    }

    /// What was asked so far of `endpoint` (its query aside), in order.
    fn asked(&self, method: &str, endpoint: &str) -> Vec<HostRequest> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|r| {
                r.method == method && r.target.split('?').next().unwrap_or_default() == endpoint
            })
            .cloned()
            .collect()
    }
}

/// What a [`FakeHost`]'s handler says when its answer is lost on the way.
fn no_answer() -> Value {
    json!({ "__lost": true })
}

/// A message with no id of its own.
fn plain(text: &str) -> RemoteMessage<'_> {
    RemoteMessage { text, id: None }
}

fn api_error_body(code: &str, message: &str) -> Value {
    json!({ "error": { "code": code, "message": message } })
}

/// What a [`FakeHost`]'s handler answers with bytes that are no JSON.
fn raw_body(content_type: &str, bytes: &[u8]) -> Value {
    json!({ "__raw": base64::encode(bytes), "__type": content_type })
}

fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < deadline, "not within 10 s: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A phone's app: one running conversation, and what it was asked to do.
#[derive(Default)]
struct FakePhoneApp {
    hosts: Mutex<Vec<PersistedAcpDevice>>,
    revision: AtomicU64,
    calls: Mutex<Vec<(String, Value)>>,
}

impl PublisherApp for FakePhoneApp {
    fn hosts(&self) -> Vec<PersistedAcpDevice> {
        self.hosts.lock().unwrap().clone()
    }

    fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }

    fn live(&self, watch_path: Option<&str>) -> Value {
        let mut live = json!({
            "revision": self.revision(),
            "chats": [{
                "path": THREAD_PATH,
                "name": "Zakupy na święta — żółć",
                "partner": "",
                "partnerName": "Assistant",
                "state": "running",
                "status": "Pisze listę",
                "messages": 3,
            }],
            "agents": [{ "id": "", "name": "Assistant", "running": 1 }],
        });
        if watch_path == Some(THREAD_PATH) {
            live["detail"] = json!({
                "path": THREAD_PATH,
                "state": "running",
                "partial": "Mąka, jajka, masło…",
                "messages": 3,
            });
        }
        live
    }

    fn call(&self, method: &str, params: &Value) -> Result<Value, (String, String)> {
        self.calls
            .lock()
            .unwrap()
            .push((method.to_owned(), params.clone()));
        match method {
            "chatSend" if params["text"] == "zajęty" => Err((
                "busy".to_owned(),
                "A turn is already running in this conversation".to_owned(),
            )),
            // (the real handler answers with the whole thread as well)
            "chatSend" => Ok(json!({
                "path": params["path"],
                "thread": { "id": "zakupy", "messages": ["x".repeat(64 * 1024)] },
            })),
            "chatStop" => Ok(json!({ "path": params["path"], "stopped": true })),
            _ => Err(("not_found".to_owned(), "No such request here".to_owned())),
        }
    }
}

/// An app with a notebook and no AI set up: its own assistant answers at once.
fn app_with_a_notebook(dir: &Path) -> tauri::App<tauri::test::MockRuntime> {
    let vault = dir.join("Notatnik ąćę");
    let docs = dir.join("docs");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&docs).unwrap();
    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::with_paths(
        Some(dir.join("shell-state.json")),
        Some(vault),
        Some(docs),
    )));
    app
}

#[test]
fn remote_threads_module_is_split_into_focused_submodules() {
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let monolith = src_dir.join("remote_threads.rs");
    assert!(
        !monolith.exists(),
        "monolith {} should be split into a directory module",
        monolith.display()
    );

    let mod_dir = src_dir.join("remote_threads");
    let mod_rs = mod_dir.join("mod.rs");
    assert!(
        mod_rs.is_file(),
        "directory module entry {} must exist",
        mod_rs.display()
    );
    let mod_text = fs::read_to_string(&mod_rs).expect("read remote_threads/mod.rs");
    assert!(
        mod_text.contains("#![forbid(unsafe_code)]"),
        "remote_threads/mod.rs must keep #![forbid(unsafe_code)]"
    );

    let mut prod_files = Vec::new();
    for entry in fs::read_dir(&mod_dir).expect("read remote_threads directory") {
        let path = entry.expect("dir entry").path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let text = fs::read_to_string(&path).expect("read production submodule");
            let lines = text.lines().count();
            assert!(
                lines <= 1_600,
                "production submodule {} has {lines} LOC (limit: 1600)",
                path.display()
            );
            prod_files.push(path);
        }
    }
    assert!(
        prod_files.len() >= 8,
        "expected at least 8 focused production files under {}, found {}",
        mod_dir.display(),
        prod_files.len()
    );

    let tests_dir = mod_dir.join("tests");
    assert!(
        tests_dir.is_dir(),
        "unit test directory {} must exist",
        tests_dir.display()
    );
    let mut test_files = Vec::new();
    for entry in fs::read_dir(&tests_dir).expect("read remote_threads/tests directory") {
        let path = entry.expect("test dir entry").path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let text = fs::read_to_string(&path).expect("read test submodule");
            let lines = text.lines().count();
            assert!(
                lines <= 1_600,
                "test submodule {} has {lines} LOC (limit: 1600)",
                path.display()
            );
            test_files.push(path);
        }
    }
    assert!(
        test_files.len() >= 5,
        "expected at least 5 focused test files under {}, found {}",
        tests_dir.display(),
        test_files.len()
    );
}
