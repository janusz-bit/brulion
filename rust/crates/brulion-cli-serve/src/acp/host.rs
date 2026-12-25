//! `brulion-cli acp serve` and its companions `acp pair`, `acp clients`, `acp grant`, `acp revoke`
//! (`src/cli/acphost.{h,cpp}`).
//!
//! Runs AI agents of this computer for Brulion on other devices over HTTP/HTTPS, pure R7 state
//! machine: no Qt, no async runtime, and no raw OS sockets or subprocesses baked into the logic.
//! Callers wire real transports/processes through narrow traits ([`AgentSpawner`],
//! [`CommandSpawner`], [`NotebookBackend`], [`GitBackend`], [`SyncHook`], [`TlsLoader`],
//! [`PtyFactory`], [`StateFs`], [`Clock`]); tests drive the full server deterministically in memory.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;

use brulion_acp::isotime::{iso_ms, parse_iso_ms};
use brulion_acp::remote::REPLACED_STREAM;
use brulion_acp::{
    APP_FEATURE, APP_METHOD, APP_SCOPE_CHAT, APP_SCOPE_CONTROL, AppAnswer, AppCall, AppSession,
    CHATS_FEATURE, CODE_FEATURE, CodeSession, DEVICES_FEATURE, GitKind, HostProject,
    INVALID_PARAMS, MAX_APP_PNG_BYTES, MAX_LINE_BYTES, MAX_MESSAGE_ID_CHARS, MAX_REMOTE_BRANCHES,
    MAX_REMOTE_CHANGES, MAX_REMOTE_GIT_BODY_BYTES, MAX_REMOTE_PAGE_BYTES, MAX_REMOTE_PATH_CHARS,
    MAX_REMOTE_PICTURE_BYTES, MAX_REMOTE_PICTURES_BYTES, MAX_WORKTREE_TITLE_CHARS,
    METHOD_NOT_FOUND, MIN_MESSAGE_ID_CHARS, REMOTE_API_PREFIX, REMOTE_PROTOCOL,
    REMOTE_WAIT_SECONDS, RESOURCE_NOT_FOUND, RemoteBranch, RemoteChats, RemoteCheckpoint,
    RemoteDevice, RemoteGitRequest, RemoteGitResult, RemoteTerminalOpen, SCRATCH_FEATURE,
    SCRATCH_PROJECT, Scope, Scopes, TERMINAL_FEATURE, TURN_META_KEY, checkpoint_notification,
    default_scratch_root, default_worktrees_root, is_chat_picture_path, is_message_id,
    is_remote_chat_path, normalize_pairing_code, parse_host_projects, pictures_json,
    pull_request_number, remote_branches_json, remote_picture_mime, remote_pictures_from_json,
    scope_for, scope_names, scopes_from, take_app_session, take_code_session, worktree_place,
};
use brulion_crypto::sha256;
use brulion_gitcli::{
    Branch, Change, ForkTarget, Status, Worktree, change_name, is_safe_relative_path,
    is_valid_branch_name, is_valid_checkpoint_id, picker_branches,
};
use brulion_ipc::async_client::{AsyncControlClient, CallId, ClientAction};
use brulion_ipc::client::{
    CHAT_TOKEN_VARIABLE, CLIENT_VARIABLE, DEVICE_VARIABLE, Response as IpcResponse,
    SOCKET_VARIABLE, TOKEN_VARIABLE,
};
use brulion_ipc::protocol::{
    CONTROL_PROTOCOL_VERSION, ControlRequest, control_error, control_methods,
};
use brulion_ipc::server::{
    ConnId as IpcConnId, ControlReply, ControlServer, GrantScope, ServerAction as IpcServerAction,
};
use brulion_markdown::encrypted::is_encrypted_note_path;
use brulion_qr::{QUIET_ZONE, encode as qr_encode};
use brulion_qt::{
    HostAddress, Protocol, base64, clean_path, dir_file_path, eq_ignoring_case, from_utf8, left,
    number_g, percent_decoded, simplified, to_latin1,
};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::{ParsingMode, Url, UrlQuery};
use brulion_tailscale::is_tailnet_host;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::is_space;
use brulion_vault::TRASH_FOLDER;

use crate::acp::api_error;
use crate::acp::devices::{AcpDevices, Asker};
use crate::acp::terminals::{AcpTerminals, PtyFactory, UnavailablePtyFactory};
use crate::acp::trust::PairTrust;
use crate::acp::worktree_asks::{AskedWorktree, WorktreeAsk, WorktreeAsks};
use crate::host::{ClockHandle, FsHandle, LogSink, StateFs, std_fs};
use crate::http::{
    ConnId, Headers, Reply, Request, Response, Server as HttpServer, ServerAction, ServerLimits,
    origin_of, parse_form,
};
use crate::mcpremote::TlsLoader;
use crate::oauth::{base64url, constant_time_equals, random_bytes};

// ---- Constants ----------------------------------------------------------------------------------

/// Default state file name inside the notebook's device state directory.
pub const STATE_FILE_NAME: &str = "acp-remote.json";
/// Default TCP port for `acp serve`.
pub const DEFAULT_PORT: u16 = 8790;
/// Length of a raw pairing code (shown grouped as `XXXX-XXXX`).
pub const PAIRING_CODE_LENGTH: usize = 8;
/// Pairing code validity window in minutes.
pub const PAIRING_MINUTES: i64 = 10;
/// Maximum wrong pairing attempts before the active code is invalidated.
pub const PAIRING_ATTEMPTS: i32 = 5;
/// Maximum text retained per kept turn (UTF-16 code units).
pub const MAX_TURN_TEXT_CHARS: usize = 1024 * 1024;
/// Maximum tool titles retained per kept turn.
pub const MAX_TURN_TOOLS: usize = 100;
/// Maximum turns retained per paired device.
pub const MAX_TURNS_PER_DEVICE: usize = 64;
/// Retention window for finished turns (24 hours).
pub const TURN_KEPT_MS: i64 = 24 * 60 * 60 * 1000;

const MAX_DEVICES: usize = 50;
const MAX_PAIRS_PER_MINUTE: usize = 20;
const MAX_TERMINALS: usize = 32;
const DEFAULT_OUTPUT_LIMIT: usize = 1024 * 1024;
const MAX_ANSWER_BYTES: usize = 4 * 1024 * 1024;
const MAX_ERROR_CHARS: usize = 4000;
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
const MAX_APP_GRANTS: usize = 64;
const MAX_CODE_FILE_BYTES: u64 = 16 * 1024 * 1024;
const APP_CALL_MARGIN_MS: u64 = 15_000;
const MAX_CHAT_MESSAGE_BODY: i64 =
    256 * 1024 + (MAX_REMOTE_PICTURES_BYTES as i64 + 2) / 3 * 4 + 64 * 1024;
const MAX_CHAT_SMALL_BODY: i64 = 16 * 1024;
const MAX_STATE_FILE_BYTES: usize = 4 * 1024 * 1024;
const MAX_AGENTS_FILE_BYTES: usize = 1024 * 1024;

// ---- Small pure helpers -------------------------------------------------------------------------

fn iso_secs(ms: i64) -> String {
    let s = iso_ms(ms);
    if let Some(dot) = s.rfind('.') {
        format!("{}Z", &s[..dot])
    } else {
        s
    }
}

fn time_text_opt(ms: Option<i64>) -> String {
    ms.map(iso_secs).unwrap_or_default()
}

fn time_of_val(v: &Value) -> Option<i64> {
    let s = v.to_qstring();
    if s.is_empty() { None } else { parse_iso_ms(&s) }
}

fn random_string(length: usize) -> String {
    let bytes = random_bytes(length);
    let mut out = String::with_capacity(length);
    for b in bytes {
        let idx = usize::from(b) % CODE_ALPHABET.len();
        out.push(char::from(CODE_ALPHABET[idx]));
    }
    out
}

fn random_u32x8() -> [u32; 8] {
    let bytes = random_bytes(32);
    let mut out = [0u32; 8];
    for (i, &chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        out[i] = u32::from_be_bytes(chunk);
    }
    out
}

fn same_secret(a: &str, b: &str) -> bool {
    constant_time_equals(a.as_bytes(), b.as_bytes())
}

fn compact_json(o: &Object) -> Vec<u8> {
    to_json(&Value::Object(o.clone()), JsonFormat::Compact).into_bytes()
}

fn id_key(id: &Value) -> String {
    if let Some(s) = id.as_str() {
        format!("s:{s}")
    } else {
        format!("n:{}", number_g(id.to_double(), 17))
    }
}

fn turn_key(device: &str, session: &str) -> String {
    format!("{device}\n{session}")
}

fn last_line(errors: &str) -> String {
    for line in errors.split('\n').rev() {
        let s = simplified(line);
        if !s.is_empty() {
            return left(&s, 300).to_owned();
        }
    }
    String::new()
}

fn string_array(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| Value::from(s.as_str())).collect())
}

fn scopes_without(scopes: Scopes, remove: Scopes) -> Scopes {
    let mut out = Scopes::NONE;
    for s in [Scope::See, Scope::Steer, Scope::Start] {
        if scopes.contains(s) && !remove.contains(s) {
            out.insert(Scopes::of(s));
        }
    }
    out
}

/// Cleans a device-provided display name: one line, no control characters, at most 80 UTF-16 units.
pub fn device_name(given: &str) -> String {
    let filtered: String = given
        .chars()
        .filter(|&c| !c.is_control() || is_space(c))
        .collect();
    left(&simplified(&filtered), 80).to_owned()
}

fn normalized_host(host: &str, https: bool) -> String {
    let mut h = host.trim().to_ascii_lowercase();
    let default_port = if https { ":443" } else { ":80" };
    if let Some(stripped) = h.strip_suffix(default_port) {
        h = stripped.to_owned();
    }
    h
}

fn url_authority(url: &Url) -> String {
    let host = url.host();
    let bracketed = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    if url.port() >= 0 {
        format!("{bracketed}:{}", url.port())
    } else {
        bracketed
    }
}

fn is_loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let bare = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    HostAddress::parse(bare).is_loopback()
}

fn parent_dir(path: &str) -> String {
    let clean = clean_path(path);
    match clean.rfind('/') {
        Some(0) => "/".to_owned(),
        Some(pos) => clean[..pos].to_owned(),
        None => ".".to_owned(),
    }
}

fn query_value(request: &Request, name: &str) -> Option<String> {
    let form = parse_form(request.query.as_bytes())?;
    form.into_iter().find(|(k, _)| k == name).map(|(_, v)| v)
}

/// Slices `text` starting at 1-based `line` for at most `limit` lines (`acp::textLines`).
pub fn text_lines(text: &str, line: i32, limit: i32) -> String {
    if line <= 1 && limit <= 0 {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut from = 0usize;
    let mut n = 1i32;
    while n < line {
        match bytes[from..].iter().position(|&b| b == b'\n') {
            Some(pos) => {
                from += pos + 1;
                n += 1;
            }
            None => return String::new(),
        }
    }
    if limit <= 0 {
        return text[from..].to_owned();
    }
    let mut end = from;
    for _ in 0..limit {
        match bytes[end..].iter().position(|&b| b == b'\n') {
            Some(pos) => end += pos + 1,
            None => return text[from..].to_owned(),
        }
    }
    text[from..end].to_owned()
}

/// Keeps at most the last `limit` bytes of `output` without splitting a UTF-8 code point
/// (`acp::keepLast`), returning `(kept, truncated)`.
pub fn keep_last(output: &[u8], limit: usize) -> (Vec<u8>, bool) {
    if limit == 0 || output.len() <= limit {
        return (output.to_vec(), false);
    }
    let mut from = output.len() - limit;
    while from < output.len() && (output[from] & 0xC0) == 0x80 {
        from += 1;
    }
    (output[from..].to_vec(), true)
}

/// Splits a shell command line into `(program, args...)` following `QProcess::splitCommand`
/// quoting rules.
pub fn split_command(command: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut in_quotes = false;
    let chars: Vec<char> = command.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if in_quotes {
            if c == '"' {
                if i + 1 < chars.len() && chars[i + 1] == '"' {
                    current.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
            } else if c == '\\' && i + 1 < chars.len() && chars[i + 1] == '"' {
                current.push('"');
                i += 2;
                continue;
            } else {
                current.push(c);
            }
        } else if is_space(c) {
            if in_token {
                args.push(std::mem::take(&mut current));
                in_token = false;
            }
        } else if c == '"' {
            in_quotes = true;
            in_token = true;
        } else {
            current.push(c);
            in_token = true;
        }
        i += 1;
    }
    if in_token {
        args.push(current);
    }
    args
}

// ---- Agents -------------------------------------------------------------------------------------

/// One AI agent that `acp serve` offers to paired devices.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostAgent {
    pub id: String,
    pub name: String,
    pub command: String,
}

/// Built-in presets accepted by `--agent antigravity|claude|codex|gemini|opencode`.
pub fn agent_preset(id: &str) -> Option<HostAgent> {
    match id {
        "antigravity" | "agy" => Some(HostAgent {
            id: "antigravity".to_owned(),
            name: "Antigravity".to_owned(),
            command: "agy acp".to_owned(),
        }),
        "claude" => Some(HostAgent {
            id: "claude".to_owned(),
            name: "Claude Code".to_owned(),
            command: "npx -y @agentclientprotocol/claude-agent-acp".to_owned(),
        }),
        "codex" => Some(HostAgent {
            id: "codex".to_owned(),
            name: "Codex".to_owned(),
            command: "npx -y @agentclientprotocol/codex-acp".to_owned(),
        }),
        "gemini" => Some(HostAgent {
            id: "gemini".to_owned(),
            name: "Gemini CLI".to_owned(),
            command: "npx -y @google/gemini-cli --acp".to_owned(),
        }),
        "opencode" => Some(HostAgent {
            id: "opencode".to_owned(),
            name: "OpenCode".to_owned(),
            command: "npx -y opencode-ai acp".to_owned(),
        }),
        _ => None,
    }
}

/// The longest id of an agent, as the desktop app allows it.
const MAX_AGENT_ID_LENGTH: usize = 64;

fn valid_agent_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_AGENT_ID_LENGTH
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Parses one `--agent` specification (`claude`, `claude=/path/to/bin`, `id:Display Name=cmd ...`).
pub fn parse_host_agent(spec: &str) -> Result<HostAgent, String> {
    let s = spec.trim();
    let (head_raw, command) = match s.find('=') {
        Some(eq) => (s[..eq].trim(), s[eq + 1..].trim()),
        None => (s, ""),
    };
    let (id, name) = match head_raw.find(':') {
        Some(colon) => (head_raw[..colon].trim(), head_raw[colon + 1..].trim()),
        None => (head_raw, ""),
    };
    host_agent(id, name, command)
}

/// An agent of its fields: without a command the preset of that id, without a name the preset's
/// or the id. The error never holds the command, which may have a key among its arguments.
fn host_agent(id: &str, name: &str, command: &str) -> Result<HostAgent, String> {
    let (id, name, command) = (id.trim(), name.trim(), command.trim());
    if !valid_agent_id(id) {
        return Err(format!(
            "an agent's id is letters, digits, \"-\" and \"_\" ({MAX_AGENT_ID_LENGTH} at most): {id}"
        ));
    }
    let known = agent_preset(id);
    if command.is_empty() {
        let mut known = known.ok_or_else(|| {
            format!(
                "no command for the agent {id} (id=command, or one of antigravity, claude, codex, gemini, opencode)"
            )
        })?;
        if !name.is_empty() {
            known.name = name.to_owned();
        }
        return Ok(known);
    }
    if split_command(command).is_empty() {
        return Err(format!("the agent {id} has no command"));
    }
    let display = if !name.is_empty() {
        name.to_owned()
    } else {
        known.map_or_else(|| id.to_owned(), |k| k.name)
    };
    Ok(HostAgent {
        id: id.to_owned(),
        name: display,
        command: command.to_owned(),
    })
}

/// The file name of a command's program, without its folder and arguments: all that logs and
/// paired devices are told of a command.
pub fn command_program_name(command: &str) -> String {
    let program = split_command(command)
        .into_iter()
        .next()
        .unwrap_or_default();
    program_file_name(&program).to_owned()
}

/// The last part of a program's path, whichever separator it has.
pub fn program_file_name(program: &str) -> &str {
    program.rsplit(['/', '\\']).next().unwrap_or(program)
}

/// The agents of `--agent`: specifications separated by `;`.
pub fn parse_host_agents(specs: &str) -> Result<Vec<HostAgent>, String> {
    specs
        .split(';')
        .filter(|spec| !spec.trim().is_empty())
        .map(parse_host_agent)
        .collect()
}

/// The agents of the `--agents` file, a JSON list of `{id, name, command}`. An error names the
/// file and the entry's place, never what the entry holds.
fn parse_agents_file(file: &str, raw: &[u8]) -> Result<Vec<HostAgent>, String> {
    if raw.len() > MAX_AGENTS_FILE_BYTES {
        return Err(format!(
            "{file} is larger than {MAX_AGENTS_FILE_BYTES} bytes"
        ));
    }
    let Ok(Value::Array(list)) = parse(raw) else {
        return Err(format!(
            "{file} is no JSON list of agents ([{{id, name, command}}])"
        ));
    };
    let mut out = Vec::with_capacity(list.len());
    for (i, v) in list.into_iter().enumerate() {
        let o = v.to_object();
        let field = |key: &str| o.value(key).to_qstring();
        out.push(
            host_agent(&field("id"), &field("name"), &field("command")).map_err(|_| {
                format!(
                    "{file}: entry {} needs an id (letters, digits, \"-\" and \"_\", {MAX_AGENT_ID_LENGTH} at most) and a command",
                    i + 1
                )
            })?,
        );
    }
    Ok(out)
}

fn read_agents_file(file: &str, fs: &dyn StateFs) -> Result<Vec<u8>, String> {
    fs.read(file)
        .map_err(|e| format!("cannot read {file}: {e}"))
}

/// The agents of the `file`, then the `inline` ones of `--agent`. An id given twice is an error,
/// which names the file's entry if it is one of those.
fn with_inline_agents(
    file: &str,
    mut agents: Vec<HostAgent>,
    inline: &[HostAgent],
) -> Result<Vec<HostAgent>, String> {
    let mut ids = BTreeSet::new();
    if let Some(twice) = inline.iter().find(|a| !ids.insert(a.id.as_str())) {
        return Err(format!("the agent {} is given twice", twice.id));
    }
    if let Some(at) = agents.iter().position(|a| !ids.insert(a.id.as_str())) {
        return Err(format!(
            "{file}: entry {} has the id of another agent",
            at + 1
        ));
    }
    agents.extend_from_slice(inline);
    Ok(agents)
}

/// The agents of `--agents` (`file`, empty for none) and `--agent` (`inline`) together.
pub fn load_host_agents(
    file: &str,
    inline: &[HostAgent],
    fs: &dyn StateFs,
) -> Result<Vec<HostAgent>, String> {
    let listed = if file.is_empty() {
        Vec::new()
    } else {
        parse_agents_file(file, &read_agents_file(file, fs)?)?
    };
    with_inline_agents(file, listed, inline)
}

/// The agents a running server offers: those of `--agent` and those of the `--agents` file, which
/// is read again when its size or time changes. A file that is gone or broken leaves the last
/// good list.
pub struct HostAgentsStore {
    path: String,
    inline: Vec<HostAgent>,
    fs: FsHandle,
    agents: Vec<HostAgent>,
    /// Time and size of the file as last read.
    seen: Option<(Option<i64>, Option<u64>)>,
    /// What was last said of a file that could not be used.
    problem: String,
}

impl fmt::Debug for HostAgentsStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostAgentsStore")
            .field("path", &self.path)
            .field("agents", &self.agents.len())
            .finish()
    }
}

impl HostAgentsStore {
    /// `path` may be empty: then there are only the `inline` agents.
    pub fn new(path: impl Into<String>, inline: Vec<HostAgent>, fs: FsHandle) -> Self {
        Self {
            path: path.into(),
            agents: inline.clone(),
            inline,
            fs,
            seen: None,
            problem: String::new(),
        }
    }

    fn stamp(&self) -> Option<(Option<i64>, Option<u64>)> {
        let fs = self.fs.borrow();
        fs.exists(&self.path)
            .then(|| (fs.modified_ms(&self.path), fs.file_size(&self.path)))
    }

    /// Reads the agents for the start of the server, which a file that cannot be used refuses.
    pub fn load(&mut self) -> Result<(), String> {
        let stamp = self.stamp();
        self.agents = load_host_agents(&self.path, &self.inline, &*self.fs.borrow())?;
        self.seen = stamp;
        Ok(())
    }

    /// Reads the file again if it changed; returns what the log should say of it.
    pub fn refresh(&mut self) -> Option<String> {
        if self.path.is_empty() {
            return None;
        }
        let stamp = self.stamp();
        if stamp.is_none() {
            self.seen = None;
            let gone = format!("{} is not there", self.path);
            return self.keep(gone);
        }
        if stamp == self.seen {
            return None;
        }
        let read = read_agents_file(&self.path, &*self.fs.borrow());
        let raw = match read {
            Ok(raw) => raw,
            // Tried again the next time: its time and size need not change until it can be read.
            Err(why) => return self.keep(why),
        };
        self.seen = stamp;
        let loaded = parse_agents_file(&self.path, &raw)
            .and_then(|listed| with_inline_agents(&self.path, listed, &self.inline));
        match loaded {
            Ok(agents) => {
                self.problem.clear();
                let changed = agents != self.agents;
                self.agents = agents;
                changed.then(|| format!("agents: {}", self.agents.len()))
            }
            Err(why) => self.keep(why),
        }
    }

    fn keep(&mut self, why: String) -> Option<String> {
        if why == self.problem {
            return None;
        }
        let line = format!("the agents stay as they were: {why}");
        self.problem = why;
        Some(line)
    }

    pub fn agents(&self) -> &[HostAgent] {
        &self.agents
    }
}

// ---- Pairing codes, tokens, QR code -------------------------------------------------------------

/// Generates an 8-character pairing code from [`CODE_ALPHABET`] (no `0/O/1/I/L`).
pub fn new_pairing_code() -> String {
    random_string(PAIRING_CODE_LENGTH)
}

/// Formats an 8-character code as `XXXX-XXXX`.
pub fn format_pairing_code(code: &str) -> String {
    if code.len() == PAIRING_CODE_LENGTH {
        format!("{}-{}", &code[..4], &code[4..])
    } else {
        code.to_owned()
    }
}

fn encode_automation_value(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(value.len());
    for &b in value.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/');
        if unreserved {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from((b >> 4) & 0x0f)]));
            out.push(char::from(HEX[usize::from(b & 0x0f)]));
        }
    }
    out
}

/// Builds the `brulion://pair?url=...&code=...` URI matching `automation::buildUri`.
pub fn pairing_link(url: &str, code: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    format!(
        "brulion://pair?url={}&code={}",
        encode_automation_value(url),
        encode_automation_value(code)
    )
}

/// Renders `text` as a UTF-8 half-block QR code suitable for dark terminals.
pub fn terminal_qr_code(text: &str) -> String {
    let Some(code) = qr_encode(text) else {
        return String::new();
    };
    let q = QUIET_ZONE;
    let size = code.size + 2 * q;
    let light = |x: i32, y: i32| -> bool { y >= size || !code.dark(x - q, y - q) };
    let mut out = String::new();
    let mut y = 0;
    while y < size {
        for x in 0..size {
            let top = light(x, y);
            let bottom = light(x, y + 1);
            out.push(match (top, bottom) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        out.push('\n');
        y += 2;
    }
    out
}

/// Generates a device bearer token (`bat_` + unpadded base64url of 32 random bytes).
pub fn new_device_token() -> String {
    format!("bat_{}", base64url(&random_bytes(32)))
}

/// Lowercase 64-character hex SHA-256 hash of `secret`.
pub fn secret_hash(secret: &str) -> String {
    let digest = sha256(secret.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

// ---- Persistent state file (`acp-remote.json`) --------------------------------------------------

/// One paired device stored in `acp-remote.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    /// SHA-256 hex (64 lowercase chars) of its bearer token.
    pub token_hash: String,
    pub created_ms: Option<i64>,
    pub last_used_ms: Option<i64>,
    pub scopes: Scopes,
}

impl Default for PairedDevice {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            token_hash: String::new(),
            created_ms: None,
            last_used_ms: None,
            scopes: Scopes::ALL,
        }
    }
}

/// Contents of `acp-remote.json` (format `"brulion-acp-host"`, version `1`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostState {
    pub devices: Vec<PairedDevice>,
    pub pairing_hash: String,
    pub pairing_expires_ms: Option<i64>,
    pub pairing_attempts: i32,
    pub public_url: String,
}

impl HostState {
    pub fn to_json(&self) -> Object {
        let mut list = Vec::with_capacity(self.devices.len());
        for d in &self.devices {
            let mut o = Object::new();
            o.insert("id", d.id.as_str());
            o.insert("name", d.name.as_str());
            o.insert("tokenHash", d.token_hash.as_str());
            o.insert("created", time_text_opt(d.created_ms));
            o.insert("lastUsed", time_text_opt(d.last_used_ms));
            o.insert("scopes", string_array(&scope_names(d.scopes)));
            list.push(Value::Object(o));
        }
        let mut o = Object::new();
        o.insert("format", "brulion-acp-host");
        o.insert("version", 1);
        o.insert("devices", Value::Array(list));
        if !self.pairing_hash.is_empty() {
            let mut p = Object::new();
            p.insert("hash", self.pairing_hash.as_str());
            p.insert("expires", time_text_opt(self.pairing_expires_ms));
            p.insert("attempts", self.pairing_attempts);
            o.insert("pairing", p);
        }
        if !self.public_url.is_empty() {
            o.insert("publicUrl", self.public_url.as_str());
        }
        o
    }

    pub fn from_json(o: &Object) -> Self {
        let mut s = Self::default();
        for v in o.value("devices").items() {
            let d = v.to_object();
            let scopes = if d.contains_key("scopes") {
                let names: Vec<String> = d
                    .value("scopes")
                    .items()
                    .iter()
                    .map(Value::to_qstring)
                    .collect();
                scopes_from(&names).unwrap_or(Scopes::NONE)
            } else {
                Scopes::ALL
            };
            let device = PairedDevice {
                id: d.value("id").to_qstring(),
                name: d.value("name").to_qstring(),
                token_hash: d.value("tokenHash").to_qstring(),
                created_ms: time_of_val(d.value("created")),
                last_used_ms: time_of_val(d.value("lastUsed")),
                scopes,
            };
            if !device.id.is_empty() && device.token_hash.len() == 64 {
                s.devices.push(device);
            }
        }
        let pairing = o.value("pairing").to_object();
        s.pairing_hash = pairing.value("hash").to_qstring();
        s.pairing_expires_ms = time_of_val(pairing.value("expires"));
        s.pairing_attempts = pairing.value("attempts").to_int();
        s.public_url = o.value("publicUrl").to_qstring();
        s
    }
}

/// Persistent store for `acp-remote.json`, backed by [`FsHandle`].
pub struct HostStateStore {
    path: String,
    fs: FsHandle,
    state: HostState,
    modified_ms: Option<i64>,
    size: Option<u64>,
}

impl fmt::Debug for HostStateStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostStateStore")
            .field("path", &self.path)
            .field("devices", &self.state.devices.len())
            .finish()
    }
}

impl HostStateStore {
    pub fn new(path: impl Into<String>, fs: FsHandle) -> Self {
        Self {
            path: path.into(),
            fs,
            state: HostState::default(),
            modified_ms: None,
            size: None,
        }
    }

    pub fn with_std_fs(path: impl Into<String>) -> Self {
        Self::new(path, std_fs())
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn state(&self) -> &HostState {
        &self.state
    }

    pub fn load(&mut self) -> Result<(), String> {
        let fs = self.fs.borrow();
        if !fs.exists(&self.path) {
            self.state = HostState::default();
            self.modified_ms = None;
            self.size = None;
            return Ok(());
        }
        let bytes = fs.read(&self.path)?;
        let slice = if bytes.len() > MAX_STATE_FILE_BYTES {
            &bytes[..MAX_STATE_FILE_BYTES]
        } else {
            &bytes
        };
        let Ok(Value::Object(obj)) = parse(slice) else {
            return Err("not a state file of brulion-cli acp serve".to_owned());
        };
        if obj.value("format").as_str() != Some("brulion-acp-host") {
            return Err("not a state file of brulion-cli acp serve".to_owned());
        }
        self.state = HostState::from_json(&obj);
        self.modified_ms = fs.modified_ms(&self.path);
        self.size = fs.file_size(&self.path);
        Ok(())
    }

    pub fn refresh(&mut self) -> Result<(), String> {
        let (exists, modified, size) = {
            let fs = self.fs.borrow();
            (
                fs.exists(&self.path),
                fs.modified_ms(&self.path),
                fs.file_size(&self.path),
            )
        };
        if exists && modified == self.modified_ms && size == self.size {
            return Ok(());
        }
        if !exists && self.size.is_none() {
            return Ok(());
        }
        self.load()
    }

    pub fn update<F>(&mut self, change: F) -> Result<(), String>
    where
        F: FnOnce(&mut HostState) -> bool,
    {
        self.load()?;
        let mut next = self.state.clone();
        if !change(&mut next) {
            return Ok(());
        }
        let json = to_json(&Value::Object(next.to_json()), JsonFormat::Indented);
        self.fs
            .borrow_mut()
            .write_private_atomic(&self.path, json.as_bytes())?;
        self.load()
    }
}

// ---- Message rewriting & path safety ------------------------------------------------------------

/// The MCP server entry for Brulion's tools (`--vault <root>` or `--no-notes` for Code threads).
pub fn tools_server(program: &str, root: &str) -> Object {
    let args = if root.is_empty() {
        vec![Value::from("mcp"), Value::from("--no-notes")]
    } else {
        vec![
            Value::from("mcp"),
            Value::from("--vault"),
            Value::from(root),
        ]
    };
    let mut o = Object::new();
    o.insert("name", "brulion");
    o.insert("command", program);
    o.insert("args", Value::Array(args));
    o.insert("env", Value::Array(Vec::new()));
    o
}

/// Rewrites a JSON-RPC message coming from a device before forwarding it to the agent.
/// Returns `None` if `message` is not a valid JSON-RPC 2.0 request/notification/response.
pub fn rewrite_for_agent(message: &Object, root: &str, mcp_servers: &[Value]) -> Option<Object> {
    if message.value("jsonrpc").as_str() != Some("2.0") {
        return None;
    }
    let method = message.value("method").to_qstring();
    if method.is_empty() && !message.contains_key("id") {
        return None;
    }
    let mut out = message.clone();
    if method == "initialize" {
        let mut params = out.value("params").to_object();
        let mut capabilities = params.value("clientCapabilities").to_object();
        let mut fs = Object::new();
        fs.insert("readTextFile", true);
        fs.insert("writeTextFile", true);
        capabilities.insert("fs", fs);
        capabilities.insert("terminal", true);
        params.insert("clientCapabilities", capabilities);
        out.insert("params", params);
    } else if matches!(
        method.as_str(),
        "session/new" | "session/load" | "session/resume"
    ) {
        let mut params = out.value("params").to_object();
        params.insert("cwd", root);
        params.insert("mcpServers", Value::Array(mcp_servers.to_vec()));
        out.insert("params", params);
    }
    Some(out)
}

/// True when `message` is an agent JSON-RPC request that `acp serve` answers itself (`fs/*`,
/// `terminal/*`).
pub fn served_here(message: &Object) -> bool {
    if !message.contains_key("id") {
        return false;
    }
    let method = message.value("method").to_qstring();
    method.starts_with("fs/") || method.starts_with("terminal/")
}

/// Resolves `file` inside project `folder` using `fs`, rejecting escapes, symlinks out of
/// `folder`, and writes to `folder` itself or `.git`. Returns `""` when refused.
pub fn code_file_path_with(fs: &dyn StateFs, folder: &str, file: &str, write: bool) -> String {
    if folder.is_empty()
        || file.is_empty()
        || file.contains('\0')
        || utf16_len(file) > MAX_REMOTE_PATH_CHARS
    {
        return String::new();
    }
    let folder_clean = clean_path(folder);
    let combined = if file.starts_with('/') {
        file.to_owned()
    } else {
        dir_file_path(&folder_clean, file)
    };
    let full = clean_path(&combined);
    let prefix = if folder_clean.ends_with('/') {
        folder_clean.clone()
    } else {
        format!("{folder_clean}/")
    };
    if full != folder_clean && !full.starts_with(&prefix) {
        return String::new();
    }
    // Check nearest existing ancestor's canonical path so symlinks out of `folder` are rejected.
    let mut probe = full.clone();
    while !fs.exists(&probe) && !fs.is_symlink(&probe) {
        let parent = parent_dir(&probe);
        if parent == probe {
            break;
        }
        probe = parent;
    }
    let Some(real) = fs.canonicalize(&probe) else {
        return String::new();
    };
    let real_folder = fs
        .canonicalize(&folder_clean)
        .unwrap_or_else(|| folder_clean.clone());
    let real_prefix = if real_folder.ends_with('/') {
        real_folder.clone()
    } else {
        format!("{real_folder}/")
    };
    if real != real_folder && !real.starts_with(&real_prefix) {
        return String::new();
    }
    if write {
        if full == folder_clean {
            return String::new();
        }
        let rest = full.strip_prefix(&prefix).unwrap_or("");
        let first = rest.split('/').next().unwrap_or("");
        if eq_ignoring_case(first, ".git") {
            return String::new();
        }
    }
    full
}

/// Convenience wrapper over [`code_file_path_with`] using the real OS filesystem.
pub fn code_file_path(folder: &str, file: &str, write: bool) -> String {
    code_file_path_with(&crate::host::StdStateFs, folder, file, write)
}

// ---- Projects registry (`--projects`) -----------------------------------------------------------

/// Reads Code mode's `--projects` JSON file, refreshing automatically when size or mtime changes.
pub struct HostProjectsStore {
    path: String,
    fs: FsHandle,
    projects: Vec<HostProject>,
    modified_ms: Option<i64>,
    size: Option<u64>,
    loaded_once: bool,
    log: Option<LogSink>,
}

impl fmt::Debug for HostProjectsStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostProjectsStore")
            .field("path", &self.path)
            .field("projects", &self.projects.len())
            .finish()
    }
}

impl HostProjectsStore {
    pub fn new(path: impl Into<String>, fs: FsHandle) -> Self {
        Self {
            path: path.into(),
            fs,
            projects: Vec::new(),
            modified_ms: None,
            size: None,
            loaded_once: false,
            log: None,
        }
    }

    pub fn set_log(&mut self, sink: LogSink) {
        self.log = Some(sink);
    }

    fn say(&mut self, msg: &str) {
        if let Some(sink) = &mut self.log {
            sink(msg);
        }
    }

    pub fn refresh(&mut self) {
        let (exists, modified, size) = {
            let fs = self.fs.borrow();
            (
                fs.exists(&self.path),
                fs.modified_ms(&self.path),
                fs.file_size(&self.path),
            )
        };
        let eff_mod = if exists { modified } else { None };
        let eff_size = if exists { size } else { None };
        if self.loaded_once && eff_mod == self.modified_ms && eff_size == self.size {
            return;
        }
        self.loaded_once = true;
        self.modified_ms = eff_mod;
        self.size = eff_size;
        self.projects.clear();
        if !exists {
            let msg = format!("no projects: {} is not there", self.path);
            self.say(&msg);
            return;
        }
        let read_res = self.fs.borrow().read(&self.path);
        let bytes = match read_res {
            Ok(b) => b,
            Err(e) => {
                let msg = format!("no projects: {} not read ({e})", self.path);
                self.say(&msg);
                return;
            }
        };
        let slice = if bytes.len() > MAX_STATE_FILE_BYTES {
            &bytes[..MAX_STATE_FILE_BYTES]
        } else {
            &bytes
        };
        match parse_host_projects(slice) {
            Ok(list) => {
                let count = list.len();
                self.projects = list;
                self.say(&format!("projects: {count}"));
            }
            Err(err) => {
                let msg = format!("no projects: {} is {err}", self.path);
                self.say(&msg);
            }
        }
    }

    pub fn projects(&mut self) -> &[HostProject] {
        self.refresh();
        &self.projects
    }

    pub fn find(&mut self, id: &str) -> Option<HostProject> {
        self.refresh();
        self.projects.iter().find(|p| p.id == id).cloned()
    }
}

// ---- Kept turns ---------------------------------------------------------------------------------

/// Lifecycle state of a [`HostTurn`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HostTurnState {
    #[default]
    Running,
    Done,
    Failed,
}

/// Snapshot of an agent turn retained for a device that disconnected or polls `sessions/<id>/turn`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HostTurn {
    pub device: String,
    pub session: String,
    pub stream: String,
    pub prompt: String,
    pub id: String,
    pub state: HostTurnState,
    pub text: String,
    pub tools: Vec<String>,
    pub tool_titles: HashMap<String, String>,
    pub asking: bool,
    pub question: Object,
    pub checkpoint: String,
    pub checkpoint_at: String,
    pub stop_reason: String,
    pub error: String,
    pub started_ms: Option<i64>,
    pub ended_ms: Option<i64>,
}

impl HostTurn {
    pub fn to_json(&self) -> Object {
        let state_name = match self.state {
            HostTurnState::Running => "running",
            HostTurnState::Done => "done",
            HostTurnState::Failed => "failed",
        };
        let mut o = Object::new();
        o.insert("session", self.session.as_str());
        o.insert("turn", self.id.as_str());
        o.insert("state", state_name);
        o.insert("text", self.text.as_str());
        o.insert("tools", string_array(&self.tools));
        o.insert("asking", self.asking);
        o.insert("started", time_text_opt(self.started_ms));
        if !self.question.is_empty() {
            o.insert("question", self.question.clone());
        }
        if !self.checkpoint.is_empty() {
            let mut cp = Object::new();
            cp.insert("id", self.checkpoint.as_str());
            cp.insert("at", self.checkpoint_at.as_str());
            o.insert("checkpoint", cp);
        }
        if self.state == HostTurnState::Done {
            o.insert("stopReason", self.stop_reason.as_str());
        }
        if self.state == HostTurnState::Failed {
            o.insert("error", self.error.as_str());
        }
        if self.ended_ms.is_some() {
            o.insert("ended", time_text_opt(self.ended_ms));
        }
        o
    }
}

// ---- Narrow R7 seams ----------------------------------------------------------------------------

/// A running ACP agent child process owned by one stream.
pub trait AgentProcess {
    fn write_line(&mut self, bytes: &[u8]) -> bool;
    fn close_stdin(&mut self) {}
    fn terminate(&mut self);
    fn kill(&mut self);
    fn is_running(&self) -> bool;
}

/// Spawns ACP agent processes for streams.
pub trait AgentSpawner {
    fn spawn(
        &mut self,
        stream_id: &str,
        program: &str,
        args: &[String],
        cwd: &str,
    ) -> Result<Box<dyn AgentProcess>, String>;
}

/// Default [`AgentSpawner`] when no process spawner is wired.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoAgentSpawner;

impl AgentSpawner for NoAgentSpawner {
    fn spawn(
        &mut self,
        _stream_id: &str,
        program: &str,
        _args: &[String],
        _cwd: &str,
    ) -> Result<Box<dyn AgentProcess>, String> {
        Err(format!("cannot start {program}: no agent spawner"))
    }
}

/// A non-interactive command process spawned by an agent's `terminal/create` request.
pub trait CommandProcess {
    fn kill(&mut self);
    fn is_running(&self) -> bool;
}

/// Spawns non-interactive command processes for ACP `terminal/create`.
pub trait CommandSpawner {
    fn spawn(
        &mut self,
        stream_id: &str,
        terminal_id: &str,
        command: &str,
        args: &[String],
        cwd: &str,
        env: &[(String, String)],
    ) -> Result<Box<dyn CommandProcess>, String>;
}

/// Default [`CommandSpawner`] when no command spawner is wired.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoCommandSpawner;

impl CommandSpawner for NoCommandSpawner {
    fn spawn(
        &mut self,
        _stream_id: &str,
        _terminal_id: &str,
        command: &str,
        _args: &[String],
        _cwd: &str,
        _env: &[(String, String)],
    ) -> Result<Box<dyn CommandProcess>, String> {
        Err(format!("cannot run {command}: no command spawner"))
    }
}

/// Result of reading a notebook file via [`NotebookBackend`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotebookRead {
    pub exists: bool,
    pub text: String,
    pub byte_len: usize,
}

/// Narrow seam for reading and writing notebook notes (with history/locking in production).
pub trait NotebookBackend {
    fn read(&self, vault_path: &str) -> NotebookRead;
    /// Writes `content` to `vault_path`. Returns `Ok(true)` if modified, `Ok(false)` if unchanged.
    fn write(&mut self, vault_path: &str, content: &str) -> Result<bool, String>;
}

/// Simple filesystem-backed [`NotebookBackend`] over [`FsHandle`] and a vault root path.
pub struct FsNotebook {
    root: String,
    fs: FsHandle,
}

impl fmt::Debug for FsNotebook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FsNotebook")
            .field("root", &self.root)
            .finish()
    }
}

impl FsNotebook {
    pub fn new(root: impl Into<String>, fs: FsHandle) -> Self {
        Self {
            root: clean_path(&root.into()),
            fs,
        }
    }
}

impl NotebookBackend for FsNotebook {
    fn read(&self, vault_path: &str) -> NotebookRead {
        let full = dir_file_path(&self.root, vault_path);
        match self.fs.borrow().read(&full) {
            Ok(bytes) => {
                let byte_len = bytes.len();
                NotebookRead {
                    exists: true,
                    text: from_utf8(&bytes),
                    byte_len,
                }
            }
            Err(_) => NotebookRead::default(),
        }
    }

    fn write(&mut self, vault_path: &str, content: &str) -> Result<bool, String> {
        let full = dir_file_path(&self.root, vault_path);
        let prev = self.fs.borrow().read(&full).ok();
        let next = content.as_bytes();
        if prev.as_deref() == Some(next) {
            return Ok(false);
        }
        self.fs.borrow_mut().write_atomic(&full, next)?;
        Ok(true)
    }
}

/// Ticket for an asynchronous [`GitBackend`] operation.
pub type GitTicket = u64;

/// Synchronous-or-deferred return value of [`GitBackend`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitOp<T> {
    Ready(T),
    Pending(GitTicket),
}

/// Generic outcome of a git/gh command.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitOutcome {
    pub ok: bool,
    pub message: String,
    pub value: String,
    pub url: String,
}

/// Result of `git worktree list`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitWorktreeList {
    pub ok: bool,
    pub worktrees: Vec<Worktree>,
    pub error: String,
}

/// Result of `git branch`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitBranchList {
    pub ok: bool,
    pub branches: Vec<Branch>,
    pub error: String,
}

/// One changed file reported by `git status` or `changes_since`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFileChange {
    pub path: String,
    pub old_path: String,
    pub change: Change,
    pub additions: i32,
    pub deletions: i32,
    pub binary: bool,
}

/// Result of `git status` + diff stats.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitStatusReport {
    pub ok: bool,
    pub status: Status,
    pub changes: Vec<GitFileChange>,
    pub error: String,
}

/// Result of `changes_since`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitChangesReport {
    pub ok: bool,
    pub changes: Vec<GitFileChange>,
    pub error: String,
}

/// Input to [`GitBackend::file_texts`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitFileTextsRequest {
    pub path: String,
    pub old_path: String,
    pub base: String,
}

/// Result of [`GitBackend::file_texts`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitFileTexts {
    pub ok: bool,
    pub path: String,
    pub old_text: String,
    pub new_text: String,
    pub old_exists: bool,
    pub new_exists: bool,
    pub binary: bool,
    pub too_large: bool,
    pub error: String,
}

/// Result of [`GitBackend::repository`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitRepoInfo {
    pub is_repo: bool,
    pub bare: bool,
    pub top_level: String,
}

/// Input to [`GitBackend::commit`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitCommitRequest {
    pub message: String,
    pub mode: String,
    pub paths: Vec<String>,
    pub untracked: Vec<String>,
}

/// Input to [`GitBackend::create_pull_request`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitPullRequest {
    pub title: String,
    pub body: String,
    pub base: String,
    pub head: String,
    pub repo: String,
    pub draft: bool,
}

/// Result of [`GitBackend::restore`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitRestoreReport {
    pub ok: bool,
    pub restored: Vec<String>,
    pub removed: Vec<String>,
    pub kept: Vec<String>,
    pub error: String,
}

/// Narrow R7 seam for git/gh operations in Code mode projects.
pub trait GitBackend {
    fn new_checkpoint_id(&mut self) -> String {
        format!("cp-{}", random_string(12).to_ascii_lowercase())
    }

    fn checkpoint_ref(&self, id: &str) -> String {
        format!("refs/brulion/checkpoints/{id}")
    }

    /// Whether the repository has this local branch: a worktree removed leaves its own behind.
    fn has_branch(&self, _folder: &str, _branch: &str) -> bool {
        false
    }

    fn worktrees(&mut self, folder: &str) -> GitOp<GitWorktreeList>;
    fn add_worktree(
        &mut self,
        folder: &str,
        target: &str,
        branch: &str,
        base: &str,
    ) -> GitOp<GitOutcome>;
    fn origin_head(&mut self, folder: &str) -> GitOp<Option<String>>;
    fn branches(&mut self, folder: &str) -> GitOp<GitBranchList>;
    fn status(&mut self, folder: &str) -> GitOp<GitStatusReport>;
    fn changes_since(&mut self, folder: &str, since: &str) -> GitOp<GitChangesReport>;
    fn file_texts(&mut self, folder: &str, req: &GitFileTextsRequest) -> GitOp<GitFileTexts>;
    fn repository(&mut self, folder: &str) -> GitOp<GitRepoInfo>;
    fn commit(&mut self, folder: &str, req: &GitCommitRequest) -> GitOp<GitOutcome>;
    fn push(&mut self, folder: &str) -> GitOp<GitOutcome>;
    fn pull_request_target(&mut self, folder: &str, head: &str) -> GitOp<ForkTarget>;
    fn create_pull_request(&mut self, folder: &str, req: &GitPullRequest) -> GitOp<GitOutcome>;
    fn checkpoint(&mut self, folder: &str, id: &str) -> GitOp<GitOutcome>;
    fn drop_checkpoints(&mut self, folder: &str, ids: &[String]);
    fn restore(&mut self, folder: &str, id: &str) -> GitOp<GitRestoreReport>;
}

/// Default [`GitBackend`] reporting git unavailable.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoGitBackend;

impl GitBackend for NoGitBackend {
    fn worktrees(&mut self, _folder: &str) -> GitOp<GitWorktreeList> {
        GitOp::Ready(GitWorktreeList {
            ok: false,
            worktrees: Vec::new(),
            error: "git backend unavailable".to_owned(),
        })
    }

    fn add_worktree(
        &mut self,
        _folder: &str,
        _target: &str,
        _branch: &str,
        _base: &str,
    ) -> GitOp<GitOutcome> {
        GitOp::Ready(GitOutcome {
            ok: false,
            message: "git backend unavailable".to_owned(),
            ..GitOutcome::default()
        })
    }

    fn origin_head(&mut self, _folder: &str) -> GitOp<Option<String>> {
        GitOp::Ready(None)
    }

    fn branches(&mut self, _folder: &str) -> GitOp<GitBranchList> {
        GitOp::Ready(GitBranchList {
            ok: false,
            branches: Vec::new(),
            error: "git backend unavailable".to_owned(),
        })
    }

    fn status(&mut self, _folder: &str) -> GitOp<GitStatusReport> {
        GitOp::Ready(GitStatusReport {
            ok: false,
            error: "git backend unavailable".to_owned(),
            ..GitStatusReport::default()
        })
    }

    fn changes_since(&mut self, _folder: &str, _since: &str) -> GitOp<GitChangesReport> {
        GitOp::Ready(GitChangesReport {
            ok: false,
            changes: Vec::new(),
            error: "git backend unavailable".to_owned(),
        })
    }

    fn file_texts(&mut self, _folder: &str, _req: &GitFileTextsRequest) -> GitOp<GitFileTexts> {
        GitOp::Ready(GitFileTexts {
            ok: false,
            error: "git backend unavailable".to_owned(),
            ..GitFileTexts::default()
        })
    }

    fn repository(&mut self, _folder: &str) -> GitOp<GitRepoInfo> {
        GitOp::Ready(GitRepoInfo::default())
    }

    fn commit(&mut self, _folder: &str, _req: &GitCommitRequest) -> GitOp<GitOutcome> {
        GitOp::Ready(GitOutcome {
            ok: false,
            message: "git backend unavailable".to_owned(),
            ..GitOutcome::default()
        })
    }

    fn push(&mut self, _folder: &str) -> GitOp<GitOutcome> {
        GitOp::Ready(GitOutcome {
            ok: false,
            message: "git backend unavailable".to_owned(),
            ..GitOutcome::default()
        })
    }

    fn pull_request_target(&mut self, _folder: &str, _head: &str) -> GitOp<ForkTarget> {
        GitOp::Ready(ForkTarget::default())
    }

    fn create_pull_request(&mut self, _folder: &str, _req: &GitPullRequest) -> GitOp<GitOutcome> {
        GitOp::Ready(GitOutcome {
            ok: false,
            message: "git backend unavailable".to_owned(),
            ..GitOutcome::default()
        })
    }

    fn checkpoint(&mut self, _folder: &str, _id: &str) -> GitOp<GitOutcome> {
        GitOp::Ready(GitOutcome {
            ok: false,
            message: "git backend unavailable".to_owned(),
            ..GitOutcome::default()
        })
    }

    fn drop_checkpoints(&mut self, _folder: &str, _ids: &[String]) {}

    fn restore(&mut self, _folder: &str, _id: &str) -> GitOp<GitRestoreReport> {
        GitOp::Ready(GitRestoreReport {
            ok: false,
            error: "git backend unavailable".to_owned(),
            ..GitRestoreReport::default()
        })
    }
}

/// Ticket for an asynchronous pre-turn sync triggered by [`SyncHook::sync_before_turn`].
pub type SyncTicket = u64;

/// Narrow seam connecting [`AcpHost`] to [`crate::hostsync::HostSync`] (or a test double).
pub trait SyncHook {
    fn status(&self) -> Object;
    /// Triggers a sync before a turn starts. Returns `Some(ticket)` if the host should hold
    /// delivery until [`AcpHost::on_sync_done`] or `sync_before_turn_ms` elapses; `None` to
    /// proceed immediately.
    fn sync_before_turn(&mut self) -> Option<SyncTicket>;
    fn sync_after_turn(&mut self);
    fn changed(&mut self);
    /// Advances the sync's timers and takes the results of finished runs; returns the tickets of
    /// [`SyncHook::sync_before_turn`] whose sync ended (called from [`AcpHost::poll`]).
    fn poll(&mut self) -> Vec<SyncTicket> {
        Vec::new()
    }
}

/// Ticket for an asynchronous [`PairTrustChecker`] verdict.
pub type PairTrustTicket = u64;

/// Result of a [`PairTrustChecker`] lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairTrustOp {
    Ready(PairTrust),
    Pending(PairTrustTicket),
}

/// Callback checking whether a codeless `POST /acp/v1/pair` request is trusted (e.g. Tailnet).
pub type PairTrustChecker = Box<dyn FnMut(&Request) -> PairTrustOp>;

// ---- Options & transport actions ----------------------------------------------------------------

/// Configuration for [`AcpHost`], mirroring `brulion::cli::AcpHostOptions`.
#[derive(Debug, Clone)]
pub struct AcpHostOptions {
    pub address: HostAddress,
    pub port: u16,
    pub public_url: String,
    pub public_host: String,
    pub state_file: String,
    /// The agents of `--agent`, which stay as they are.
    pub agents: Vec<HostAgent>,
    /// The file of `--agents`, read again whenever it changes.
    pub agents_file: String,
    pub projects_file: String,
    pub tools: bool,
    pub tools_program: String,
    pub app_tools: bool,
    pub tunnel_key: String,
    pub app_socket: String,
    pub app_token: String,
    pub own_token: String,
    pub host_name: String,
    pub app_version: String,
    pub runtime_dir: String,
    pub scratch_root: String,
    pub max_app_calls: usize,
    pub app_call_timeout_ms: u64,
    pub max_chat_polls: usize,
    pub max_chat_polls_per_device: usize,
    pub allow_http: bool,
    pub tls_certificate: String,
    pub tls_key: String,
    pub allowed_hosts: Vec<String>,
    pub allowed_origins: Vec<String>,
    pub limits: ServerLimits,
    pub max_body_bytes: i64,
    pub max_streams: usize,
    pub max_streams_per_device: usize,
    pub max_buffer_bytes: usize,
    pub max_wait_seconds: i32,
    pub device_relay_seconds: i32,
    pub stream_idle_ms: i64,
    pub retired_turn_ms: i64,
    pub question_wait_ms: i64,
    pub maintenance_interval_ms: u64,
    pub sync_before_turn_ms: u64,
    pub max_checkpoints: usize,
}

impl Default for AcpHostOptions {
    fn default() -> Self {
        Self {
            address: HostAddress::parse("127.0.0.1"),
            port: DEFAULT_PORT,
            public_url: String::new(),
            public_host: String::new(),
            state_file: String::new(),
            agents: Vec::new(),
            agents_file: String::new(),
            projects_file: String::new(),
            tools: true,
            tools_program: String::new(),
            app_tools: true,
            tunnel_key: String::new(),
            app_socket: String::new(),
            app_token: String::new(),
            own_token: String::new(),
            host_name: "localhost".to_owned(),
            app_version: "0.0.0".to_owned(),
            runtime_dir: String::new(),
            scratch_root: String::new(),
            max_app_calls: 16,
            app_call_timeout_ms: 15_000,
            max_chat_polls: 32,
            max_chat_polls_per_device: 4,
            allow_http: false,
            tls_certificate: String::new(),
            tls_key: String::new(),
            allowed_hosts: Vec::new(),
            allowed_origins: Vec::new(),
            limits: ServerLimits::default(),
            max_body_bytes: 16 * 1024 * 1024,
            max_streams: 16,
            max_streams_per_device: 4,
            max_buffer_bytes: 32 * 1024 * 1024,
            max_wait_seconds: REMOTE_WAIT_SECONDS,
            device_relay_seconds: brulion_acp::INBOX_WAIT_SECONDS,
            stream_idle_ms: 30 * 60 * 1000,
            retired_turn_ms: 30 * 60 * 1000,
            question_wait_ms: 60 * 60 * 1000,
            maintenance_interval_ms: 10_000,
            sync_before_turn_ms: 15_000,
            max_checkpoints: 50,
        }
    }
}

/// Transport action emitted by [`AcpHost`] for the outer socket loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostTransportAction {
    Write { conn: ConnId, bytes: Vec<u8> },
    Close { conn: ConnId },
    Abort { conn: ConnId },
}

// ---- Internal server structures -----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct CodePlace {
    project: String,
    folder: String,
    branch: String,
}

struct CommandTerminal {
    process: Box<dyn CommandProcess>,
    output: Vec<u8>,
    limit: usize,
    truncated: bool,
    ended: bool,
    exit_code: Value,
    signal: String,
    waiting: Vec<Value>,
}

struct AskedQuestion {
    key: String,
    id: Value,
    session: String,
    params: Object,
    heard_ms: i64,
}

struct HeldMessage {
    message: Object,
    ticket: u64,
}

struct AppPending {
    reply: ControlReply,
    deadline: u64,
    method: String,
    path: String,
}

struct Stream {
    id: String,
    device: String,
    agent: HostAgent,
    process: Option<Box<dyn AgentProcess>>,
    partial: Vec<u8>,
    skipping: bool,
    errors: String,
    out: VecDeque<(i64, Object, usize)>,
    next_seq: i64,
    out_bytes: usize,
    received: i64,
    closed: bool,
    why: String,
    waiter: Option<(Reply, u64)>,
    last_seen_ms: i64,
    prompts: BTreeSet<String>,
    asked: Vec<AskedQuestion>,
    retired: bool,
    retired_why: String,
    retired_at_ms: i64,
    holding: bool,
    hold_deadline: Option<u64>,
    hold_sync_ticket: Option<SyncTicket>,
    held: VecDeque<HeldMessage>,
    code_sessions: HashMap<String, CodePlace>,
    pending_code: HashMap<String, CodePlace>,
    code_order: VecDeque<String>,
    checkpoints: HashMap<String, VecDeque<String>>,
    terminals: HashMap<String, CommandTerminal>,
    app: bool,
    app_calls: HashMap<String, AppPending>,
    app_grants: VecDeque<String>,
}

struct TurnWaiter {
    key: String,
    reply: Reply,
    deadline: u64,
}

#[derive(Debug, Clone)]
struct TunnelGrant {
    stream: String,
    handle: String,
    scope: String,
    client: String,
}

enum ChatCallKind {
    Live { poll_serial: u64 },
    Page { path: String },
    Start,
    Path { path: String },
    Flag { path: String, flag: String },
    Answer { path: String },
    Rename { path: String, title: String },
}

struct PendingChatCall {
    reply: Reply,
    kind: ChatCallKind,
    /// The call as an app that knows no message ids takes it: asked so if it refuses the id.
    without_id: Option<(String, Object)>,
}

struct ChatPoll {
    device: String,
    reply: Reply,
}

struct PendingPairTrust {
    reply: Reply,
    name: String,
    peer: String,
}

enum PlaceContinuation {
    CodeSession {
        stream_id: String,
        ticket: u64,
        message: Object,
        app_asked: Option<AppSession>,
        notes_asked: Option<bool>,
    },
    OpenTerminal {
        device_id: String,
        open: RemoteTerminalOpen,
        reply: Reply,
    },
    Branches {
        reply: Reply,
    },
    Changes {
        reply: Reply,
        since: String,
    },
    Diff {
        reply: Reply,
        since: String,
        path: String,
        old_path: String,
    },
    Git {
        reply: Reply,
        request: Box<RemoteGitRequest>,
    },
}

struct PendingCheckpoint {
    stream_id: String,
    device: String,
    ticket: u64,
    session: String,
    turn: String,
    id: String,
    place: CodePlace,
    prompt: String,
}

enum PendingGit {
    WorktreesCheck {
        place: CodePlace,
        worktree_label: String,
        cont: Box<PlaceContinuation>,
    },
    AddWorktree {
        reply: Reply,
        folder: String,
        branch: String,
        ask: Option<WorktreeAsk>,
    },
    OriginHead {
        reply: Reply,
        folder: String,
    },
    Branches {
        reply: Reply,
        origin_head: String,
    },
    ChangesStatus {
        reply: Reply,
    },
    ChangesSince {
        reply: Reply,
    },
    FileTexts {
        reply: Reply,
    },
    RepoForGit {
        reply: Reply,
        request: Box<RemoteGitRequest>,
    },
    CommitStatus {
        reply: Reply,
        top: String,
        request: Box<RemoteGitRequest>,
    },
    CommitDone {
        reply: Reply,
        branch: String,
    },
    PushDone {
        reply: Reply,
        top: String,
    },
    PushStatus {
        reply: Reply,
        message: String,
    },
    PrPushDone {
        reply: Reply,
        top: String,
        request: Box<RemoteGitRequest>,
    },
    PrStatus {
        reply: Reply,
        top: String,
        request: Box<RemoteGitRequest>,
    },
    PrForkTarget {
        reply: Reply,
        top: String,
        head: String,
        request: Box<RemoteGitRequest>,
    },
    PrCreated {
        reply: Reply,
        head: String,
    },
    RestoreDone {
        reply: Reply,
    },
    Checkpoint(Box<PendingCheckpoint>),
}

// ---- AcpHost ------------------------------------------------------------------------------------

/// Pure-Rust ACP remote host server (`brulion-cli acp serve`).
pub struct AcpHost {
    root: String,
    options: AcpHostOptions,
    fs: FsHandle,
    clock: ClockHandle,
    notebook: Box<dyn NotebookBackend>,
    spawner: Box<dyn AgentSpawner>,
    commands: Box<dyn CommandSpawner>,
    git: Box<dyn GitBackend>,
    tls_loader: Option<Box<dyn TlsLoader>>,
    sync: Option<Box<dyn SyncHook>>,
    pair_trust: Option<PairTrustChecker>,
    log: Option<LogSink>,

    http: HttpServer,
    port: u16,
    public_url: String,
    base_path: String,
    hosts: Vec<String>,
    origins: Vec<String>,
    mcp_servers: Vec<Value>,

    store: Option<HostStateStore>,
    agents: HostAgentsStore,
    projects: Option<HostProjectsStore>,
    terminals: AcpTerminals,
    devices: AcpDevices,

    tunnel: Option<ControlServer>,
    tunnel_key: String,
    tunnel_prefix: String,
    tunnel_grants: HashMap<String, TunnelGrant>,
    tunnel_actions: Vec<IpcServerAction>,
    next_app_call: u64,

    app: Option<AsyncControlClient>,
    app_calls: HashMap<CallId, PendingChatCall>,
    worktree_asks: WorktreeAsks,
    chat_polls: HashMap<u64, ChatPoll>,
    next_poll: u64,
    app_actions: Vec<ClientAction>,

    streams: BTreeMap<String, Stream>,
    turns: BTreeMap<String, HostTurn>,
    turn_waiters: Vec<TurnWaiter>,
    pair_tries: VecDeque<i64>,
    pending_pair_trust: HashMap<PairTrustTicket, PendingPairTrust>,
    pending_git: HashMap<GitTicket, PendingGit>,
    pending_removals: Vec<String>,

    next_terminal: u64,
    next_ticket: u64,
    next_maintenance: Option<u64>,
    cert_modified_ms: Option<i64>,
    key_modified_ms: Option<i64>,

    reply_cors: HashMap<Reply, Headers>,
    transport_actions: Vec<HostTransportAction>,
}

impl fmt::Debug for AcpHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpHost")
            .field("root", &self.root)
            .field("public_url", &self.public_url)
            .field("port", &self.port)
            .field("streams", &self.streams.len())
            .field("turns", &self.turns.len())
            .finish()
    }
}

impl AcpHost {
    /// Creates a new unstarted host for notebook `vault_root`.
    pub fn new(
        vault_root: impl Into<String>,
        options: AcpHostOptions,
        fs: FsHandle,
        clock: ClockHandle,
    ) -> Self {
        let root = clean_path(&vault_root.into());
        let devices_dir = if options.state_file.is_empty() {
            String::new()
        } else {
            dir_file_path(&parent_dir(&options.state_file), "acp-devices")
        };
        let mut terminals = AcpTerminals::new(Box::new(UnavailablePtyFactory), clock.clone());
        terminals.set_max_wait_seconds(options.max_wait_seconds);
        let mut devices = AcpDevices::new(devices_dir, fs.clone(), clock.clone());
        devices.set_relay_wait_seconds(options.device_relay_seconds);
        let notebook = Box::new(FsNotebook::new(root.clone(), fs.clone()));
        let http = HttpServer::new(options.limits);
        let agents = HostAgentsStore::new(
            options.agents_file.as_str(),
            options.agents.clone(),
            fs.clone(),
        );
        Self {
            root,
            options,
            fs,
            clock,
            notebook,
            spawner: Box::new(NoAgentSpawner),
            commands: Box::new(NoCommandSpawner),
            git: Box::new(NoGitBackend),
            tls_loader: None,
            sync: None,
            pair_trust: None,
            log: None,
            http,
            port: 0,
            public_url: String::new(),
            base_path: String::new(),
            hosts: Vec::new(),
            origins: Vec::new(),
            mcp_servers: Vec::new(),
            store: None,
            agents,
            projects: None,
            terminals,
            devices,
            tunnel: None,
            tunnel_key: String::new(),
            tunnel_prefix: String::new(),
            tunnel_grants: HashMap::new(),
            tunnel_actions: Vec::new(),
            next_app_call: 1,
            app: None,
            app_calls: HashMap::new(),
            worktree_asks: WorktreeAsks::default(),
            chat_polls: HashMap::new(),
            next_poll: 1,
            app_actions: Vec::new(),
            streams: BTreeMap::new(),
            turns: BTreeMap::new(),
            turn_waiters: Vec::new(),
            pair_tries: VecDeque::new(),
            pending_pair_trust: HashMap::new(),
            pending_git: HashMap::new(),
            pending_removals: Vec::new(),
            next_terminal: 1,
            next_ticket: 1,
            next_maintenance: None,
            cert_modified_ms: None,
            key_modified_ms: None,
            reply_cors: HashMap::new(),
            transport_actions: Vec::new(),
        }
    }

    pub fn set_log(&mut self, sink: LogSink) {
        self.log = Some(sink);
    }

    pub fn set_notebook(&mut self, notebook: Box<dyn NotebookBackend>) {
        self.notebook = notebook;
    }

    pub fn set_agent_spawner(&mut self, spawner: Box<dyn AgentSpawner>) {
        self.spawner = spawner;
    }

    pub fn set_command_spawner(&mut self, spawner: Box<dyn CommandSpawner>) {
        self.commands = spawner;
    }

    pub fn set_pty_factory(&mut self, factory: Box<dyn PtyFactory>) {
        let mut terminals = AcpTerminals::new(factory, self.clock.clone());
        terminals.set_max_wait_seconds(self.options.max_wait_seconds);
        self.terminals = terminals;
    }

    pub fn set_git(&mut self, git: Box<dyn GitBackend>) {
        self.git = git;
    }

    pub fn set_tls_loader(&mut self, loader: Box<dyn TlsLoader>) {
        self.tls_loader = Some(loader);
    }

    pub fn set_sync(&mut self, sync: Option<Box<dyn SyncHook>>) {
        self.sync = sync;
    }

    pub fn set_pair_trust(&mut self, checker: PairTrustChecker) {
        self.pair_trust = Some(checker);
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn is_tls(&self) -> bool {
        self.http.is_tls()
    }

    pub fn public_url(&self) -> &str {
        &self.public_url
    }

    pub fn endpoint(&self) -> String {
        format!("{}/{REMOTE_API_PREFIX}", self.public_url)
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn tunnel_socket(&self) -> &str {
        if self.tunnel.is_some() {
            &self.tunnel_key
        } else {
            ""
        }
    }

    pub fn app_linked(&self) -> bool {
        self.app.as_ref().is_some_and(AsyncControlClient::is_ready)
    }

    pub fn stream_count(&self) -> usize {
        self.streams.len()
    }

    pub fn terminal_count(&self) -> usize {
        self.terminals.count()
    }

    pub fn turn(&self, device: &str, session: &str) -> Option<&HostTurn> {
        self.turns.get(&turn_key(device, session))
    }

    /// Validates options, initializes stores/tunnel/app link, and binds to `bound_port`.
    pub fn start(&mut self, bound_port: u16) -> Result<(), String> {
        let has_app_link =
            !self.options.app_socket.is_empty() && !self.options.app_token.is_empty();
        self.agents.load()?;
        if self.agents.agents().is_empty() && !has_app_link {
            return Err(tr!(
                "brulion::cli",
                "No agent: give one with --agent (or --agents)"
            ));
        }
        let tls = !self.options.tls_certificate.is_empty() || !self.options.tls_key.is_empty();
        if tls && (self.options.tls_certificate.is_empty() || self.options.tls_key.is_empty()) {
            return Err(tr!("brulion::cli", "--tls-cert and --tls-key go together"));
        }
        let any_address = self.options.address == HostAddress::parse("0.0.0.0")
            || self.options.address == HostAddress::parse("::");
        let mut public_url = self.options.public_url.trim().to_owned();
        if public_url.is_empty() && any_address {
            return Err(tr!(
                "brulion::cli",
                "--public-url is needed when the server listens on all addresses"
            ));
        }
        if tls {
            self.load_tls()?;
        }
        self.port = bound_port;
        if public_url.is_empty() {
            let host = if !self.options.public_host.is_empty() {
                self.options.public_host.clone()
            } else if self.options.address.protocol() == Protocol::IPv6 {
                format!("[{}]", self.options.address)
            } else {
                self.options.address.to_string()
            };
            let scheme = if tls { "https" } else { "http" };
            public_url = format!("{scheme}://{host}:{bound_port}");
        }
        let url = Url::parse(&public_url, ParsingMode::Strict);
        let url_host = url.host();
        let loopback_host = is_loopback_host(&url_host);
        let plain_allowed = loopback_host || is_tailnet_host(&url_host) || self.options.allow_http;
        if !url.is_valid()
            || url.host().is_empty()
            || !url.user_info_is_empty()
            || url.has_query()
            || url.has_fragment()
            || (url.scheme() != "https" && !(url.scheme() == "http" && plain_allowed))
        {
            return Err(tr!(
                "brulion::cli",
                "--public-url must be an https:// address (http:// only on this computer, in a tailnet or with --allow-http): %1",
                public_url
            ));
        }
        let mut path = url.path_fully_encoded();
        while path.ends_with('/') {
            path.pop();
        }
        self.base_path = path.clone();
        let mut base = url.clone();
        base.set_path_decoded(&percent_decoded(&path));
        let mut encoded = base.to_encoded();
        while encoded.ends_with('/') {
            encoded.pop();
        }
        self.public_url = encoded;

        let https = url.scheme() == "https";
        self.hosts.clear();
        self.hosts
            .push(normalized_host(&url_authority(&url), https));
        for loopback in ["localhost", "127.0.0.1", "[::1]"] {
            self.hosts.push(format!("{loopback}:{bound_port}"));
        }
        if !any_address {
            let addr = if self.options.address.protocol() == Protocol::IPv6 {
                format!("[{}]", self.options.address)
            } else {
                self.options.address.to_string()
            };
            self.hosts
                .push(format!("{}:{bound_port}", addr.to_ascii_lowercase()));
        }
        for h in &self.options.allowed_hosts {
            self.hosts.push(normalized_host(h, https));
        }
        self.origins.clear();
        for o in &self.options.allowed_origins {
            let parsed = Url::parse(o.trim(), ParsingMode::Strict);
            if !parsed.is_valid()
                || parsed.host().is_empty()
                || (parsed.scheme() != "https" && parsed.scheme() != "http")
            {
                return Err(tr!(
                    "brulion::cli",
                    "--allowed-origin takes the address of a site (https://notes.example.com): %1",
                    o
                ));
            }
            self.origins.push(origin_of(&parsed));
        }

        self.mcp_servers.clear();
        if self.options.tools && !self.options.tools_program.is_empty() {
            self.mcp_servers.push(Value::Object(tools_server(
                &self.options.tools_program,
                &self.root,
            )));
        }

        if !self.mcp_servers.is_empty() && self.options.app_tools {
            self.tunnel_prefix = random_string(8);
            let key = if !self.options.tunnel_key.is_empty() {
                self.options.tunnel_key.clone()
            } else {
                let name = format!("brulion-acp-{}", random_string(12).to_ascii_lowercase());
                if self.options.runtime_dir.is_empty() {
                    name
                } else {
                    dir_file_path(&self.options.runtime_dir, &name)
                }
            };
            let mut server = ControlServer::new();
            server.set_open(false);
            server.set_has_handler(true);
            self.tunnel = Some(server);
            self.tunnel_key = key;
        }

        if !self.options.app_socket.is_empty() && !self.options.app_token.is_empty() {
            let mut client = AsyncControlClient::new(
                &self.options.app_socket,
                &self.options.app_token,
                "agent sharing",
            );
            client.start(self.clock.monotonic_ms());
            self.app = Some(client);
            self.drain_app();
        }

        if !self.options.projects_file.is_empty() {
            let mut store = HostProjectsStore::new(&self.options.projects_file, self.fs.clone());
            let count = store.projects().len();
            if count > 0 {
                self.say(&format!("projects: {count}"));
            }
            self.projects = Some(store);
        }

        let mut store = HostStateStore::new(&self.options.state_file, self.fs.clone());
        let public = self.public_url.clone();
        store
            .update(|s| {
                if s.public_url == public {
                    return false;
                }
                s.public_url = public;
                true
            })
            .map_err(|e| {
                tr!(
                    "brulion::cli",
                    "Cannot write %1: %2",
                    self.options.state_file,
                    e
                )
            })?;
        self.store = Some(store);

        let now_mono = self.clock.monotonic_ms();
        self.next_maintenance = Some(now_mono.saturating_add(self.options.maintenance_interval_ms));
        Ok(())
    }

    // ---- Transport feeding ----------------------------------------------------------------------

    pub fn accept(&mut self, conn: ConnId, peer: HostAddress, peer_port: u16) {
        let now_mono = self.clock.monotonic_ms();
        self.http.accept(conn, peer, peer_port, now_mono);
        self.pump();
    }

    pub fn receive(&mut self, conn: ConnId, data: &[u8]) {
        let now_mono = self.clock.monotonic_ms();
        self.http.receive(conn, data, now_mono);
        self.pump();
    }

    pub fn disconnect(&mut self, conn: ConnId) {
        self.http.disconnect(conn);
        self.prune_dead_replies();
        self.pump();
    }

    pub fn take_actions(&mut self) -> Vec<HostTransportAction> {
        self.pump();
        std::mem::take(&mut self.transport_actions)
    }

    /// Drives timers across HTTP, streams, turns, terminals, devices, app link, and maintenance.
    pub fn poll(&mut self) {
        let now_mono = self.clock.monotonic_ms();
        self.http.poll(now_mono);
        self.terminals.poll();
        self.devices.poll();

        // Nextcloud sync: its timers, finished runs, and the turns waiting for them.
        let done_tickets = self.sync.as_mut().map(|s| s.poll()).unwrap_or_default();
        for ticket in done_tickets {
            self.on_sync_done(ticket);
        }

        // Stream long-poll waiters & sync hold deadlines.
        let due_waiters: Vec<String> = self
            .streams
            .iter()
            .filter(|(_, s)| s.waiter.is_some_and(|(_, d)| d <= now_mono))
            .map(|(id, _)| id.clone())
            .collect();
        for id in due_waiters {
            self.answer_waiter(&id);
        }

        let due_holds: Vec<String> = self
            .streams
            .iter()
            .filter(|(_, s)| s.holding && s.hold_deadline.is_some_and(|d| d <= now_mono))
            .map(|(id, _)| id.clone())
            .collect();
        for id in due_holds {
            self.say(&format!("{id}: the turn starts before the sync ended"));
            self.release_held(&id);
        }

        // App tunnel call timeouts.
        let mut timed_out_calls: Vec<(String, String)> = Vec::new();
        for (stream_id, s) in &self.streams {
            for (key, pending) in &s.app_calls {
                if pending.deadline <= now_mono {
                    timed_out_calls.push((stream_id.clone(), key.clone()));
                }
            }
        }
        for (stream_id, key) in timed_out_calls {
            self.app_call_timed_out(&stream_id, &key);
        }

        // Turn long-poll waiters.
        let mut remaining = Vec::with_capacity(self.turn_waiters.len());
        let mut due_turns = Vec::new();
        for w in std::mem::take(&mut self.turn_waiters) {
            if w.deadline <= now_mono {
                due_turns.push(w);
            } else {
                remaining.push(w);
            }
        }
        self.turn_waiters = remaining;
        for w in due_turns {
            if !self.http.is_reply_alive(w.reply) {
                continue;
            }
            let resp = match self.turns.get(&w.key) {
                Some(t) => Response::json(200, &t.to_json()),
                None => api_error(
                    404,
                    "no_turn",
                    "This computer knows no turn of that session",
                ),
            };
            self.send_reply(w.reply, resp);
        }

        // App chats client timers.
        if let Some(app) = &mut self.app {
            app.poll(now_mono);
        }
        self.drain_app();

        // Maintenance tick.
        if self.next_maintenance.is_some_and(|at| at <= now_mono) {
            self.next_maintenance =
                Some(now_mono.saturating_add(self.options.maintenance_interval_ms));
            self.maintain();
        }

        self.pump();
    }

    /// Earliest monotonic timestamp at which [`AcpHost::poll`] has work to do.
    pub fn next_wakeup(&self) -> Option<u64> {
        let mut min: Option<u64> = self.http.next_wakeup();
        let mut consider = |t: Option<u64>| {
            if let Some(v) = t {
                min = Some(min.map_or(v, |cur| cur.min(v)));
            }
        };
        consider(self.terminals.next_wakeup());
        consider(self.devices.next_wakeup());
        consider(self.next_maintenance);
        if let Some(app) = &self.app {
            consider(app.next_wakeup());
        }
        for s in self.streams.values() {
            consider(s.waiter.map(|(_, d)| d));
            if s.holding {
                consider(s.hold_deadline);
            }
            for p in s.app_calls.values() {
                consider(Some(p.deadline));
            }
        }
        for w in &self.turn_waiters {
            consider(Some(w.deadline));
        }
        min
    }

    /// Runs periodic maintenance immediately (state refresh, device eviction, question/turn/stream
    /// expiry, TLS certificate hot-reload).
    pub fn maintain(&mut self) {
        if let Some(store) = &mut self.store
            && let Err(err) = store.refresh()
        {
            self.say(&format!("state file not read: {err}"));
        }
        let now_utc = self.clock.now_utc_ms();

        let mut used: HashMap<String, i64> = HashMap::new();
        for s in self.streams.values() {
            let entry = used.entry(s.device.clone()).or_insert(s.last_seen_ms);
            if s.last_seen_ms > *entry {
                *entry = s.last_seen_ms;
            }
        }
        let stale = self.store.as_ref().is_some_and(|st| {
            st.state().devices.iter().any(|d| {
                used.get(&d.id).is_some_and(|&seen| {
                    d.last_used_ms.is_none_or(|prev| (seen - prev) / 1000 > 60)
                })
            })
        });
        if stale && let Some(store) = &mut self.store {
            let _ = store.update(|s| {
                for d in &mut s.devices {
                    if let Some(&seen) = used.get(&d.id) {
                        d.last_used_ms = Some(d.last_used_ms.map_or(seen, |prev| prev.max(seen)));
                    }
                }
                true
            });
        }

        let paired_ids: Vec<String> = self
            .store
            .as_ref()
            .map(|st| st.state().devices.iter().map(|d| d.id.clone()).collect())
            .unwrap_or_default();
        self.terminals.keep_devices(&paired_ids);
        if self.options.stream_idle_ms > 0 {
            self.terminals
                .evict_idle(self.options.stream_idle_ms as u64);
        }
        self.devices.keep_devices(&paired_ids);

        let stream_ids: Vec<String> = self.streams.keys().cloned().collect();
        for id in stream_ids {
            let Some(device) = self.streams.get(&id).map(|s| s.device.clone()) else {
                continue;
            };
            if !paired_ids.iter().any(|p| p == &device) {
                let waiting = self
                    .streams
                    .get_mut(&id)
                    .and_then(|s| s.waiter.take())
                    .map(|(r, _)| r);
                self.close_stream(&id, "the device was unpaired");
                self.remove_stream(&id);
                if let Some(reply) = waiting
                    && self.http.is_reply_alive(reply)
                {
                    self.send_reply(
                        reply,
                        api_error(401, "unauthorized", "This device is not paired (any more)"),
                    );
                }
                continue;
            }
            self.expire_questions(&id);
            let (closed, retired, retired_why, prompts_empty, asked_empty, quiet, retired_age) = {
                let Some(s) = self.streams.get(&id) else {
                    continue;
                };
                (
                    s.closed,
                    s.retired,
                    s.retired_why.clone(),
                    s.prompts.is_empty(),
                    s.asked.is_empty(),
                    now_utc.saturating_sub(s.last_seen_ms),
                    now_utc.saturating_sub(s.retired_at_ms),
                )
            };
            let idle = if closed {
                quiet > self.options.stream_idle_ms.min(5 * 60 * 1000)
            } else {
                quiet > self.options.stream_idle_ms && prompts_empty
            };
            if retired
                && !closed
                && (prompts_empty || (asked_empty && retired_age > self.options.retired_turn_ms))
            {
                let why = if prompts_empty {
                    retired_why
                } else {
                    "its turn did not end in time".to_owned()
                };
                self.close_stream(&id, &why);
                self.remove_stream(&id);
            } else if idle {
                let mins = self.options.stream_idle_ms / 60_000;
                self.close_stream(
                    &id,
                    &format!("no device fetched from it for {mins} minutes"),
                );
                self.remove_stream(&id);
            }
        }

        self.forget_turns();
        self.prune_dead_replies();

        if self.http.is_tls() {
            let (cert_mod, key_mod) = {
                let fs = self.fs.borrow();
                (
                    fs.modified_ms(&self.options.tls_certificate),
                    fs.modified_ms(&self.options.tls_key),
                )
            };
            if cert_mod != self.cert_modified_ms || key_mod != self.key_modified_ms {
                match self.load_tls() {
                    Ok(()) => self.say("TLS certificate reloaded"),
                    Err(e) => self.say(&format!("TLS certificate not reloaded: {e}")),
                }
            }
        }
        self.pump();
    }

    // ---- External event feeds (agent processes, commands, PTYs, tunnel, app, sync, git, trust) -

    pub fn on_agent_stdout(&mut self, stream_id: &str, bytes: &[u8]) {
        let mut lines: Vec<Vec<u8>> = Vec::new();
        let mut dropped_msg: Option<String> = None;
        {
            let Some(st) = self.streams.get_mut(stream_id) else {
                return;
            };
            if st.closed {
                return;
            }
            let mut start = 0usize;
            while start <= bytes.len() {
                let rel_end = bytes[start..].iter().position(|&b| b == b'\n');
                let Some(rel) = rel_end else {
                    if !st.skipping {
                        st.partial.extend_from_slice(&bytes[start..]);
                    }
                    if st.partial.len() > MAX_LINE_BYTES {
                        st.partial.clear();
                        st.skipping = true;
                        let mb = MAX_LINE_BYTES >> 20;
                        dropped_msg = Some(format!(
                            "{stream_id}: a line of the agent longer than {mb} MiB dropped"
                        ));
                    }
                    break;
                };
                let end = start + rel;
                let mut line = std::mem::take(&mut st.partial);
                line.extend_from_slice(&bytes[start..end]);
                start = end + 1;
                if std::mem::take(&mut st.skipping) {
                    continue;
                }
                if !line.iter().all(u8::is_ascii_whitespace) {
                    lines.push(line);
                }
            }
        }
        if let Some(msg) = dropped_msg {
            self.say(&msg);
        }
        for line in lines {
            if !self.streams.contains_key(stream_id)
                || self.streams.get(stream_id).is_some_and(|s| s.closed)
            {
                break;
            }
            self.handle_from_agent(stream_id, &line);
        }
        if self
            .streams
            .get(stream_id)
            .is_some_and(|s| !s.out.is_empty())
        {
            self.answer_waiter(stream_id);
        }
        self.pump();
    }

    pub fn on_agent_stderr(&mut self, stream_id: &str, bytes: &[u8]) {
        let text = from_utf8(bytes);
        let agent_name = {
            let Some(st) = self.streams.get_mut(stream_id) else {
                return;
            };
            st.errors.push_str(&text);
            if utf16_len(&st.errors) > MAX_ERROR_CHARS {
                let drop_units = utf16_len(&st.errors) - MAX_ERROR_CHARS;
                let mut units = 0usize;
                let mut cut = 0usize;
                for (idx, c) in st.errors.char_indices() {
                    if units >= drop_units {
                        cut = idx;
                        break;
                    }
                    units += c.len_utf16();
                }
                st.errors = st.errors[cut..].to_owned();
            }
            st.agent.name.clone()
        };
        for line in text.split('\n') {
            if !line.is_empty() {
                self.say(&format!("{stream_id} {agent_name}: {}", left(line, 500)));
            }
        }
    }

    pub fn on_agent_failed_to_start(&mut self, stream_id: &str, error: &str) {
        if self.streams.contains_key(stream_id) {
            self.close_stream(stream_id, &format!("it could not be started ({error})"));
            self.pump();
        }
    }

    pub fn on_agent_exited(&mut self, stream_id: &str, exit_code: i32, crashed: bool) {
        let Some(errors) = self.streams.get(stream_id).map(|s| s.errors.clone()) else {
            return;
        };
        let line = last_line(&errors);
        let why = if crashed {
            "it crashed".to_owned()
        } else {
            format!("it ended with code {exit_code}")
        };
        let full = if line.is_empty() {
            why
        } else {
            format!("{why}: {line}")
        };
        self.close_stream(stream_id, &full);
        self.pump();
    }

    pub fn on_command_output(&mut self, stream_id: &str, terminal_id: &str, bytes: &[u8]) {
        let Some(st) = self.streams.get_mut(stream_id) else {
            return;
        };
        let Some(t) = st.terminals.get_mut(terminal_id) else {
            return;
        };
        let mut combined = std::mem::take(&mut t.output);
        combined.extend_from_slice(bytes);
        let (kept, cut) = keep_last(&combined, t.limit);
        t.output = kept;
        t.truncated = t.truncated || cut;
    }

    pub fn on_command_exited(
        &mut self,
        stream_id: &str,
        terminal_id: &str,
        exit_code: i32,
        crashed: bool,
    ) {
        let (code, signal) = if crashed {
            (Value::Null, "SIGKILL".to_owned())
        } else {
            (Value::from(exit_code), String::new())
        };
        self.finish_command_terminal(stream_id, terminal_id, code, signal);
    }

    pub fn on_command_failed_to_start(&mut self, stream_id: &str, terminal_id: &str, error: &str) {
        if let Some(st) = self.streams.get_mut(stream_id)
            && let Some(t) = st.terminals.get_mut(terminal_id)
        {
            t.output.extend_from_slice(error.as_bytes());
            t.output.push(b'\n');
        }
        self.finish_command_terminal(stream_id, terminal_id, Value::from(127), String::new());
    }

    pub fn on_pty_data(&mut self, terminal_id: &str, bytes: &[u8]) {
        self.terminals.on_pty_data(terminal_id, bytes);
        self.pump();
    }

    pub fn on_pty_finished(&mut self, terminal_id: &str, exit_code: i32) {
        self.terminals.on_pty_finished(terminal_id, exit_code);
        self.pump();
    }

    pub fn on_sync_done(&mut self, ticket: SyncTicket) {
        let waiting: Vec<String> = self
            .streams
            .iter()
            .filter(|(_, s)| s.holding && s.hold_sync_ticket == Some(ticket))
            .map(|(id, _)| id.clone())
            .collect();
        for id in waiting {
            self.release_held(&id);
        }
        self.pump();
    }

    pub fn complete_pair_trust(&mut self, ticket: PairTrustTicket, verdict: PairTrust) {
        let Some(pending) = self.pending_pair_trust.remove(&ticket) else {
            return;
        };
        self.finish_pair_trust(pending, verdict);
        self.pump();
    }

    // ---- Tunnel (`_brulion/app`) feeding --------------------------------------------------------

    pub fn tunnel_accept(&mut self, conn: IpcConnId, peer_uid: i64, own_uid: i64) {
        if let Some(tunnel) = &mut self.tunnel {
            tunnel.accept(conn, peer_uid, own_uid);
        }
        self.pump();
    }

    pub fn tunnel_receive(&mut self, conn: IpcConnId, bytes: &[u8]) {
        if let Some(tunnel) = &mut self.tunnel {
            tunnel.receive(conn, bytes);
        }
        self.pump();
    }

    pub fn tunnel_disconnect(&mut self, conn: IpcConnId) {
        if let Some(tunnel) = &mut self.tunnel {
            tunnel.disconnect(conn);
        }
        self.pump();
    }

    pub fn take_tunnel_actions(&mut self) -> Vec<IpcServerAction> {
        self.pump();
        std::mem::take(&mut self.tunnel_actions)
    }

    // ---- Desktop app link (`chats/*`) feeding ---------------------------------------------------

    pub fn app_connected(&mut self, peer_uid: i64, own_uid: i64) {
        let now_mono = self.clock.monotonic_ms();
        if let Some(app) = &mut self.app {
            app.connected(peer_uid, own_uid, now_mono);
        }
        self.pump();
    }

    pub fn app_socket_error(&mut self, why: &str) {
        let now_mono = self.clock.monotonic_ms();
        if let Some(app) = &mut self.app {
            app.socket_error(why, now_mono);
        }
        self.pump();
    }

    pub fn app_closed(&mut self) {
        let now_mono = self.clock.monotonic_ms();
        if let Some(app) = &mut self.app {
            app.closed(now_mono);
        }
        self.pump();
    }

    pub fn app_received(&mut self, bytes: &[u8]) {
        let now_mono = self.clock.monotonic_ms();
        if let Some(app) = &mut self.app {
            app.received(bytes, now_mono);
        }
        self.pump();
    }

    pub fn take_app_actions(&mut self) -> Vec<ClientAction> {
        self.pump();
        std::mem::take(&mut self.app_actions)
    }

    // ---- Deferred GitBackend completions --------------------------------------------------------

    pub fn complete_git_worktrees(&mut self, ticket: GitTicket, list: GitWorktreeList) {
        if let Some(PendingGit::WorktreesCheck {
            place,
            worktree_label,
            cont,
        }) = self.pending_git.remove(&ticket)
        {
            self.finish_worktrees_check(place, &worktree_label, *cont, list);
            self.pump();
        }
    }

    pub fn complete_git_outcome(&mut self, ticket: GitTicket, outcome: GitOutcome) {
        let Some(pending) = self.pending_git.remove(&ticket) else {
            return;
        };
        match pending {
            PendingGit::AddWorktree {
                reply,
                folder,
                branch,
                ask,
            } => self.finish_add_worktree(reply, &folder, &branch, ask, outcome),
            PendingGit::CommitDone { reply, branch } => {
                self.finish_commit_done(reply, &branch, outcome)
            }
            PendingGit::PushDone { reply, top } => self.finish_push_done(reply, &top, outcome),
            PendingGit::PrPushDone {
                reply,
                top,
                request,
            } => self.finish_pr_push_done(reply, &top, *request, outcome),
            PendingGit::PrCreated { reply, head } => self.finish_pr_created(reply, &head, outcome),
            PendingGit::Checkpoint(cp) => self.finish_checkpoint(
                &cp.stream_id,
                &cp.device,
                cp.ticket,
                &cp.session,
                &cp.turn,
                &cp.id,
                &cp.place,
                &cp.prompt,
                outcome,
            ),
            other => {
                self.pending_git.insert(ticket, other);
            }
        }
        self.pump();
    }

    pub fn complete_git_origin_head(&mut self, ticket: GitTicket, head: Option<String>) {
        if let Some(PendingGit::OriginHead { reply, folder }) = self.pending_git.remove(&ticket) {
            self.finish_origin_head(reply, &folder, head);
            self.pump();
        }
    }

    pub fn complete_git_branches(&mut self, ticket: GitTicket, list: GitBranchList) {
        if let Some(PendingGit::Branches { reply, origin_head }) = self.pending_git.remove(&ticket)
        {
            self.finish_branches(reply, &origin_head, list);
            self.pump();
        }
    }

    pub fn complete_git_status(&mut self, ticket: GitTicket, report: GitStatusReport) {
        let Some(pending) = self.pending_git.remove(&ticket) else {
            return;
        };
        match pending {
            PendingGit::ChangesStatus { reply } => {
                self.finish_changes(reply, report.ok, &report.error, &report.changes)
            }
            PendingGit::CommitStatus {
                reply,
                top,
                request,
            } => self.finish_commit_status(reply, &top, &request, report),
            PendingGit::PushStatus { reply, message } => {
                self.finish_push_status(reply, &message, report)
            }
            PendingGit::PrStatus {
                reply,
                top,
                request,
            } => self.finish_pr_status(reply, &top, *request, report),
            other => {
                self.pending_git.insert(ticket, other);
            }
        }
        self.pump();
    }

    pub fn complete_git_changes(&mut self, ticket: GitTicket, report: GitChangesReport) {
        if let Some(PendingGit::ChangesSince { reply }) = self.pending_git.remove(&ticket) {
            self.finish_changes(reply, report.ok, &report.error, &report.changes);
            self.pump();
        }
    }

    pub fn complete_git_file_texts(&mut self, ticket: GitTicket, texts: GitFileTexts) {
        if let Some(PendingGit::FileTexts { reply }) = self.pending_git.remove(&ticket) {
            self.finish_file_texts(reply, texts);
            self.pump();
        }
    }

    pub fn complete_git_repo(&mut self, ticket: GitTicket, info: GitRepoInfo) {
        if let Some(PendingGit::RepoForGit { reply, request }) = self.pending_git.remove(&ticket) {
            self.finish_repo_for_git(reply, *request, info);
            self.pump();
        }
    }

    pub fn complete_git_fork_target(&mut self, ticket: GitTicket, target: ForkTarget) {
        if let Some(PendingGit::PrForkTarget {
            reply,
            top,
            head,
            request,
        }) = self.pending_git.remove(&ticket)
        {
            self.finish_pr_fork_target(reply, &top, &head, &request, target);
            self.pump();
        }
    }

    pub fn complete_git_restore(&mut self, ticket: GitTicket, report: GitRestoreReport) {
        if let Some(PendingGit::RestoreDone { reply }) = self.pending_git.remove(&ticket) {
            self.finish_restore_done(reply, report);
            self.pump();
        }
    }

    // ---- Internal pump --------------------------------------------------------------------------

    fn say(&mut self, line: &str) {
        if let Some(sink) = &mut self.log {
            sink(line);
        }
    }

    fn load_tls(&mut self) -> Result<(), String> {
        let Some(loader) = self.tls_loader.as_mut() else {
            return Err(tr!("brulion::cli", "This build has no TLS"));
        };
        {
            let fs = self.fs.borrow();
            if fs.read(&self.options.tls_certificate).is_err()
                || fs.read(&self.options.tls_key).is_err()
            {
                return Err(tr!(
                    "brulion::cli",
                    "Cannot read the certificate or its key"
                ));
            }
        }
        loader
            .load_pem(&self.options.tls_certificate, &self.options.tls_key)
            .map_err(|why| {
                if why.is_empty() {
                    tr!("brulion::cli", "The certificate or its key is not PEM")
                } else {
                    why
                }
            })?;
        self.http.set_tls(true);
        let fs = self.fs.borrow();
        self.cert_modified_ms = fs.modified_ms(&self.options.tls_certificate);
        self.key_modified_ms = fs.modified_ms(&self.options.tls_key);
        Ok(())
    }

    fn pump(&mut self) {
        loop {
            let mut progressed = false;

            // Deferred stream removals (after a retired stream's last turn ended).
            if !self.pending_removals.is_empty() {
                let ids = std::mem::take(&mut self.pending_removals);
                for id in ids {
                    self.remove_stream(&id);
                }
                progressed = true;
            }

            // Drain HTTP server actions.
            let http_actions = self.http.take_actions();
            if !http_actions.is_empty() {
                progressed = true;
                for action in http_actions {
                    match action {
                        ServerAction::Write { conn, bytes } => {
                            self.transport_actions
                                .push(HostTransportAction::Write { conn, bytes });
                        }
                        ServerAction::Disconnect { conn } => {
                            self.transport_actions
                                .push(HostTransportAction::Close { conn });
                        }
                        ServerAction::Abort { conn } => {
                            self.transport_actions
                                .push(HostTransportAction::Abort { conn });
                        }
                        ServerAction::Log(line) => self.say(&line),
                        ServerAction::CheckHeaders { conn, request } => {
                            let mut max_body = 0i64;
                            let mut refusal = self.on_headers(&request, &mut max_body);
                            if let Some(ref mut resp) = refusal
                                && request.method != "OPTIONS"
                            {
                                let origin = request.headers.value("Origin");
                                let cors = self.cors_headers(&origin);
                                for f in cors.fields() {
                                    resp.headers.add(f.name.as_str(), f.value.as_slice());
                                }
                            }
                            let now_mono = self.clock.monotonic_ms();
                            self.http
                                .headers_decision(conn, max_body, refusal, now_mono);
                        }
                        ServerAction::Request { reply, request } => {
                            self.on_request(&request, reply);
                        }
                    }
                }
            }

            // Drain replies from AcpTerminals and AcpDevices.
            let term_replies = self.terminals.take_replies();
            if !term_replies.is_empty() {
                progressed = true;
                for (reply, resp) in term_replies {
                    self.send_reply(reply, resp);
                }
            }
            let dev_replies = self.devices.take_replies();
            if !dev_replies.is_empty() {
                progressed = true;
                for (reply, resp) in dev_replies {
                    self.send_reply(reply, resp);
                }
            }

            // Drain tunnel server actions.
            if self.drain_tunnel() {
                progressed = true;
            }

            // Drain desktop app client actions/answers.
            if self.drain_app() {
                progressed = true;
            }

            if !progressed {
                break;
            }
        }
    }

    fn drain_tunnel(&mut self) -> bool {
        let Some(tunnel) = &mut self.tunnel else {
            return false;
        };
        let actions = tunnel.take_actions();
        if actions.is_empty() {
            return false;
        }
        let mut requests = Vec::new();
        for action in actions {
            match action {
                IpcServerAction::Request { request, reply } => {
                    requests.push((*request, reply));
                }
                other => self.tunnel_actions.push(other),
            }
        }
        for (req, reply) in requests {
            self.tunnel_request(&req, reply);
        }
        true
    }

    fn drain_app(&mut self) -> bool {
        let Some(app) = &mut self.app else {
            return false;
        };
        let actions = app.take_actions();
        let changes = app.take_ready_changes();
        let answers = app.take_answers();
        let last_err = app.last_error().to_owned();
        let progressed = !actions.is_empty() || !changes.is_empty() || !answers.is_empty();
        self.app_actions.extend(actions);
        for ready in changes {
            if ready {
                self.say(
                    "the app's conversations are shared with the devices (its control socket answers)",
                );
            } else {
                self.say(&format!(
                    "the app does not answer ({last_err}): its conversations are not shared until it does"
                ));
            }
        }
        for (call_id, response) in answers {
            if let Some(pending) = self.app_calls.remove(&call_id) {
                self.finish_app_call(pending, response);
            }
        }
        progressed
    }

    fn send_reply(&mut self, reply: Reply, mut response: Response) {
        if let Some(cors) = self.reply_cors.remove(&reply) {
            for f in cors.fields() {
                response.headers.add(f.name.as_str(), f.value.as_slice());
            }
        }
        let now_mono = self.clock.monotonic_ms();
        self.http.respond(reply, response, now_mono);
    }

    fn prune_dead_replies(&mut self) {
        let http = &self.http;
        self.reply_cors.retain(|r, _| http.is_reply_alive(*r));
        self.turn_waiters.retain(|w| http.is_reply_alive(w.reply));
        self.chat_polls.retain(|_, p| http.is_reply_alive(p.reply));
        self.terminals.prune_closed(|r| http.is_reply_alive(r));
        self.devices.prune_closed(|r| http.is_reply_alive(r));
    }

    // ---- HTTP header validation & routing -------------------------------------------------------

    fn route(&self, path: &str) -> String {
        let p = percent_decoded(path);
        if self.base_path.is_empty() {
            return p;
        }
        if p == self.base_path {
            return "/".to_owned();
        }
        let prefix = format!("{}/", self.base_path);
        if let Some(rest) = p.strip_prefix(&prefix) {
            format!("/{rest}")
        } else {
            p
        }
    }

    fn host_allowed(&self, host: &str) -> bool {
        let h = host.trim().to_ascii_lowercase();
        let nh_https = normalized_host(&h, true);
        let nh_http = normalized_host(&h, false);
        self.hosts
            .iter()
            .any(|allowed| *allowed == h || *allowed == nh_https || *allowed == nh_http)
    }

    fn origin_allowed(&self, origin: &str) -> bool {
        if origin.is_empty() {
            return true;
        }
        if origin == "null" {
            return false;
        }
        let o = origin_of(&Url::new(origin));
        self.origins.iter().any(|allowed| allowed == &o)
    }

    fn cors_headers(&self, origin: &str) -> Headers {
        let mut h = Headers::new();
        if origin.is_empty() || !self.origin_allowed(origin) {
            return h;
        }
        h.add("Access-Control-Allow-Origin", origin);
        h.add("Access-Control-Expose-Headers", "WWW-Authenticate");
        h.add("Vary", "Origin");
        h
    }

    fn own_app(&self, request: &Request) -> bool {
        if self.options.own_token.is_empty() {
            return false;
        }
        let header = request.headers.value("Authorization");
        let Some(token) = header.strip_prefix("Bearer ") else {
            return false;
        };
        same_secret(
            &secret_hash(token.trim()),
            &secret_hash(&self.options.own_token),
        )
    }

    fn own_app_may_ask(endpoint: &str, request: &Request) -> bool {
        if endpoint == "info" || endpoint == "devices" {
            return request.method == "GET";
        }
        if endpoint != "chats" && !endpoint.starts_with("chats/") {
            return false;
        }
        let target = if request.method == "GET" {
            query_value(request, "device").unwrap_or_default()
        } else {
            parse(&request.body)
                .ok()
                .and_then(|v| v.as_object().cloned())
                .map(|o| o.value("device").to_qstring())
                .unwrap_or_default()
        };
        !target.is_empty() && target != "host"
    }

    fn authenticate(&mut self, request: &Request) -> Result<PairedDevice, Response> {
        let refuse = |message: &str| {
            let mut r = api_error(401, "unauthorized", message);
            r.headers
                .set("WWW-Authenticate", "Bearer realm=\"brulion\"");
            r
        };
        let header = request.headers.value("Authorization");
        let Some(token) = header.strip_prefix("Bearer ") else {
            return Err(refuse("A token is needed: pair this device first"));
        };
        let hash = secret_hash(token.trim());
        if let Some(store) = &mut self.store
            && let Err(err) = store.refresh()
        {
            self.say(&format!("state file not read: {err}"));
        }
        if let Some(store) = &self.store {
            for d in &store.state().devices {
                if same_secret(&d.token_hash, &hash) {
                    return Ok(d.clone());
                }
            }
        }
        Err(refuse("This device is not paired (any more)"))
    }

    fn on_headers(&mut self, head: &Request, max_body: &mut i64) -> Option<Response> {
        *max_body = 0;
        let host = head.headers.value("Host");
        if !self.host_allowed(&host) {
            self.say(&format!("{} refused: Host {}", head.peer, left(&host, 100)));
            return Some(Response::text(
                421,
                "This server does not answer for that host name",
            ));
        }
        let origin = head.headers.value("Origin");
        if head.headers.has("Origin") && !self.origin_allowed(&origin) {
            self.say(&format!(
                "{} refused: Origin {}",
                head.peer,
                left(&origin, 100)
            ));
            return Some(api_error(
                403,
                "origin",
                "Requests from web pages are not allowed",
            ));
        }
        if head.method == "OPTIONS" {
            if !head.headers.has("Origin") {
                return Some(api_error(405, "method", "Method not allowed"));
            }
            let mut r204 = Response::empty(204);
            r204.headers
                .set("Access-Control-Allow-Origin", origin.as_str());
            r204.headers
                .set("Access-Control-Allow-Methods", "GET, POST, DELETE, OPTIONS");
            r204.headers.set(
                "Access-Control-Allow-Headers",
                "Authorization, Content-Type, Accept",
            );
            r204.headers.set("Access-Control-Max-Age", "600");
            r204.headers.set("Vary", "Origin");
            if head.headers.value("Access-Control-Request-Private-Network") == "true" {
                r204.headers
                    .set("Access-Control-Allow-Private-Network", "true");
            }
            return Some(r204);
        }
        let r = self.route(&head.path);
        if r == "/" || r.is_empty() {
            if head.method != "GET" && head.method != "HEAD" {
                return Some(api_error(405, "method", "Method not allowed"));
            }
            return None;
        }
        let api = format!("/{REMOTE_API_PREFIX}");
        let Some(endpoint) = r.strip_prefix(&api) else {
            return Some(api_error(404, "not_found", "Not found"));
        };
        if endpoint == "pair" {
            if head.method != "POST" {
                return Some(api_error(405, "method", "Method not allowed"));
            }
            *max_body = 4096;
            return None;
        }
        if !self.own_app(head)
            && let Err(refusal) = self.authenticate(head)
        {
            return Some(refusal);
        }
        if endpoint == "info" {
            return only_method(&head.method, "GET");
        }
        if endpoint == "streams" {
            if head.method != "POST" {
                return Some(api_error(405, "method", "Method not allowed"));
            }
            *max_body = 4096;
            return None;
        }
        let parts: Vec<&str> = endpoint.split('/').collect();
        if parts.len() == 3 && parts[0] == "streams" && parts[2] == "send" {
            if head.method != "POST" {
                return Some(api_error(405, "method", "Method not allowed"));
            }
            *max_body = self.options.max_body_bytes;
            return None;
        }
        if parts.len() == 3 && parts[0] == "streams" && parts[2] == "receive" {
            return only_method(&head.method, "GET");
        }
        if parts.len() == 2 && parts[0] == "streams" {
            return only_method(&head.method, "DELETE");
        }
        if parts.len() == 3 && parts[0] == "sessions" && parts[2] == "turn" {
            if !matches!(head.method.as_str(), "GET" | "DELETE" | "POST") {
                return Some(api_error(405, "method", "Method not allowed"));
            }
            *max_body = if head.method == "POST" { 4096 } else { 0 };
            return None;
        }
        if parts[0] == "chats" {
            return chats_headers(&parts, &head.method, max_body);
        }
        if parts[0] == "devices" {
            let get = parts.len() == 1 || (parts.len() == 2 && parts[1] == "inbox");
            let post = parts.len() == 2 && (parts[1] == "publish" || parts[1] == "done");
            if !get && !post {
                return Some(api_error(404, "not_found", "Not found"));
            }
            if head.method != if get { "GET" } else { "POST" } {
                return Some(api_error(405, "method", "Method not allowed"));
            }
            *max_body = if parts.get(1) == Some(&"publish") {
                4 * 1024 * 1024
            } else if get {
                0
            } else {
                brulion_acp::MAX_INBOX_PAGE_RESULT_BYTES as i64 + 4096
            };
            return None;
        }
        if parts[0] == "projects" {
            return projects_headers(&parts, &head.method, max_body);
        }
        if parts[0] == "terminals" {
            let (limit, early) = AcpTerminals::headers(&parts, &head.method);
            if let Some(l) = limit {
                *max_body = l;
            }
            return early;
        }
        Some(api_error(404, "not_found", "Not found"))
    }

    fn on_request(&mut self, request: &Request, reply: Reply) {
        let origin = request.headers.value("Origin");
        let cors = self.cors_headers(&origin);
        if !cors.is_empty() {
            self.reply_cors.insert(reply, cors);
        }
        let r = self.route(&request.path);
        if r == "/" || r.is_empty() {
            self.send_reply(
                reply,
                Response::text(
                    200,
                    "Brulion: AI agents of this computer (brulion-cli acp serve)\n",
                ),
            );
            return;
        }
        let api = format!("/{REMOTE_API_PREFIX}");
        let endpoint = r.strip_prefix(&api).unwrap_or("");
        if endpoint == "pair" {
            self.pair(request, reply);
            return;
        }

        let who = if self.own_app(request) {
            if !Self::own_app_may_ask(endpoint, request) {
                self.send_reply(
                    reply,
                    api_error(
                        403,
                        "own_app",
                        "The app that started this server asks only for its devices",
                    ),
                );
                return;
            }
            PairedDevice {
                id: "host".to_owned(),
                name: self.options.host_name.clone(),
                scopes: Scopes::ALL,
                ..PairedDevice::default()
            }
        } else {
            match self.authenticate(request) {
                Ok(dev) => dev,
                Err(refusal) => {
                    self.send_reply(reply, refusal);
                    return;
                }
            }
        };

        if let Some(needed) = device_scope_for(&request.method, endpoint)
            && !who.scopes.contains(needed)
        {
            let name = scope_names(Scopes::of(needed))
                .into_iter()
                .next()
                .unwrap_or_default();
            self.send_reply(reply, api_error(403, "scope", &name));
            return;
        }
        if endpoint == "info" {
            let resp = self.info();
            self.send_reply(reply, resp);
            return;
        }
        if endpoint == "streams" {
            let resp = self.open_stream(&who, request);
            self.send_reply(reply, resp);
            return;
        }
        let parts: Vec<&str> = endpoint.split('/').collect();
        if parts.len() == 3 && parts[0] == "sessions" {
            self.session_turn(&who, parts[1], request, reply);
            return;
        }
        if parts[0] == "projects" && parts.len() == 3 && parts[2] == "terminals" {
            self.open_terminal(&who, parts[1], request, reply);
            return;
        }
        if parts[0] == "projects" {
            self.projects_request(&who, &parts, request, reply);
            return;
        }
        if parts[0] == "terminals" {
            if parts.len() == 3 {
                let needed = match parts[2] {
                    "output" => Some((Scope::See, "see")),
                    "input" | "resize" => Some((Scope::Steer, "steer")),
                    _ => None,
                };
                if let Some((scope, name)) = needed
                    && !who.scopes.contains(scope)
                {
                    self.send_reply(reply, api_error(403, "scope", name));
                    return;
                }
            }
            self.terminals.request(&who.id, &parts, request, reply);
            return;
        }
        if parts[0] == "devices" {
            self.devices_request(&who, &parts, request, reply);
            return;
        }
        if parts[0] == "chats" {
            self.chats_request(&who, &parts, request, reply);
            return;
        }

        let stream_id = parts.get(1).copied().unwrap_or("");
        let owned = self
            .streams
            .get(stream_id)
            .is_some_and(|s| s.device == who.id);
        if !owned {
            self.send_reply(
                reply,
                api_error(
                    404,
                    "no_stream",
                    "No such stream: the agent's process ended here",
                ),
            );
            return;
        }
        let now_utc = self.clock.now_utc_ms();
        if let Some(s) = self.streams.get_mut(stream_id) {
            s.last_seen_ms = now_utc;
        }
        if parts.len() == 2 {
            self.retire(stream_id, "stopped by the device");
            self.send_reply(reply, Response::empty(204));
        } else if parts[2] == "send" {
            let resp = self.send_messages(stream_id, request);
            self.send_reply(reply, resp);
        } else {
            self.receive_messages(stream_id, request, reply);
        }
    }

    // ---- Pairing & info -------------------------------------------------------------------------

    fn pair(&mut self, request: &Request, reply: Reply) {
        let now_utc = self.clock.now_utc_ms();
        while let Some(&oldest) = self.pair_tries.front() {
            if (now_utc - oldest) / 1000 >= 60 {
                self.pair_tries.pop_front();
            } else {
                break;
            }
        }
        if self.pair_tries.len() >= MAX_PAIRS_PER_MINUTE {
            self.send_reply(
                reply,
                api_error(
                    429,
                    "too_many_tries",
                    "Too many pairing tries: wait a minute",
                ),
            );
            return;
        }
        self.pair_tries.push_back(now_utc);

        let Ok(Value::Object(body)) = parse(&request.body) else {
            self.send_reply(
                reply,
                api_error(400, "bad_request", "A pairing code is needed"),
            );
            return;
        };
        let code = normalize_pairing_code(&body.value("code").to_qstring());
        let name = device_name(&body.value("device").to_qstring());
        let peer = request.peer.to_string();

        if code.is_empty() {
            let Some(mut checker) = self.pair_trust.take() else {
                self.send_reply(
                    reply,
                    api_error(
                        403,
                        "code_needed",
                        "A pairing code is needed: run acp pair on the computer",
                    ),
                );
                return;
            };
            let op = checker(request);
            self.pair_trust = Some(checker);
            let pending = PendingPairTrust { reply, name, peer };
            match op {
                PairTrustOp::Ready(verdict) => self.finish_pair_trust(pending, verdict),
                PairTrustOp::Pending(ticket) => {
                    self.pending_pair_trust.insert(ticket, pending);
                }
            }
            return;
        }

        let resp = self.pair_with_code(&code, &name, &peer, now_utc);
        self.send_reply(reply, resp);
    }

    fn finish_pair_trust(&mut self, pending: PendingPairTrust, verdict: PairTrust) {
        if !verdict.trusted {
            self.say(&format!(
                "{} pairing without a code refused: {}",
                pending.peer, verdict.why
            ));
            self.send_reply(
                pending.reply,
                api_error(
                    403,
                    "code_needed",
                    &format!("A pairing code is needed: {}", verdict.why),
                ),
            );
            return;
        }
        let shown = if pending.name.is_empty() {
            verdict.node
        } else {
            pending.name
        };
        let how = format!("{} without a code: {}", pending.peer, verdict.why);
        let resp = self.add_trusted_device(&shown, &how);
        self.send_reply(pending.reply, resp);
    }

    fn add_trusted_device(&mut self, name: &str, how: &str) -> Response {
        let token = new_device_token();
        let now_utc = self.clock.now_utc_ms();
        let mut paired = PairedDevice::default();
        let mut too_many = false;
        let written = self.store.as_mut().map_or_else(
            || Err("state store not initialized".to_owned()),
            |store| {
                store.update(|s| {
                    if s.devices.len() >= MAX_DEVICES {
                        too_many = true;
                        return false;
                    }
                    paired = PairedDevice {
                        id: format!("dev_{}", random_string(10)),
                        name: if name.is_empty() {
                            "device".to_owned()
                        } else {
                            device_name(name)
                        },
                        token_hash: secret_hash(&token),
                        created_ms: Some(now_utc),
                        last_used_ms: Some(now_utc),
                        scopes: Scopes::ALL,
                    };
                    s.devices.push(paired.clone());
                    true
                })
            },
        );
        if let Err(err) = written {
            self.say(&format!("pairing not saved: {err}"));
            return api_error(500, "state", "The server cannot save the pairing");
        }
        if too_many {
            return api_error(
                403,
                "too_many_devices",
                "Too many devices are paired: end some with acp revoke",
            );
        }
        self.say(&format!("paired {} ({}): {how}", paired.name, paired.id));
        let mut dev = Object::new();
        dev.insert("id", paired.id.as_str());
        dev.insert("name", paired.name.as_str());
        let mut out = Object::new();
        out.insert("token", token.as_str());
        out.insert("device", dev);
        Response::json(200, &out)
    }

    fn pair_with_code(&mut self, code: &str, name: &str, peer: &str, now_utc: i64) -> Response {
        let token = new_device_token();
        let mut paired = PairedDevice::default();
        let mut outcome = "";
        let written = self.store.as_mut().map_or_else(
            || Err("state store not initialized".to_owned()),
            |store| {
                store.update(|s| {
                    if s.pairing_hash.is_empty()
                        || s.pairing_expires_ms.is_none_or(|exp| exp <= now_utc)
                    {
                        outcome = "no_code";
                        let stale = !s.pairing_hash.is_empty();
                        s.pairing_hash.clear();
                        return stale;
                    }
                    if !same_secret(&s.pairing_hash, &secret_hash(code)) {
                        outcome = "bad_code";
                        s.pairing_attempts += 1;
                        if s.pairing_attempts >= PAIRING_ATTEMPTS {
                            s.pairing_hash.clear();
                            s.pairing_attempts = 0;
                        }
                        return true;
                    }
                    if s.devices.len() >= MAX_DEVICES {
                        outcome = "too_many_devices";
                        return false;
                    }
                    paired = PairedDevice {
                        id: format!("dev_{}", random_string(10)),
                        name: if name.is_empty() {
                            "device".to_owned()
                        } else {
                            name.to_owned()
                        },
                        token_hash: secret_hash(&token),
                        created_ms: Some(now_utc),
                        last_used_ms: Some(now_utc),
                        scopes: Scopes::ALL,
                    };
                    s.devices.push(paired.clone());
                    s.pairing_hash.clear();
                    s.pairing_attempts = 0;
                    outcome = "paired";
                    true
                })
            },
        );
        if let Err(err) = written {
            self.say(&format!("pairing not saved: {err}"));
            return api_error(500, "state", "The server cannot save the pairing");
        }
        match outcome {
            "no_code" => api_error(
                403,
                "no_code",
                "No pairing code is valid now: run acp pair on the computer",
            ),
            "bad_code" => {
                self.say(&format!("{peer} pairing refused: a wrong code"));
                api_error(403, "bad_code", "That is not the pairing code")
            }
            "too_many_devices" => api_error(
                403,
                "too_many_devices",
                "Too many devices are paired: end some with acp revoke",
            ),
            _ => {
                self.say(&format!("paired {} ({})", paired.name, paired.id));
                let mut dev = Object::new();
                dev.insert("id", paired.id.as_str());
                dev.insert("name", paired.name.as_str());
                let mut out = Object::new();
                out.insert("token", token.as_str());
                out.insert("device", dev);
                Response::json(200, &out)
            }
        }
    }

    /// Reads the `--agents` file again if it changed. Streams keep the agent they started with.
    fn refresh_agents(&mut self) {
        if let Some(line) = self.agents.refresh() {
            self.say(&line);
        }
    }

    fn info(&mut self) -> Response {
        self.refresh_agents();
        let mut features = Vec::new();
        if self.tunnel.is_some() {
            features.push(Value::from(APP_FEATURE));
        }
        if self.projects.is_some() {
            features.push(Value::from(CODE_FEATURE));
        }
        features.push(Value::from(SCRATCH_FEATURE));
        if self.terminals.available() {
            features.push(Value::from(TERMINAL_FEATURE));
        }
        if self.app_linked() {
            features.push(Value::from(CHATS_FEATURE));
        }
        features.push(Value::from(DEVICES_FEATURE));

        let mut agents = Vec::with_capacity(self.agents.agents().len());
        for a in self.agents.agents() {
            let mut o = Object::new();
            o.insert("id", a.id.as_str());
            o.insert("name", a.name.as_str());
            o.insert("command", command_program_name(&a.command));
            agents.push(Value::Object(o));
        }
        let sync_obj = match &self.sync {
            Some(s) => s.status(),
            None => {
                let mut o = Object::new();
                o.insert("enabled", false);
                o
            }
        };
        let mut out = Object::new();
        out.insert("protocol", REMOTE_PROTOCOL);
        out.insert("version", self.options.app_version.as_str());
        out.insert("host", self.options.host_name.as_str());
        out.insert("root", self.root.as_str());
        out.insert("tools", !self.mcp_servers.is_empty());
        out.insert("features", Value::Array(features));
        out.insert("agents", Value::Array(agents));
        out.insert("sync", sync_obj);
        Response::json(200, &out)
    }

    // ---- Streams --------------------------------------------------------------------------------

    fn open_stream(&mut self, device: &PairedDevice, request: &Request) -> Response {
        let body = parse(&request.body)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let id = body.value("agent").to_qstring();
        self.refresh_agents();
        let Some(agent) = self.agents.agents().iter().find(|a| a.id == id).cloned() else {
            return api_error(
                404,
                "unknown_agent",
                &format!("This computer has no agent {id}"),
            );
        };

        let old_ids: Vec<String> = self
            .streams
            .values()
            .filter(|s| s.device == device.id && s.agent.id == agent.id && !s.retired)
            .map(|s| s.id.clone())
            .collect();
        for old in old_ids {
            self.retire(&old, REPLACED_STREAM);
        }

        let running = self.streams.values().filter(|s| !s.closed).count();
        let mine = self
            .streams
            .values()
            .filter(|s| s.device == device.id && !s.closed)
            .count();
        if running >= self.options.max_streams || mine >= self.options.max_streams_per_device {
            return api_error(
                429,
                "too_many_streams",
                "Too many agents run for devices here",
            );
        }

        let stream_id = format!("s_{}", random_string(16));
        let asked = body.value("features").items();
        let has_asked = |name: &str| asked.iter().any(|v| v.as_str() == Some(name));
        let app = self.tunnel.is_some() && has_asked(APP_FEATURE);
        let mut features = Vec::new();
        if app {
            features.push(Value::from(APP_FEATURE));
        }
        if self.projects.is_some() && has_asked(CODE_FEATURE) {
            features.push(Value::from(CODE_FEATURE));
        }
        if has_asked(SCRATCH_FEATURE) {
            features.push(Value::from(SCRATCH_FEATURE));
        }

        let stream = Stream {
            id: stream_id.clone(),
            device: device.id.clone(),
            agent: agent.clone(),
            process: None,
            partial: Vec::new(),
            skipping: false,
            errors: String::new(),
            out: VecDeque::new(),
            next_seq: 1,
            out_bytes: 0,
            received: 0,
            closed: false,
            why: String::new(),
            waiter: None,
            last_seen_ms: self.clock.now_utc_ms(),
            prompts: BTreeSet::new(),
            asked: Vec::new(),
            retired: false,
            retired_why: String::new(),
            retired_at_ms: 0,
            holding: false,
            hold_deadline: None,
            hold_sync_ticket: None,
            held: VecDeque::new(),
            code_sessions: HashMap::new(),
            pending_code: HashMap::new(),
            code_order: VecDeque::new(),
            checkpoints: HashMap::new(),
            terminals: HashMap::new(),
            app,
            app_calls: HashMap::new(),
            app_grants: VecDeque::new(),
        };
        self.streams.insert(stream_id.clone(), stream);
        let suffix = if app {
            ", its app reached by the agent's tools"
        } else {
            ""
        };
        self.say(&format!(
            "{stream_id} starts {} for {} ({}){suffix}",
            agent.name, device.name, device.id
        ));
        self.start_agent(&stream_id);

        let mut out = Object::new();
        out.insert("stream", stream_id.as_str());
        out.insert("root", self.root.as_str());
        out.insert("features", Value::Array(features));
        Response::json(201, &out)
    }

    fn start_agent(&mut self, stream_id: &str) {
        let Some(agent) = self.streams.get(stream_id).map(|s| s.agent.clone()) else {
            return;
        };
        let parts = split_command(&agent.command);
        let program = parts.first().cloned().unwrap_or_default();
        let args = if parts.len() > 1 {
            parts[1..].to_vec()
        } else {
            Vec::new()
        };
        // Not its command: a key may be among the arguments.
        self.say(&format!("{stream_id}: starting {}", agent.name));
        match self.spawner.spawn(stream_id, &program, &args, &self.root) {
            Ok(proc) => {
                if let Some(s) = self.streams.get_mut(stream_id) {
                    s.process = Some(proc);
                }
            }
            Err(err) => {
                self.close_stream(stream_id, &format!("it could not be started ({err})"));
            }
        }
    }

    fn send_messages(&mut self, stream_id: &str, request: &Request) -> Response {
        let Ok(Value::Object(body)) = parse(&request.body) else {
            return api_error(400, "bad_request", "{from, messages} is needed");
        };
        let from_val = body.value("from");
        if !from_val.is_double() || !body.value("messages").is_array() {
            return api_error(400, "bad_request", "{from, messages} is needed");
        }
        let from = from_val.to_integer_or(-1);
        let received_now = self.streams.get(stream_id).map_or(0, |s| s.received);
        if !(0..=received_now).contains(&from) {
            return api_error(
                409,
                "gap",
                &format!("Messages before these are missing ({received_now} received)"),
            );
        }
        let messages = body.value("messages").to_array();
        let has_new_prompt = (from..).zip(&messages).any(|(idx, v)| {
            idx >= received_now && v.get("method").as_str() == Some("session/prompt")
        });
        if has_new_prompt && self.streams.get(stream_id).is_none_or(|s| s.closed) {
            // (Confirmed, a message of the user would be taken for one its agent has.)
            return api_error(
                404,
                "no_stream",
                "No such stream: the agent's process ended here",
            );
        }
        for (i, v) in messages.into_iter().enumerate() {
            let idx = from + i as i64;
            let current_received = self.streams.get(stream_id).map_or(0, |s| s.received);
            if idx < current_received {
                continue;
            }
            let closed = if let Some(s) = self.streams.get_mut(stream_id) {
                s.received = idx + 1;
                s.closed
            } else {
                true
            };
            if closed {
                continue;
            }
            let Some(obj) = v.as_object() else {
                self.say(&format!(
                    "{stream_id}: a message of the device dropped (no JSON object)"
                ));
                continue;
            };
            self.send_to_agent(stream_id, obj);
        }
        let final_received = self.streams.get(stream_id).map_or(0, |s| s.received);
        let mut out = Object::new();
        out.insert("received", final_received);
        Response::json(200, &out)
    }

    fn receive_messages(&mut self, stream_id: &str, request: &Request, reply: Reply) {
        let query = UrlQuery::from_query(&request.query);
        let after = query.query_item_value("after").parse::<i64>().ok();
        let wait = query
            .query_item_value("wait")
            .parse::<i32>()
            .unwrap_or(0)
            .clamp(0, self.options.max_wait_seconds);

        if let Some(after_seq) = after
            && let Some(s) = self.streams.get_mut(stream_id)
        {
            while let Some(&(seq, _, size)) = s.out.front() {
                if seq <= after_seq {
                    s.out.pop_front();
                    s.out_bytes = s.out_bytes.saturating_sub(size);
                } else {
                    break;
                }
            }
        }
        if self
            .streams
            .get(stream_id)
            .is_some_and(|s| s.waiter.is_some())
        {
            self.answer_waiter(stream_id);
        }
        let now_mono = self.clock.monotonic_ms();
        let deadline = now_mono.saturating_add(u64::try_from(wait).unwrap_or(0) * 1000);
        let immediate = if let Some(s) = self.streams.get_mut(stream_id) {
            s.waiter = Some((reply, deadline));
            !s.out.is_empty() || s.closed || s.retired || wait == 0
        } else {
            false
        };
        if immediate {
            self.answer_waiter(stream_id);
        }
    }

    fn answer_waiter(&mut self, stream_id: &str) {
        let Some((reply, body)) = self.streams.get_mut(stream_id).and_then(|s| {
            let (reply, _) = s.waiter.take()?;
            let mut messages = Vec::new();
            let mut bytes = 0usize;
            for (i, (seq, msg, size)) in s.out.iter().enumerate() {
                if i > 0 && bytes + *size > MAX_ANSWER_BYTES {
                    break;
                }
                bytes += *size;
                let mut item = Object::new();
                item.insert("seq", *seq);
                item.insert("message", msg.clone());
                messages.push(Value::Object(item));
            }
            let all = messages.len() == s.out.len();
            let over = (s.closed || s.retired) && all;
            let mut o = Object::new();
            o.insert("messages", Value::Array(messages));
            o.insert("closed", over);
            if over {
                o.insert(
                    "why",
                    if s.closed { &s.why } else { &s.retired_why }.as_str(),
                );
            }
            Some((reply, o))
        }) else {
            return;
        };
        if self.http.is_reply_alive(reply) {
            self.send_reply(reply, Response::json(200, &body));
        }
    }

    fn close_stream(&mut self, stream_id: &str, why: &str) {
        if self.streams.get(stream_id).is_none_or(|s| s.closed) {
            return;
        }
        if let Some(s) = self.streams.get_mut(stream_id) {
            s.closed = true;
            s.why = why.to_owned();
        }
        self.fail_app_calls(
            stream_id,
            control_error::NOT_READY,
            &format!("The agent's connection to the app on the device ended ({why})"),
        );
        self.revoke_app_grants(stream_id);
        self.turns_failed(stream_id, why);
        self.end_command_terminals(stream_id);
        if let Some(s) = self.streams.get_mut(stream_id) {
            s.prompts.clear();
            s.asked.clear();
            s.held.clear();
            s.holding = false;
            s.hold_deadline = None;
            s.hold_sync_ticket = None;
            s.pending_code.clear();
            if let Some(mut proc) = s.process.take()
                && proc.is_running()
            {
                proc.close_stdin();
                proc.terminate();
            }
        }
        self.say(&format!("{stream_id} ended: {why}"));
        self.answer_waiter(stream_id);
    }

    fn remove_stream(&mut self, stream_id: &str) {
        if !self.streams.contains_key(stream_id) {
            return;
        }
        self.fail_app_calls(
            stream_id,
            control_error::NOT_READY,
            "The agent's connection to the app ended",
        );
        self.revoke_app_grants(stream_id);
        self.answer_waiter(stream_id);
        self.end_command_terminals(stream_id);
        if let Some(mut s) = self.streams.remove(stream_id)
            && let Some(mut proc) = s.process.take()
            && proc.is_running()
        {
            proc.kill();
        }
    }

    fn retire(&mut self, stream_id: &str, why: &str) {
        let Some((closed, retired, prompts_empty, device)) = self
            .streams
            .get(stream_id)
            .map(|s| (s.closed, s.retired, s.prompts.is_empty(), s.device.clone()))
        else {
            return;
        };
        if closed || retired {
            return;
        }
        if prompts_empty {
            self.close_stream(stream_id, why);
            self.remove_stream(stream_id);
            return;
        }
        let now_utc = self.clock.now_utc_ms();
        if let Some(s) = self.streams.get_mut(stream_id) {
            s.retired = true;
            s.retired_why = why.to_owned();
            s.retired_at_ms = now_utc;
        }
        self.say(&format!("{stream_id}: {why}; it ends after its turn"));
        let dev_name = self.paired_name(&device);
        self.fail_app_calls(
            stream_id,
            control_error::NOT_READY,
            &format!(
                "The app on {dev_name} is not connected now (it was closed, or it lost the network): its tools reach it again in the next turn the app sends"
            ),
        );
        if self.options.question_wait_ms <= 0 {
            let mut sessions = BTreeSet::new();
            while let Some(session) = self
                .streams
                .get(stream_id)
                .and_then(|s| s.asked.first().map(|q| q.session.clone()))
            {
                sessions.insert(session);
                let mut outcome = Object::new();
                outcome.insert("outcome", "cancelled");
                self.answer_question(stream_id, 0, &outcome);
            }
            for session in sessions {
                self.questions_changed(stream_id, &session);
            }
        } else if let Some(s) = self.streams.get_mut(stream_id) {
            for q in &mut s.asked {
                q.heard_ms = now_utc;
            }
        }
        if let Some(s) = self.streams.get_mut(stream_id) {
            s.out.clear();
            s.out_bytes = 0;
        }
        self.answer_waiter(stream_id);
    }

    // ---- Kept turns & waiting questions ---------------------------------------------------------

    fn turn_started(&mut self, stream_id: &str, params: &Object, prompt: &str) {
        let session = params.value("sessionId").to_qstring();
        if session.is_empty() {
            return;
        }
        let Some(device) = self.streams.get(stream_id).map(|s| s.device.clone()) else {
            return;
        };
        let turn_id = left(
            &params
                .value("_meta")
                .to_object()
                .value(TURN_META_KEY)
                .to_qstring(),
            200,
        )
        .to_owned();
        let t = HostTurn {
            device: device.clone(),
            session: session.clone(),
            stream: stream_id.to_owned(),
            prompt: prompt.to_owned(),
            id: turn_id,
            state: HostTurnState::Running,
            started_ms: Some(self.clock.now_utc_ms()),
            ..HostTurn::default()
        };
        let key = turn_key(&device, &session);
        self.turns.insert(key.clone(), t);

        let mine = self.turns.values().filter(|x| x.device == device).count();
        if mine > MAX_TURNS_PER_DEVICE {
            let mut ended: Vec<(i64, String)> = self
                .turns
                .iter()
                .filter(|(_, x)| x.device == device && x.state != HostTurnState::Running)
                .map(|(k, x)| (x.ended_ms.unwrap_or(0), k.clone()))
                .collect();
            ended.sort();
            let drop_count = mine - MAX_TURNS_PER_DEVICE;
            for (_, old_key) in ended.into_iter().take(drop_count) {
                self.turns.remove(&old_key);
            }
        }
        self.turn_changed(&key);
    }

    fn turn_update(&mut self, stream_id: &str, params: &Object) {
        let Some(device) = self.streams.get(stream_id).map(|s| s.device.clone()) else {
            return;
        };
        let key = turn_key(&device, &params.value("sessionId").to_qstring());
        let Some(t) = self.turns.get_mut(&key) else {
            return;
        };
        if t.stream != stream_id || t.state != HostTurnState::Running {
            return;
        }
        let update = params.value("update").to_object();
        let kind = update.value("sessionUpdate").to_qstring();
        if kind == "agent_message_chunk" {
            let content = update.value("content").to_object();
            if content.value("type").as_str() == Some("text") {
                let current_len = utf16_len(&t.text);
                if current_len < MAX_TURN_TEXT_CHARS {
                    let chunk = content.value("text").to_qstring();
                    t.text
                        .push_str(left(&chunk, MAX_TURN_TEXT_CHARS - current_len));
                }
            }
        } else if kind == "tool_call" || kind == "tool_call_update" {
            let title_raw = update.value("title").to_qstring();
            let title = left(title_raw.trim(), 500).to_owned();
            if kind == "tool_call" && !title.is_empty() && t.tools.len() < MAX_TURN_TOOLS {
                t.tools.push(title.clone());
            }
            let call_raw = update.value("toolCallId").to_qstring();
            let call = left(&call_raw, 200).to_owned();
            if !title.is_empty()
                && !call.is_empty()
                && (t.tool_titles.len() < 4 * MAX_TURN_TOOLS || t.tool_titles.contains_key(&call))
            {
                t.tool_titles.insert(call, title);
            }
        }
    }

    fn turn_ended(&mut self, stream_id: &str, prompt: &str, response: &Object) {
        let matched_key = self
            .turns
            .iter()
            .find(|(_, t)| {
                t.stream == stream_id && t.prompt == prompt && t.state == HostTurnState::Running
            })
            .map(|(k, _)| k.clone());
        let Some(key) = matched_key else {
            return;
        };
        let now_utc = self.clock.now_utc_ms();
        let session = {
            let t = self.turns.get_mut(&key).expect("present");
            t.ended_ms = Some(now_utc);
            t.asking = false;
            t.question = Object::new();
            if response.contains_key("error") {
                let e = response.value("error").to_object();
                t.state = HostTurnState::Failed;
                t.error = e.value("message").to_qstring();
                if t.error.is_empty() {
                    t.error = format!("error {}", e.value("code").to_int());
                }
            } else {
                t.state = HostTurnState::Done;
                t.stop_reason = response
                    .value("result")
                    .to_object()
                    .value("stopReason")
                    .to_qstring();
            }
            t.session.clone()
        };
        if let Some(s) = self.streams.get_mut(stream_id) {
            s.asked.retain(|q| q.session != session);
        }
        self.turn_changed(&key);
    }

    fn turns_failed(&mut self, stream_id: &str, why: &str) {
        let now_utc = self.clock.now_utc_ms();
        let mut changed = Vec::new();
        for (key, t) in &mut self.turns {
            if t.stream != stream_id || t.state != HostTurnState::Running {
                continue;
            }
            t.state = HostTurnState::Failed;
            t.error = why.to_owned();
            t.ended_ms = Some(now_utc);
            t.asking = false;
            t.question = Object::new();
            changed.push(key.clone());
        }
        for key in changed {
            self.turn_changed(&key);
        }
    }

    fn turn_changed(&mut self, key: &str) {
        let mut keep = Vec::with_capacity(self.turn_waiters.len());
        let mut notify = Vec::new();
        for w in std::mem::take(&mut self.turn_waiters) {
            if w.key == key {
                notify.push(w);
            } else {
                keep.push(w);
            }
        }
        self.turn_waiters = keep;
        for w in notify {
            if !self.http.is_reply_alive(w.reply) {
                continue;
            }
            let resp = match self.turns.get(key) {
                Some(t) => Response::json(200, &t.to_json()),
                None => api_error(
                    404,
                    "no_turn",
                    "This computer knows no turn of that session",
                ),
            };
            self.send_reply(w.reply, resp);
        }
    }

    fn questions_changed(&mut self, stream_id: &str, session: &str) {
        let Some(device) = self.streams.get(stream_id).map(|s| s.device.clone()) else {
            return;
        };
        let key = turn_key(&device, session);
        let Some(t) = self.turns.get(&key) else {
            return;
        };
        if t.stream != stream_id || t.state != HostTurnState::Running {
            return;
        }
        let next_question = self
            .streams
            .get(stream_id)
            .and_then(|s| s.asked.iter().find(|q| q.session == session))
            .map(|first| {
                let mut call = first.params.value("toolCall").to_object();
                if call.value("title").to_qstring().trim().is_empty() {
                    let call_id = call.value("toolCallId").to_qstring();
                    if let Some(title) = t.tool_titles.get(&call_id)
                        && !title.is_empty()
                    {
                        call.insert("title", title.as_str());
                    }
                }
                let mut q = Object::new();
                q.insert("id", first.key.as_str());
                q.insert("toolCall", call);
                q.insert("options", first.params.value("options").clone());
                q
            });
        let asking = next_question.is_some();
        let question = next_question.unwrap_or_default();
        let changed = if let Some(t) = self.turns.get_mut(&key) {
            if t.asking == asking && t.question == question {
                false
            } else {
                t.asking = asking;
                t.question = question;
                true
            }
        } else {
            false
        };
        if changed {
            self.turn_changed(&key);
        }
    }

    fn answer_question(&mut self, stream_id: &str, index: usize, outcome: &Object) {
        let now_utc = self.clock.now_utc_ms();
        let id = {
            let Some(s) = self.streams.get_mut(stream_id) else {
                return;
            };
            if index >= s.asked.len() {
                return;
            }
            let q = s.asked.remove(index);
            if s.retired {
                s.retired_at_ms = now_utc;
            }
            q.id
        };
        let mut result = Object::new();
        result.insert("outcome", outcome.clone());
        self.respond_agent(stream_id, &id, Value::Object(result));
    }

    fn answer_turn_question(&mut self, key: &str, request: &Request) -> Response {
        let body = parse(&request.body)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let question = body.value("question").to_qstring();
        let option = body.value("optionId").to_qstring();

        let found = self.turns.get(key).and_then(|t| {
            if t.state != HostTurnState::Running {
                return None;
            }
            let s = self.streams.get(&t.stream)?;
            if s.closed {
                return None;
            }
            let idx = s
                .asked
                .iter()
                .position(|q| q.key == question && q.session == t.session)?;
            let known = !option.is_empty()
                && s.asked[idx]
                    .params
                    .value("options")
                    .items()
                    .iter()
                    .any(|o| o.to_object().value("optionId").as_str() == Some(option.as_str()));
            Some((t.stream.clone(), t.session.clone(), idx, known))
        });

        let Some((stream_id, session, idx, known)) = found else {
            return api_error(
                404,
                "no_question",
                "That question does not wait any more: it was answered, or it waited too long",
            );
        };
        let mut outcome = Object::new();
        if known {
            outcome.insert("outcome", "selected");
            outcome.insert("optionId", option.as_str());
        } else {
            outcome.insert("outcome", "cancelled");
        }
        self.answer_question(&stream_id, idx, &outcome);
        self.say(&format!(
            "{stream_id}: the device answered a question of session {} ({})",
            left(&session, 100),
            if known {
                left(&option, 100)
            } else {
                "cancelled"
            }
        ));
        self.questions_changed(&stream_id, &session);
        let obj = self
            .turns
            .get(key)
            .map(HostTurn::to_json)
            .unwrap_or_default();
        Response::json(200, &obj)
    }

    fn expire_questions(&mut self, stream_id: &str) {
        let now_utc = self.clock.now_utc_ms();
        let (closed, retired, last_seen, device, fetching) = {
            let Some(s) = self.streams.get(stream_id) else {
                return;
            };
            if s.closed || s.asked.is_empty() {
                return;
            }
            let fetching = !s.retired && s.waiter.is_some_and(|(r, _)| self.http.is_reply_alive(r));
            (
                s.closed,
                s.retired,
                s.last_seen_ms,
                s.device.clone(),
                fetching,
            )
        };
        if closed {
            return;
        }
        let mut expired: Vec<(usize, String, i64)> = Vec::new();
        if let Some(s) = self.streams.get_mut(stream_id) {
            for (i, q) in s.asked.iter_mut().enumerate().rev() {
                let key = turn_key(&device, &q.session);
                let has_turn_waiter = self
                    .turn_waiters
                    .iter()
                    .any(|w| w.key == key && self.http.is_reply_alive(w.reply));
                if fetching || has_turn_waiter {
                    q.heard_ms = now_utc;
                }
                let heard = if retired {
                    q.heard_ms
                } else {
                    q.heard_ms.max(last_seen)
                };
                let waited = now_utc.saturating_sub(heard);
                if waited > self.options.question_wait_ms {
                    expired.push((i, q.session.clone(), waited / 60_000));
                }
            }
        }
        let mut changed = BTreeSet::new();
        for (idx, session, mins) in expired {
            self.say(&format!(
                "{stream_id}: a question of the agent waited {mins} minutes for the device: answered \"cancelled\""
            ));
            changed.insert(session);
            let mut outcome = Object::new();
            outcome.insert("outcome", "cancelled");
            self.answer_question(stream_id, idx, &outcome);
        }
        for session in changed {
            self.questions_changed(stream_id, &session);
        }
    }

    fn forget_turns(&mut self) {
        let now_utc = self.clock.now_utc_ms();
        let gone: Vec<String> = self
            .turns
            .iter()
            .filter(|(_, t)| {
                t.state != HostTurnState::Running
                    && t.ended_ms
                        .is_some_and(|e| now_utc.saturating_sub(e) > TURN_KEPT_MS)
            })
            .map(|(k, _)| k.clone())
            .collect();
        for key in gone {
            self.turns.remove(&key);
            self.turn_changed(&key);
        }
    }

    fn session_turn(
        &mut self,
        device: &PairedDevice,
        session: &str,
        request: &Request,
        reply: Reply,
    ) {
        let key = turn_key(&device.id, session);
        let Some((state, stream_id)) = self.turns.get(&key).map(|t| (t.state, t.stream.clone()))
        else {
            self.send_reply(
                reply,
                api_error(
                    404,
                    "no_turn",
                    "This computer knows no turn of that session (it was started again, or the turn ended long ago)",
                ),
            );
            return;
        };

        if request.method == "DELETE" {
            let active_stream = self.streams.get(&stream_id).is_some_and(|s| !s.closed);
            if state == HostTurnState::Running && active_stream {
                let mut params = Object::new();
                params.insert("sessionId", session);
                let mut cancel = Object::new();
                cancel.insert("jsonrpc", "2.0");
                cancel.insert("method", "session/cancel");
                cancel.insert("params", params);
                let queued = self
                    .streams
                    .get(&stream_id)
                    .is_some_and(|s| s.holding || !s.held.is_empty());
                if queued {
                    if let Some(s) = self.streams.get_mut(&stream_id) {
                        s.held.push_back(HeldMessage {
                            message: cancel,
                            ticket: 0,
                        });
                    }
                    self.flush_held(&stream_id);
                } else {
                    self.deliver(&stream_id, &cancel);
                }
                let cancel_indices: Vec<usize> = self
                    .streams
                    .get(&stream_id)
                    .map(|s| {
                        s.asked
                            .iter()
                            .enumerate()
                            .rev()
                            .filter(|(_, q)| q.session == session)
                            .map(|(i, _)| i)
                            .collect()
                    })
                    .unwrap_or_default();
                for idx in cancel_indices {
                    let mut outcome = Object::new();
                    outcome.insert("outcome", "cancelled");
                    self.answer_question(&stream_id, idx, &outcome);
                }
                self.questions_changed(&stream_id, session);
                self.say(&format!(
                    "{stream_id}: the turn of session {} stopped by the device",
                    left(session, 100)
                ));
            }
            self.send_reply(reply, Response::empty(204));
            return;
        }

        if request.method == "POST" {
            let resp = self.answer_turn_question(&key, request);
            self.send_reply(reply, resp);
            return;
        }

        let now_utc = self.clock.now_utc_ms();
        if let Some(s) = self.streams.get_mut(&stream_id) {
            for q in &mut s.asked {
                if q.session == session {
                    q.heard_ms = now_utc;
                }
            }
        }
        if state == HostTurnState::Running && self.streams.contains_key(&stream_id) {
            self.retire(&stream_id, "its device lost it");
        }
        let query = UrlQuery::from_query(&request.query);
        let wait = query
            .query_item_value("wait")
            .parse::<i32>()
            .unwrap_or(0)
            .clamp(0, self.options.max_wait_seconds);

        let current = self.turns.get(&key);
        if current.is_none_or(|t| t.state != HostTurnState::Running) || wait == 0 {
            let resp = match current {
                Some(t) => Response::json(200, &t.to_json()),
                None => api_error(
                    404,
                    "no_turn",
                    "This computer knows no turn of that session",
                ),
            };
            self.send_reply(reply, resp);
            return;
        }
        let deadline = self
            .clock
            .monotonic_ms()
            .saturating_add(u64::try_from(wait).unwrap_or(0) * 1000);
        self.turn_waiters.push(TurnWaiter {
            key,
            reply,
            deadline,
        });
    }

    // ---- Devices & App Chats --------------------------------------------------------------------

    fn devices_request(
        &mut self,
        device: &PairedDevice,
        parts: &[&str],
        request: &Request,
        reply: Reply,
    ) {
        let asker = Asker {
            id: device.id.clone(),
            scopes: device.scopes,
        };
        if parts.len() == 1 {
            let mut features = Vec::new();
            if self.app_linked() {
                features.push(CHATS_FEATURE.to_owned());
            }
            let self_device = RemoteDevice {
                id: "host".to_owned(),
                name: self.options.host_name.clone(),
                app: self.app_linked(),
                last_seen: Some(self.clock.now_utc_ms()),
                features,
                ..RemoteDevice::default()
            };
            let mut paired = HashMap::new();
            if let Some(store) = &self.store {
                for d in &store.state().devices {
                    paired.insert(d.id.clone(), d.name.clone());
                }
            }
            let resp = self.devices.list(&asker, self_device, &paired);
            self.send_reply(reply, resp);
            return;
        }
        if parts[1] == "inbox" {
            let wait = query_value(request, "wait")
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(0)
                .clamp(0, self.options.max_wait_seconds);
            self.devices.inbox(&device.id, wait, reply);
            return;
        }
        let Ok(Value::Object(body)) = parse(&request.body) else {
            self.send_reply(
                reply,
                api_error(400, "bad_request", "A JSON object is needed"),
            );
            return;
        };
        let resp = if parts[1] == "publish" {
            self.devices.publish(&device.id, &body)
        } else {
            self.devices.done(&device.id, &body)
        };
        self.send_reply(reply, resp);
    }

    fn device_chats_request(
        &mut self,
        device: &PairedDevice,
        target: &str,
        parts: &[&str],
        request: &Request,
        reply: Reply,
    ) {
        let asker = Asker {
            id: device.id.clone(),
            scopes: device.scopes,
        };
        if parts.len() == 1 {
            let since = query_value(request, "since")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(-1);
            let wait = query_value(request, "wait")
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(0)
                .clamp(0, self.options.max_wait_seconds);
            let path = query_value(request, "path").unwrap_or_default();
            self.devices
                .chats(&asker, target, since, wait, &path, reply);
            return;
        }
        if parts.len() == 2 && parts[1] == "page" {
            let path = query_value(request, "path").unwrap_or_default();
            if !is_remote_chat_path(&path) || is_encrypted_note_path(&path) {
                self.send_reply(
                    reply,
                    api_error(
                        400,
                        "bad_path",
                        "A conversation's page in the notebook's AI folder is needed",
                    ),
                );
                return;
            }
            let mut body = Object::new();
            body.insert("path", path.as_str());
            self.devices
                .relay(&asker, target, "chats/page", &body, reply);
            return;
        }
        if parts.len() == 2 && parts[1] == "picture" {
            self.send_reply(
                reply,
                api_error(
                    404,
                    "not_found",
                    "A published device's pictures are not relayed",
                ),
            );
            return;
        }
        let body = parse(&request.body)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        // (A device takes what is asked of it from its inbox, a few kilobytes a request.)
        if !matches!(body.value("pictures"), Value::Undefined | Value::Null)
            && body
                .value("pictures")
                .as_array()
                .is_none_or(|l| !l.is_empty())
        {
            self.send_reply(
                reply,
                api_error(
                    400,
                    "bad_pictures",
                    "A device that publishes its conversations here takes no pictures",
                ),
            );
            return;
        }
        self.devices
            .relay(&asker, target, &parts.join("/"), &body, reply);
    }

    fn handle_chat_page(&mut self, request: &Request, reply: Reply) {
        let path = query_value(request, "path").unwrap_or_default();
        if !is_remote_chat_path(&path) || is_encrypted_note_path(&path) {
            self.send_reply(
                reply,
                api_error(
                    400,
                    "bad_path",
                    "A conversation's page in the notebook's AI folder is needed",
                ),
            );
            return;
        }
        let vault_path = self.notebook_path(&path);
        if vault_path.is_empty() {
            self.send_reply(
                reply,
                api_error(
                    400,
                    "bad_path",
                    "A conversation's page in the notebook's AI folder is needed",
                ),
            );
            return;
        }
        let full = dir_file_path(&self.root, &vault_path);
        let file_size = self.fs.borrow().file_size(&full);
        if file_size.is_some_and(|size| size > MAX_REMOTE_PAGE_BYTES as u64) {
            self.send_reply(
                reply,
                api_error(
                    413,
                    "too_large",
                    &format!("The page is larger than {MAX_REMOTE_PAGE_BYTES} bytes"),
                ),
            );
            return;
        }
        let current = self.notebook.read(&vault_path);
        if current.exists {
            if current.byte_len > MAX_REMOTE_PAGE_BYTES {
                self.send_reply(
                    reply,
                    api_error(
                        413,
                        "too_large",
                        &format!("The page is larger than {MAX_REMOTE_PAGE_BYTES} bytes"),
                    ),
                );
                return;
            }
            let mut o = Object::new();
            o.insert("path", vault_path.as_str());
            o.insert("text", current.text.as_str());
            self.send_reply(reply, Response::json(200, &o));
            return;
        }
        // Fallback: ask the running desktop app over IPC (`chatRead`) for threads persisted in
        // `.brulion/chats/*.json` or active in-memory ACP sessions.
        if self.app_linked() {
            let mut params = Object::new();
            params.insert("path", vault_path.as_str());
            let timeout = self.chat_timeout_ms();
            self.relay_app(
                "chatRead",
                &params,
                timeout,
                reply,
                ChatCallKind::Page { path: vault_path },
            );
            return;
        }
        self.send_reply(
            reply,
            api_error(
                404,
                "not_found",
                &format!("No such conversation here: {vault_path}"),
            ),
        );
    }

    /// `GET chats/picture?name=`: the bytes of a picture sent to a conversation
    /// ([`is_chat_picture_path`]: nothing else of the notebook is given), said to be the format
    /// they are.
    fn chat_picture(&self, request: &Request) -> Response {
        let no_picture = || api_error(404, "not_found", "No such picture of a conversation here");
        let name = query_value(request, "name").unwrap_or_default();
        if !is_chat_picture_path(&name) || is_encrypted_note_path(&name) {
            return no_picture();
        }
        let vault_path = self.notebook_path(&name);
        if !is_chat_picture_path(&vault_path) {
            return no_picture();
        }
        let full = dir_file_path(&self.root, &vault_path);
        let fs = self.fs.borrow();
        let Some(size) = fs.file_size(&full) else {
            return no_picture();
        };
        if size > MAX_REMOTE_PICTURE_BYTES as u64 {
            return api_error(
                413,
                "too_large",
                &format!("The picture is larger than {MAX_REMOTE_PICTURE_BYTES} bytes"),
            );
        }
        let Ok(bytes) = fs.read(&full) else {
            return no_picture();
        };
        // (A picture by its bytes: a file only called one is not given.)
        let Some(mime) = remote_picture_mime(&bytes) else {
            return no_picture();
        };
        let mut resp = Response {
            status: 200,
            body: bytes,
            ..Response::default()
        };
        resp.headers.set("Content-Type", mime);
        resp.headers.set("X-Content-Type-Options", "nosniff");
        resp.headers.set("Cache-Control", "private, max-age=86400");
        resp
    }

    fn chat_timeout_ms(&self) -> u64 {
        self.options.app_call_timeout_ms + APP_CALL_MARGIN_MS
    }

    fn relay_app(
        &mut self,
        method: &str,
        params: &Object,
        timeout_ms: u64,
        reply: Reply,
        kind: ChatCallKind,
    ) {
        if !self.app_linked() {
            self.send_reply(reply, app_unavailable());
            return;
        }
        let now_mono = self.clock.monotonic_ms();
        let Some(app) = &mut self.app else {
            self.send_reply(reply, app_unavailable());
            return;
        };
        let call_id = app.call(method, params, timeout_ms, now_mono);
        let without_id = params.contains_key("id").then(|| {
            let mut plain = params.clone();
            plain.remove("id");
            plain.remove("from");
            (method.to_owned(), plain)
        });
        self.app_calls.insert(
            call_id,
            PendingChatCall {
                reply,
                kind,
                without_id,
            },
        );
    }

    fn finish_app_call(&mut self, pending: PendingChatCall, r: IpcResponse) {
        if let ChatCallKind::Live { poll_serial } = pending.kind {
            self.chat_polls.remove(&poll_serial);
        }
        if !self.http.is_reply_alive(pending.reply) {
            return;
        }
        if !r.ok {
            // An app older than the ids refused the call unread: it gets it as it knows it.
            if let Some((method, params)) = pending.without_id
                && refuses_message_id(&r)
            {
                let timeout = self.chat_timeout_ms();
                self.relay_app(&method, &params, timeout, pending.reply, pending.kind);
                return;
            }
            self.send_reply(pending.reply, app_error(&r));
            return;
        }
        let result = r.result.to_object();
        let resp = match pending.kind {
            ChatCallKind::Live { .. } => match RemoteChats::from_json(&result) {
                Some(chats) => Response::json(200, &chats.to_json()),
                None => api_error(502, "bad_answer", "The app's answer holds no revision"),
            },
            ChatCallKind::Page { path } => {
                if let Some(text) = result.value("text").as_str() {
                    if text.len() > MAX_REMOTE_PAGE_BYTES {
                        api_error(
                            413,
                            "too_large",
                            &format!("The page is larger than {MAX_REMOTE_PAGE_BYTES} bytes"),
                        )
                    } else {
                        let resolved = result.value("path").as_str().unwrap_or(&path);
                        let mut o = Object::new();
                        o.insert("path", resolved);
                        o.insert("text", text);
                        Response::json(200, &o)
                    }
                } else {
                    api_error(
                        404,
                        "not_found",
                        &format!("No such conversation here: {path}"),
                    )
                }
            }
            ChatCallKind::Start => {
                let p = result.value("path").to_qstring();
                if is_remote_chat_path(&p) {
                    let mut o = Object::new();
                    o.insert("path", p.as_str());
                    Response::json(200, &o)
                } else {
                    api_error(502, "bad_answer", "The app's answer names no conversation")
                }
            }
            ChatCallKind::Path { path } => path_answer(&path, &result, Object::new()),
            ChatCallKind::Flag { path, flag } => {
                let mut more = Object::new();
                more.insert(flag.as_str(), result.value(&flag).to_bool());
                path_answer(&path, &result, more)
            }
            ChatCallKind::Answer { path } => {
                let mut more = Object::new();
                more.insert("answered", true);
                path_answer(&path, &result, more)
            }
            ChatCallKind::Rename { path, title } => {
                let mut more = Object::new();
                let resolved_title = result
                    .value("title")
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&title);
                more.insert("title", resolved_title);
                path_answer(&path, &result, more)
            }
        };
        self.send_reply(pending.reply, resp);
    }

    fn chats_request(
        &mut self,
        device: &PairedDevice,
        parts: &[&str],
        request: &Request,
        reply: Reply,
    ) {
        let target = if request.method == "GET" {
            query_value(request, "device").unwrap_or_default()
        } else {
            parse(&request.body)
                .ok()
                .and_then(|v| v.as_object().cloned())
                .map(|o| o.value("device").to_qstring())
                .unwrap_or_default()
        };
        if !target.is_empty() && target != "host" {
            self.device_chats_request(device, &target, parts, request, reply);
            return;
        }

        let endpoint = parts.join("/");
        if let Some(needed) = scope_for(&endpoint)
            && !device.scopes.contains(needed)
        {
            let name = scope_names(Scopes::of(needed))
                .into_iter()
                .next()
                .unwrap_or_default();
            self.send_reply(reply, api_error(403, "scope", &name));
            return;
        }
        if !self.app_linked() {
            self.send_reply(reply, app_unavailable());
            return;
        }
        if parts.len() == 2 && parts[1] == "page" {
            self.handle_chat_page(request, reply);
            return;
        }
        if parts.len() == 2 && parts[1] == "picture" {
            let resp = self.chat_picture(request);
            self.send_reply(reply, resp);
            return;
        }
        if parts.len() == 1 {
            if parse_form(request.query.as_bytes()).is_none() {
                self.send_reply(
                    reply,
                    api_error(400, "bad_request", "The query is malformed"),
                );
                return;
            }
            let since_text = query_value(request, "since").unwrap_or_else(|| "-1".to_owned());
            let Ok(since) = since_text.parse::<i64>() else {
                self.send_reply(
                    reply,
                    api_error(
                        400,
                        "bad_request",
                        "since is a revision of an answer before (-1: none)",
                    ),
                );
                return;
            };
            if !(-1..=1_000_000_000_000_000).contains(&since) {
                self.send_reply(
                    reply,
                    api_error(
                        400,
                        "bad_request",
                        "since is a revision of an answer before (-1: none)",
                    ),
                );
                return;
            }
            let wait = query_value(request, "wait")
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(0)
                .clamp(0, self.options.max_wait_seconds);
            let path = query_value(request, "path").unwrap_or_default();
            if !path.is_empty() && !is_remote_chat_path(&path) {
                self.send_reply(
                    reply,
                    api_error(
                        400,
                        "bad_path",
                        "A conversation's page in the notebook's AI folder is needed",
                    ),
                );
                return;
            }
            let mine = self
                .chat_polls
                .values()
                .filter(|p| p.device == device.id)
                .count();
            if self.chat_polls.len() >= self.options.max_chat_polls
                || mine >= self.options.max_chat_polls_per_device
            {
                self.send_reply(
                    reply,
                    api_error(
                        429,
                        "too_many_requests",
                        "Too many requests wait for the app's conversations",
                    ),
                );
                return;
            }
            let mut params = Object::new();
            params.insert("since", since as f64);
            params.insert("timeout", wait * 1000);
            if !path.is_empty() {
                params.insert("path", path.as_str());
            }
            let serial = self.next_poll;
            self.next_poll += 1;
            self.chat_polls.insert(
                serial,
                ChatPoll {
                    device: device.id.clone(),
                    reply,
                },
            );
            let timeout = u64::try_from(wait).unwrap_or(0) * 1000 + APP_CALL_MARGIN_MS;
            self.relay_app(
                "chatLive",
                &params,
                timeout,
                reply,
                ChatCallKind::Live {
                    poll_serial: serial,
                },
            );
            return;
        }

        let Ok(Value::Object(body)) = parse(&request.body) else {
            self.send_reply(
                reply,
                api_error(400, "bad_request", "A JSON object is needed"),
            );
            return;
        };
        let action = parts[1];
        if action == "start" {
            let params = match chat_start_params(&device.id, &body) {
                Ok(p) => p,
                Err(resp) => {
                    self.send_reply(reply, resp);
                    return;
                }
            };
            let proj_label = params.value("project").to_qstring();
            let scope_label = if proj_label.is_empty() {
                "Notes"
            } else {
                proj_label.as_str()
            };
            self.say(&format!(
                "{} ({}) starts a thread of {} in the app",
                device.name, device.id, scope_label
            ));
            let timeout = self.chat_timeout_ms();
            self.relay_app("chatStart", &params, timeout, reply, ChatCallKind::Start);
            return;
        }
        let path = body.value("path").to_qstring();
        if !is_remote_chat_path(&path) {
            self.send_reply(
                reply,
                api_error(
                    400,
                    "bad_path",
                    "A conversation's page in the notebook's AI folder is needed",
                ),
            );
            return;
        }
        let timeout = self.chat_timeout_ms();
        match action {
            "send" => {
                let params = match chat_send_params(&device.id, &path, &body) {
                    Ok(p) => p,
                    Err(resp) => {
                        self.send_reply(reply, resp);
                        return;
                    }
                };
                let mode = params.value("mode").to_qstring();
                let pics = params.value("pictures").items().len();
                let mode_part = if mode.is_empty() {
                    String::new()
                } else {
                    format!(" ({mode})")
                };
                let pics_part = if pics == 0 {
                    String::new()
                } else {
                    format!(", {pics} picture(s)")
                };
                self.say(&format!(
                    "{} ({}) sends a message to {path}{mode_part}{pics_part}",
                    device.name, device.id
                ));
                self.relay_app(
                    "chatSend",
                    &params,
                    timeout,
                    reply,
                    ChatCallKind::Path { path },
                );
            }
            "stop" => {
                self.say(&format!(
                    "{} ({}) stops the turn of {path}",
                    device.name, device.id
                ));
                let mut params = Object::new();
                params.insert("path", path.as_str());
                self.relay_app(
                    "chatStop",
                    &params,
                    timeout,
                    reply,
                    ChatCallKind::Flag {
                        path,
                        flag: "stopped".to_owned(),
                    },
                );
            }
            "answer" => {
                let opt = body.value("option");
                let Some(opt_str) = opt.as_str().filter(|s| !s.is_empty()) else {
                    self.send_reply(
                        reply,
                        api_error(400, "bad_option", "One of the question's options is needed"),
                    );
                    return;
                };
                self.say(&format!(
                    "{} ({}) answers the question of {path}",
                    device.name, device.id
                ));
                let mut params = Object::new();
                params.insert("path", path.as_str());
                params.insert("option", opt_str);
                self.relay_app(
                    "chatAnswer",
                    &params,
                    timeout,
                    reply,
                    ChatCallKind::Answer { path },
                );
            }
            "option" => {
                let opt = body.value("option");
                let val = body.value("value");
                let Some(opt_str) = opt.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                    self.send_reply(
                        reply,
                        api_error(
                            400,
                            "bad_option",
                            "The agent's option (option) and its value (value) are needed",
                        ),
                    );
                    return;
                };
                let Some(val_str) = val.as_str() else {
                    self.send_reply(
                        reply,
                        api_error(
                            400,
                            "bad_option",
                            "The agent's option (option) and its value (value) are needed",
                        ),
                    );
                    return;
                };
                self.say(&format!(
                    "{} ({}) sets the option {} of {path}",
                    device.name,
                    device.id,
                    left(opt_str, 100)
                ));
                let mut params = Object::new();
                params.insert("path", path.as_str());
                params.insert("option", opt_str);
                params.insert("value", val_str);
                self.relay_app(
                    "chatOption",
                    &params,
                    timeout,
                    reply,
                    ChatCallKind::Path { path },
                );
            }
            "resume" => {
                self.say(&format!(
                    "{} ({}) resumes the messages held in {path}",
                    device.name, device.id
                ));
                let mut params = Object::new();
                params.insert("path", path.as_str());
                self.relay_app(
                    "chatResume",
                    &params,
                    timeout,
                    reply,
                    ChatCallKind::Flag {
                        path,
                        flag: "resumed".to_owned(),
                    },
                );
            }
            "delete" => {
                self.say(&format!("{} ({}) deletes {path}", device.name, device.id));
                let mut params = Object::new();
                params.insert("path", path.as_str());
                self.relay_app(
                    "chatDelete",
                    &params,
                    timeout,
                    reply,
                    ChatCallKind::Flag {
                        path,
                        flag: "deleted".to_owned(),
                    },
                );
            }
            "rename" => {
                let Some(title) = body
                    .value("title")
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    self.send_reply(
                        reply,
                        api_error(400, "bad_params", "A new title (title) is needed"),
                    );
                    return;
                };
                self.say(&format!("{} ({}) renames {path}", device.name, device.id));
                let mut params = Object::new();
                params.insert("path", path.as_str());
                params.insert("title", title);
                self.relay_app(
                    "chatRename",
                    &params,
                    timeout,
                    reply,
                    ChatCallKind::Rename {
                        path,
                        title: title.to_owned(),
                    },
                );
            }
            _ => {
                self.send_reply(reply, api_error(404, "not_found", "Not found"));
            }
        }
    }

    // ---- App tunnel (`_brulion/app`) ------------------------------------------------------------

    fn paired_name(&self, device_id: &str) -> String {
        self.store
            .as_ref()
            .and_then(|st| {
                st.state()
                    .devices
                    .iter()
                    .find(|d| d.id == device_id)
                    .map(|d| d.name.clone())
            })
            .unwrap_or_default()
    }

    fn session_servers(
        &mut self,
        stream_id: &str,
        asked: Option<&AppSession>,
        code: bool,
        notes_asked: Option<bool>,
    ) -> Vec<Value> {
        let want_notes = notes_asked.unwrap_or(!code);
        let can_app = !self.mcp_servers.is_empty()
            && self.tunnel.is_some()
            && self.streams.get(stream_id).is_some_and(|s| s.app);
        let Some(asked) = asked.filter(|a| can_app && !a.is_empty()) else {
            return if want_notes {
                self.mcp_servers.clone()
            } else {
                Vec::new()
            };
        };
        let (agent_name, device_id) = match self.streams.get(stream_id) {
            Some(s) => (s.agent.name.clone(), s.device.clone()),
            None => return Vec::new(),
        };
        let dev_name = self.paired_name(&device_id);
        let mut make_grant = |scope: GrantScope| -> String {
            let token = self.tunnel.as_mut().expect("tunnel present").add_grant(
                &agent_name,
                scope,
                random_u32x8(),
            );
            self.tunnel_grants.insert(
                token.clone(),
                TunnelGrant {
                    stream: stream_id.to_owned(),
                    handle: asked.handle.clone(),
                    scope: if scope == GrantScope::Full {
                        APP_SCOPE_CONTROL.to_owned()
                    } else {
                        APP_SCOPE_CHAT.to_owned()
                    },
                    client: agent_name.clone(),
                },
            );
            if let Some(s) = self.streams.get_mut(stream_id) {
                s.app_grants.push_back(token.clone());
            }
            token
        };

        let mut server = tools_server(
            &self.options.tools_program,
            if want_notes { &self.root } else { "" },
        );
        let mut args = server.value("args").to_array();
        args.push(Value::from(if asked.control {
            "--app-control"
        } else {
            "--app-chat"
        }));
        let var = |name: &str, value: &str| {
            let mut o = Object::new();
            o.insert("name", name);
            o.insert("value", value);
            Value::Object(o)
        };
        let mut env = vec![
            var(SOCKET_VARIABLE, &self.tunnel_key),
            var(CLIENT_VARIABLE, &agent_name),
            var(DEVICE_VARIABLE, &dev_name),
        ];
        if asked.control {
            let tok = make_grant(GrantScope::Full);
            env.push(var(TOKEN_VARIABLE, &tok));
        }
        if asked.chat {
            let tok = make_grant(GrantScope::Chat);
            env.push(var(CHAT_TOKEN_VARIABLE, &tok));
        }
        let mut dropped = Vec::new();
        if let Some(s) = self.streams.get_mut(stream_id) {
            while s.app_grants.len() > MAX_APP_GRANTS {
                if let Some(old) = s.app_grants.pop_front() {
                    dropped.push(old);
                }
            }
        }
        for old in dropped {
            self.tunnel_grants.remove(&old);
            if let Some(tunnel) = &mut self.tunnel {
                tunnel.revoke_grant(&old);
            }
        }
        server.insert("args", Value::Array(args));
        server.insert("env", Value::Array(env));
        let what = if asked.control && asked.chat {
            "its live tools and the chat's"
        } else if asked.control {
            "its live tools"
        } else {
            "the chat's tools"
        };
        self.say(&format!(
            "{stream_id}: a session asks for the app on the device ({what})"
        ));
        vec![Value::Object(server)]
    }

    fn revoke_app_grants(&mut self, stream_id: &str) {
        let grants: Vec<String> = self
            .streams
            .get_mut(stream_id)
            .map(|s| s.app_grants.drain(..).collect())
            .unwrap_or_default();
        for tok in grants {
            self.tunnel_grants.remove(&tok);
            if let Some(tunnel) = &mut self.tunnel {
                tunnel.revoke_grant(&tok);
            }
        }
    }

    fn send_to_device(&mut self, stream_id: &str, message: Object) {
        let size = compact_json(&message).len();
        if let Some(s) = self.streams.get_mut(stream_id) {
            let seq = s.next_seq;
            s.next_seq += 1;
            s.out.push_back((seq, message, size));
            s.out_bytes += size;
        }
        self.answer_waiter(stream_id);
    }

    fn tunnel_request(&mut self, request: &ControlRequest, reply: ControlReply) {
        let Some(grant) = self.tunnel_grants.get(&request.grant).cloned() else {
            if let Some(tunnel) = &mut self.tunnel {
                tunnel.answer_fail(
                    &reply,
                    control_error::UNAUTHORIZED,
                    "The token is no grant of this server",
                    &Object::new(),
                );
            }
            return;
        };
        if !request.granted {
            if let Some(tunnel) = &mut self.tunnel {
                tunnel.answer_fail(
                    &reply,
                    control_error::UNAUTHORIZED,
                    "The token is no grant of this server",
                    &Object::new(),
                );
            }
            return;
        }
        let device = self
            .streams
            .get(&grant.stream)
            .map(|s| self.paired_name(&s.device))
            .unwrap_or_default();

        if request.method == "hello" {
            let mut methods = Vec::new();
            for m in control_methods() {
                if (m.chat || !request.chat_only) && m.name != "quit" {
                    methods.push(Value::from(m.name));
                }
            }
            let mut res = Object::new();
            res.insert("protocol", CONTROL_PROTOCOL_VERSION);
            res.insert("app", "Brulion");
            res.insert("version", self.options.app_version.as_str());
            res.insert("platform", "acp-tunnel");
            res.insert("methods", Value::Array(methods));
            res.insert("client", grant.client.as_str());
            res.insert("granted", true);
            res.insert("device", device.as_str());
            if let Some(tunnel) = &mut self.tunnel {
                tunnel.answer_ok(&reply, &Value::Object(res));
            }
            return;
        }

        let Some((closed, retired, call_count)) = self
            .streams
            .get(&grant.stream)
            .map(|s| (s.closed, s.retired, s.app_calls.len()))
        else {
            let mut d = Object::new();
            d.insert("reason", "stream_ended");
            if let Some(tunnel) = &mut self.tunnel {
                tunnel.answer_fail(
                    &reply,
                    control_error::NOT_READY,
                    "The agent's connection to the app on the device ended",
                    &d,
                );
            }
            return;
        };
        if closed {
            let mut d = Object::new();
            d.insert("reason", "stream_ended");
            if let Some(tunnel) = &mut self.tunnel {
                tunnel.answer_fail(
                    &reply,
                    control_error::NOT_READY,
                    "The agent's connection to the app on the device ended",
                    &d,
                );
            }
            return;
        }
        if retired {
            let mut d = Object::new();
            d.insert("reason", "device_gone");
            d.insert("device", device.as_str());
            if let Some(tunnel) = &mut self.tunnel {
                tunnel.answer_fail(
                    &reply,
                    control_error::NOT_READY,
                    &format!(
                        "The app on {device} is not connected now (it was closed, or it lost the network): its tools reach it again in the next turn the app sends"
                    ),
                    &d,
                );
            }
            return;
        }
        if request.method == "quit" {
            if let Some(tunnel) = &mut self.tunnel {
                tunnel.answer_fail(
                    &reply,
                    control_error::REFUSED,
                    "An agent on another computer does not quit the app on the device",
                    &Object::new(),
                );
            }
            return;
        }
        if call_count >= self.options.max_app_calls {
            if let Some(tunnel) = &mut self.tunnel {
                tunnel.answer_fail(
                    &reply,
                    control_error::BUSY,
                    &format!(
                        "{} calls of the app on {device} wait for its answer already: wait for them first",
                        self.options.max_app_calls
                    ),
                    &Object::new(),
                );
            }
            return;
        }

        let mut params = request.params.clone();
        let mut path = String::new();
        if request.method == "screenshot" {
            path = params
                .remove("path")
                .map(|v| v.to_qstring().trim().to_owned())
                .unwrap_or_default();
            if !path.is_empty() {
                if !path.starts_with('/') || !path.to_ascii_lowercase().ends_with(".png") {
                    let mut d = Object::new();
                    d.insert("param", "path");
                    if let Some(tunnel) = &mut self.tunnel {
                        tunnel.answer_fail(
                            &reply,
                            control_error::BAD_PARAMS,
                            "The path is an absolute .png path",
                            &d,
                        );
                    }
                    return;
                }
                let dir = parent_dir(&path);
                if !self.fs.borrow().is_dir(&dir) {
                    let mut d = Object::new();
                    d.insert("param", "path");
                    if let Some(tunnel) = &mut self.tunnel {
                        tunnel.answer_fail(
                            &reply,
                            control_error::BAD_PARAMS,
                            &format!("The folder {dir} does not exist"),
                            &d,
                        );
                    }
                    return;
                }
            }
        }

        let call_num = self.next_app_call;
        self.next_app_call += 1;
        let call = AppCall {
            id: Value::from(format!("{APP_METHOD}#{}-{call_num}", self.tunnel_prefix)),
            handle: grant.handle,
            scope: grant.scope,
            method: request.method.clone(),
            params: params.clone(),
        };
        let key = id_key(&call.id);
        let timeout_ms =
            app_call_timeout_ms(&request.method, &params, self.options.app_call_timeout_ms);
        let deadline = self.clock.monotonic_ms().saturating_add(timeout_ms);
        if let Some(s) = self.streams.get_mut(&grant.stream) {
            s.app_calls.insert(
                key,
                AppPending {
                    reply,
                    deadline,
                    method: request.method.clone(),
                    path,
                },
            );
        }
        self.say(&format!(
            "{}: the agent's tools call the app on {device}: {}",
            grant.stream, request.method
        ));
        self.send_to_device(&grant.stream, call.to_message());
    }

    fn app_call_timed_out(&mut self, stream_id: &str, key: &str) {
        let Some((pending, device)) = self.streams.get_mut(stream_id).and_then(|s| {
            let p = s.app_calls.remove(key)?;
            Some((p, s.device.clone()))
        }) else {
            return;
        };
        let dev_name = self.paired_name(&device);
        self.say(&format!(
            "{stream_id}: the app on {dev_name} did not answer {} in time",
            pending.method
        ));
        let mut details = Object::new();
        details.insert("reason", "no_answer");
        details.insert("device", dev_name.as_str());
        if let Some(tunnel) = &mut self.tunnel {
            tunnel.answer_fail(
                &pending.reply,
                control_error::NOT_READY,
                &format!(
                    "The app on {dev_name} did not answer in time: it may be in the background, asleep or offline — try again, or ask the user to open the app"
                ),
                &details,
            );
        }
    }

    fn fail_app_calls(&mut self, stream_id: &str, code: &str, why: &str) {
        let calls: Vec<AppPending> = self
            .streams
            .get_mut(stream_id)
            .map(|s| s.app_calls.drain().map(|(_, v)| v).collect())
            .unwrap_or_default();
        if let Some(tunnel) = &mut self.tunnel {
            for pending in calls {
                tunnel.answer_fail(&pending.reply, code, why, &Object::new());
            }
        }
    }

    fn app_answered(&mut self, stream_id: &str, message: &Object) -> bool {
        let id = message.value("id");
        let Some(id_str) = id.as_str() else {
            return false;
        };
        if !message.value("method").to_qstring().is_empty()
            || self.tunnel_prefix.is_empty()
            || !id_str.starts_with(&format!("{APP_METHOD}#{}-", self.tunnel_prefix))
        {
            return false;
        }
        let key = id_key(id);
        let pending = self
            .streams
            .get_mut(stream_id)
            .and_then(|s| s.app_calls.remove(&key));
        let Some(pending) = pending else {
            self.say(&format!(
                "{stream_id}: a late answer of the app on the device dropped"
            ));
            return true;
        };
        let mut answer = AppAnswer::from_response(message);
        if answer.ok && pending.method == "screenshot" {
            let r = answer.result.to_object();
            let png = base64::decode_lenient(&to_latin1(&r.value("png").to_qstring()));
            let mut file = pending.path.clone();
            if file.is_empty() && !self.options.runtime_dir.is_empty() {
                let dir = dir_file_path(&self.options.runtime_dir, "brulion-screenshots");
                let _ = self.fs.borrow_mut().mkdir_all(&dir);
                let ts = self.clock.now_utc_ms();
                file = dir_file_path(&dir, &format!("screenshot-{ts}-{stream_id}.png"));
            }
            const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
            if png.len() > MAX_APP_PNG_BYTES || !png.starts_with(PNG_SIG) {
                answer = AppAnswer::failure(
                    control_error::FAILED,
                    "The app on the device sent no picture",
                    Object::new(),
                );
            } else if file.is_empty() {
                let mut d = Object::new();
                d.insert("param", "path");
                answer = AppAnswer::failure(
                    control_error::BAD_PARAMS,
                    "There is no private runtime folder ($XDG_RUNTIME_DIR): give a path",
                    d,
                );
            } else if self
                .fs
                .borrow_mut()
                .write_private_atomic(&file, &png)
                .is_err()
            {
                let mut d = Object::new();
                d.insert("path", file.as_str());
                answer = AppAnswer::failure(
                    control_error::FAILED,
                    &format!("Could not write {file}"),
                    d,
                );
            } else {
                let dev_name = self
                    .streams
                    .get(stream_id)
                    .map(|s| self.paired_name(&s.device))
                    .unwrap_or_default();
                let mut o = Object::new();
                o.insert("path", file.as_str());
                o.insert("width", r.value("width").clone());
                o.insert("height", r.value("height").clone());
                o.insert("devicePixelRatio", r.value("devicePixelRatio").clone());
                o.insert("device", dev_name.as_str());
                answer = AppAnswer::success(Value::Object(o));
            }
        }
        if let Some(tunnel) = &mut self.tunnel {
            if answer.ok {
                tunnel.answer_ok(&pending.reply, &answer.result);
            } else {
                tunnel.answer_fail(
                    &pending.reply,
                    &answer.code,
                    &answer.message,
                    &answer.details,
                );
            }
        }
        true
    }

    // ---- Agent <-> Device message pipeline ------------------------------------------------------

    fn handle_from_agent(&mut self, stream_id: &str, line: &[u8]) {
        let Ok(Value::Object(o)) = parse(line) else {
            self.say(&format!(
                "{stream_id}: a line of the agent that is no JSON-RPC message dropped"
            ));
            return;
        };
        if served_here(&o) {
            self.serve_agent_request(stream_id, &o);
            return;
        }
        let method = o.value("method").to_qstring();
        if method.is_empty() && o.contains_key("id") {
            let key = id_key(o.value("id"));
            if let Some(s) = self.streams.get_mut(stream_id)
                && let Some(place) = s.pending_code.remove(&key)
            {
                let session = o
                    .value("result")
                    .to_object()
                    .value("sessionId")
                    .to_qstring();
                if !session.is_empty() && utf16_len(&session) <= 500 {
                    s.code_sessions.insert(session.clone(), place);
                    s.code_order.retain(|x| x != &session);
                    s.code_order.push_back(session);
                }
            }
        }

        if method == "session/update" {
            self.turn_update(stream_id, &o.value("params").to_object());
        } else if method == "session/request_permission" && o.contains_key("id") {
            let retired = self.streams.get(stream_id).is_some_and(|s| s.retired);
            if retired && self.options.question_wait_ms <= 0 {
                let mut outcome = Object::new();
                outcome.insert("outcome", "cancelled");
                let mut res = Object::new();
                res.insert("outcome", outcome);
                self.respond_agent(stream_id, o.value("id"), Value::Object(res));
                return;
            }
            let params = o.value("params").to_object();
            let session = params.value("sessionId").to_qstring();
            let now_utc = self.clock.now_utc_ms();
            if let Some(s) = self.streams.get_mut(stream_id) {
                s.asked.push(AskedQuestion {
                    key: id_key(o.value("id")),
                    id: o.value("id").clone(),
                    session: session.clone(),
                    params,
                    heard_ms: now_utc,
                });
            }
            self.questions_changed(stream_id, &session);
            if retired {
                return;
            }
        } else if method.is_empty() && o.contains_key("id") {
            let key = id_key(o.value("id"));
            let was_prompt = self
                .streams
                .get_mut(stream_id)
                .is_some_and(|s| s.prompts.remove(&key));
            if was_prompt {
                self.turn_ended(stream_id, &key, &o);
                if let Some(sync) = &mut self.sync {
                    sync.sync_after_turn();
                }
                let retire_done = self.streams.get(stream_id).and_then(|s| {
                    (s.retired && s.prompts.is_empty()).then(|| s.retired_why.clone())
                });
                if let Some(why) = retire_done {
                    self.close_stream(stream_id, &why);
                    self.pending_removals.push(stream_id.to_owned());
                    return;
                }
            }
        }

        if self.streams.get(stream_id).is_some_and(|s| s.retired) {
            if !method.is_empty() && o.contains_key("id") {
                self.respond_agent_error(stream_id, o.value("id"), -32603, "The device is gone");
            }
            return;
        }

        let size = compact_json(&o).len();
        let overflow = if let Some(s) = self.streams.get_mut(stream_id) {
            let seq = s.next_seq;
            s.next_seq += 1;
            s.out.push_back((seq, o, size));
            s.out_bytes += size;
            s.out_bytes > self.options.max_buffer_bytes
        } else {
            false
        };
        if overflow {
            let mb = self.options.max_buffer_bytes >> 20;
            self.close_stream(
                stream_id,
                &format!("the device fetched nothing for too long ({mb} MiB waited for it)"),
            );
        }
    }

    fn send_to_agent(&mut self, stream_id: &str, message: &Object) {
        if self.app_answered(stream_id, message) {
            return;
        }
        let mut own = message.clone();
        let app_asked = take_app_session(&mut own);
        let notes_asked = take_notes_access_meta(&mut own);
        let mut malformed = false;
        let code = take_code_session(&mut own, &mut malformed);
        if code.is_some() || malformed {
            self.code_session_request(stream_id, own, code, app_asked, notes_asked);
            return;
        }
        let method = own.value("method").to_qstring();
        if method == "session/load" || method == "session/resume" {
            let session = own
                .value("params")
                .to_object()
                .value("sessionId")
                .to_qstring();
            if let Some(s) = self.streams.get_mut(stream_id) {
                s.code_sessions.remove(&session);
            }
        }
        let servers = self.session_servers(stream_id, app_asked.as_ref(), false, notes_asked);
        let Some(rewritten) = rewrite_for_agent(&own, &self.root, &servers) else {
            self.say(&format!(
                "{stream_id}: a message of the device that is no JSON-RPC message dropped"
            ));
            return;
        };

        if method.is_empty() && rewritten.contains_key("id") {
            let key = id_key(rewritten.value("id"));
            let removed_session = self.streams.get_mut(stream_id).and_then(|s| {
                let idx = s.asked.iter().position(|q| q.key == key)?;
                Some(s.asked.remove(idx).session)
            });
            if let Some(session) = removed_session {
                self.questions_changed(stream_id, &session);
            }
        }

        if method == "session/prompt" && rewritten.contains_key("id") {
            let prompt_key = id_key(rewritten.value("id"));
            let params = rewritten.value("params").to_object();
            if let Some(s) = self.streams.get_mut(stream_id) {
                s.prompts.insert(prompt_key.clone());
            }
            self.turn_started(stream_id, &params, &prompt_key);

            let already_holding = self.streams.get(stream_id).is_some_and(|s| s.holding);
            if !already_holding
                && let Some(sync) = &mut self.sync
                && let Some(sync_ticket) = sync.sync_before_turn()
            {
                let deadline = self
                    .clock
                    .monotonic_ms()
                    .saturating_add(self.options.sync_before_turn_ms);
                if let Some(s) = self.streams.get_mut(stream_id) {
                    s.holding = true;
                    s.hold_deadline = Some(deadline);
                    s.hold_sync_ticket = Some(sync_ticket);
                }
            }
            let session = params.value("sessionId").to_qstring();
            let is_code = self
                .streams
                .get(stream_id)
                .is_some_and(|s| s.code_sessions.contains_key(&session));
            if is_code {
                self.checkpoint_then_prompt(stream_id, rewritten, &session);
                return;
            }
        }
        self.deliver_in_order(stream_id, rewritten);
    }

    fn deliver_in_order(&mut self, stream_id: &str, message: Object) {
        let should_hold = self
            .streams
            .get(stream_id)
            .is_some_and(|s| s.holding || !s.held.is_empty());
        if should_hold {
            if let Some(s) = self.streams.get_mut(stream_id) {
                s.held.push_back(HeldMessage { message, ticket: 0 });
            }
            return;
        }
        self.deliver(stream_id, &message);
    }

    fn flush_held(&mut self, stream_id: &str) {
        loop {
            let next = match self.streams.get_mut(stream_id) {
                Some(s) if !s.holding => match s.held.front() {
                    Some(h) if h.ticket == 0 => s.held.pop_front().map(|h| h.message),
                    _ => None,
                },
                _ => None,
            };
            let Some(msg) = next else {
                break;
            };
            if !msg.is_empty() {
                self.deliver(stream_id, &msg);
            }
        }
    }

    fn release_held(&mut self, stream_id: &str) {
        if let Some(s) = self.streams.get_mut(stream_id) {
            if !s.holding {
                return;
            }
            s.holding = false;
            s.hold_deadline = None;
            s.hold_sync_ticket = None;
        }
        self.flush_held(stream_id);
    }

    fn deliver(&mut self, stream_id: &str, message: &Object) {
        let mut line = compact_json(message);
        line.push(b'\n');
        if let Some(s) = self.streams.get_mut(stream_id)
            && let Some(proc) = &mut s.process
            && proc.is_running()
        {
            proc.write_line(&line);
        }
    }

    fn respond_agent(&mut self, stream_id: &str, id: &Value, result: Value) {
        let mut msg = Object::new();
        msg.insert("jsonrpc", "2.0");
        msg.insert("id", id.clone());
        msg.insert("result", result);
        self.deliver(stream_id, &msg);
    }

    fn respond_agent_error(&mut self, stream_id: &str, id: &Value, code: i32, message: &str) {
        let mut err = Object::new();
        err.insert("code", code);
        err.insert("message", message);
        let mut msg = Object::new();
        msg.insert("jsonrpc", "2.0");
        msg.insert("id", id.clone());
        msg.insert("error", err);
        self.deliver(stream_id, &msg);
    }

    // ---- Code mode projects, worktrees, checkpoints & git ---------------------------------------

    fn scratch_place(&mut self, code: &CodeSession) -> Result<CodePlace, String> {
        let root = if self.options.scratch_root.is_empty() {
            default_scratch_root()
        } else {
            self.options.scratch_root.clone()
        };
        let folder = dir_file_path(&root, &code.thread);
        if self.fs.borrow_mut().mkdir_all(&folder).is_err() {
            return Err(format!(
                "No folder {folder} for the thread on this computer"
            ));
        }
        let real = self
            .fs
            .borrow()
            .canonicalize(&folder)
            .unwrap_or_else(|| clean_path(&folder));
        Ok(CodePlace {
            project: SCRATCH_PROJECT.to_owned(),
            folder: real,
            branch: String::new(),
        })
    }

    fn resolve_code_place(&mut self, code: &CodeSession, cont: PlaceContinuation) {
        if code.is_scratch() {
            match self.scratch_place(code) {
                Ok(place) => self.run_place_continuation(cont, Ok(place)),
                Err(err) => self.run_place_continuation(cont, Err(err)),
            }
            return;
        }
        let project = self.projects.as_mut().and_then(|p| p.find(&code.project));
        let Some(project) = project else {
            self.run_place_continuation(
                cont,
                Err(format!("This computer has no project {}", code.project)),
            );
            return;
        };
        let (project_folder, project_is_dir) = {
            let fs = self.fs.borrow();
            let c = fs.canonicalize(&project.path).unwrap_or_default();
            let d = !c.is_empty() && fs.is_dir(&c);
            (c, d)
        };
        if !project_is_dir {
            self.run_place_continuation(
                cont,
                Err(format!(
                    "The folder of the project {} is not there on this computer",
                    project.name
                )),
            );
            return;
        }
        let mut place = CodePlace {
            project: project.id.clone(),
            folder: project_folder.clone(),
            branch: String::new(),
        };
        if code.worktree.is_empty() {
            self.run_place_continuation(cont, Ok(place));
            return;
        }
        let (folder, is_dir) = {
            let fs = self.fs.borrow();
            let c = fs.canonicalize(&code.worktree).unwrap_or_default();
            let d = !c.is_empty() && fs.is_dir(&c);
            (c, d)
        };
        if !is_dir {
            self.run_place_continuation(
                cont,
                Err(format!(
                    "The worktree {} is not there on this computer",
                    code.worktree
                )),
            );
            return;
        }
        place.folder = folder.clone();
        place.branch = code.branch.clone();
        if folder == project_folder {
            self.run_place_continuation(cont, Ok(place));
            return;
        }
        let root_raw = if project.worktrees_root.is_empty() {
            default_worktrees_root()
        } else {
            project.worktrees_root.clone()
        };
        let root = self.fs.borrow().canonicalize(&root_raw).unwrap_or_default();
        if !root.is_empty() && folder.starts_with(&format!("{root}/{}/", project.id)) {
            self.run_place_continuation(cont, Ok(place));
            return;
        }
        let worktree_label = code.worktree.clone();
        match self.git.worktrees(&project_folder) {
            GitOp::Ready(list) => {
                self.finish_worktrees_check(place, &worktree_label, cont, list);
            }
            GitOp::Pending(ticket) => {
                self.pending_git.insert(
                    ticket,
                    PendingGit::WorktreesCheck {
                        place,
                        worktree_label,
                        cont: Box::new(cont),
                    },
                );
            }
        }
    }

    fn finish_worktrees_check(
        &mut self,
        place: CodePlace,
        worktree_label: &str,
        cont: PlaceContinuation,
        list: GitWorktreeList,
    ) {
        let matched = {
            let fs = self.fs.borrow();
            list.worktrees.iter().any(|w| {
                !w.bare
                    && fs
                        .canonicalize(&w.path)
                        .is_some_and(|real| real == place.folder)
            })
        };
        if matched {
            self.run_place_continuation(cont, Ok(place));
        } else {
            self.run_place_continuation(
                cont,
                Err(format!("{worktree_label} is no worktree of the project")),
            );
        }
    }

    fn run_place_continuation(&mut self, cont: PlaceContinuation, res: Result<CodePlace, String>) {
        match cont {
            PlaceContinuation::CodeSession {
                stream_id,
                ticket,
                message,
                app_asked,
                notes_asked,
            } => {
                let Some(idx) = self
                    .streams
                    .get(&stream_id)
                    .filter(|s| !s.closed)
                    .and_then(|s| s.held.iter().position(|h| h.ticket == ticket))
                else {
                    return;
                };
                let place = match res {
                    Ok(p) => p,
                    Err(err) => {
                        if let Some(s) = self.streams.get_mut(&stream_id) {
                            s.held.remove(idx);
                        }
                        self.refuse_code_session(
                            &stream_id,
                            message.value("id"),
                            &message.value("method").to_qstring(),
                            &err,
                        );
                        self.flush_held(&stream_id);
                        return;
                    }
                };
                let servers =
                    self.session_servers(&stream_id, app_asked.as_ref(), true, notes_asked);
                let rewritten =
                    rewrite_for_agent(&message, &place.folder, &servers).unwrap_or_default();
                let method = message.value("method").to_qstring();
                let session = message
                    .value("params")
                    .to_object()
                    .value("sessionId")
                    .to_qstring();
                if let Some(s) = self.streams.get_mut(&stream_id) {
                    if let Some(slot) = s.held.get_mut(idx) {
                        slot.ticket = 0;
                        slot.message = rewritten;
                    }
                    if method == "session/new" {
                        s.pending_code
                            .insert(id_key(message.value("id")), place.clone());
                    } else if !session.is_empty() && utf16_len(&session) <= 500 {
                        s.code_sessions.insert(session.clone(), place.clone());
                        s.code_order.retain(|x| x != &session);
                        s.code_order.push_back(session);
                    }
                    while s.code_order.len() > 256 {
                        if let Some(old) = s.code_order.pop_front() {
                            s.code_sessions.remove(&old);
                            s.checkpoints.remove(&old);
                        }
                    }
                    while s.pending_code.len() > 64 {
                        if let Some(k) = s.pending_code.keys().next().cloned() {
                            s.pending_code.remove(&k);
                        }
                    }
                }
                self.say(&format!(
                    "{stream_id}: a session of the project {} in {}",
                    place.project, place.folder
                ));
                self.flush_held(&stream_id);
            }
            PlaceContinuation::OpenTerminal {
                device_id,
                open,
                reply,
            } => {
                let resp = match res {
                    Ok(place) => self.terminals.open(&device_id, &place.folder, &open),
                    Err(err) => api_error(403, "not_a_worktree", &err),
                };
                self.send_reply(reply, resp);
            }
            PlaceContinuation::Branches { reply } => {
                let place = match res {
                    Ok(p) => p,
                    Err(err) => {
                        self.send_reply(reply, api_error(403, "not_a_worktree", &err));
                        return;
                    }
                };
                let folder = place.folder;
                match self.git.origin_head(&folder) {
                    GitOp::Ready(head) => self.finish_origin_head(reply, &folder, head),
                    GitOp::Pending(ticket) => {
                        self.pending_git
                            .insert(ticket, PendingGit::OriginHead { reply, folder });
                    }
                }
            }
            PlaceContinuation::Changes { reply, since } => {
                let place = match res {
                    Ok(p) => p,
                    Err(err) => {
                        self.send_reply(reply, api_error(403, "not_a_worktree", &err));
                        return;
                    }
                };
                if since.is_empty() {
                    match self.git.status(&place.folder) {
                        GitOp::Ready(r) => self.finish_changes(reply, r.ok, &r.error, &r.changes),
                        GitOp::Pending(ticket) => {
                            self.pending_git
                                .insert(ticket, PendingGit::ChangesStatus { reply });
                        }
                    }
                } else {
                    match self.git.changes_since(&place.folder, &since) {
                        GitOp::Ready(r) => self.finish_changes(reply, r.ok, &r.error, &r.changes),
                        GitOp::Pending(ticket) => {
                            self.pending_git
                                .insert(ticket, PendingGit::ChangesSince { reply });
                        }
                    }
                }
            }
            PlaceContinuation::Diff {
                reply,
                since,
                path,
                old_path,
            } => {
                let place = match res {
                    Ok(p) => p,
                    Err(err) => {
                        self.send_reply(reply, api_error(403, "not_a_worktree", &err));
                        return;
                    }
                };
                let dir = match path.rfind('/') {
                    Some(pos) => &path[..pos],
                    None => ".",
                };
                let check_dir = if dir == "." { &place.folder } else { dir };
                let safe = {
                    let fs = self.fs.borrow();
                    !code_file_path_with(&*fs, &place.folder, check_dir, false).is_empty()
                };
                if !safe {
                    self.send_reply(
                        reply,
                        api_error(400, "bad_path", "That is no path of the project"),
                    );
                    return;
                }
                let req = GitFileTextsRequest {
                    path,
                    old_path,
                    base: if since.is_empty() {
                        "HEAD".to_owned()
                    } else {
                        self.git.checkpoint_ref(&since)
                    },
                };
                match self.git.file_texts(&place.folder, &req) {
                    GitOp::Ready(texts) => self.finish_file_texts(reply, texts),
                    GitOp::Pending(ticket) => {
                        self.pending_git
                            .insert(ticket, PendingGit::FileTexts { reply });
                    }
                }
            }
            PlaceContinuation::Git { reply, request } => {
                let place = match res {
                    Ok(p) => p,
                    Err(err) => {
                        self.send_reply(reply, api_error(403, "not_a_worktree", &err));
                        return;
                    }
                };
                let changes = matches!(request.kind, GitKind::Commit | GitKind::Revert);
                if changes && self.turn_runs_in(&place.folder) {
                    self.send_reply(
                        reply,
                        api_error(
                            409,
                            "busy",
                            "A turn of an agent runs in that folder: wait for it, or stop it",
                        ),
                    );
                    return;
                }
                match self.git.repository(&place.folder) {
                    GitOp::Ready(info) => self.finish_repo_for_git(reply, *request, info),
                    GitOp::Pending(ticket) => {
                        self.pending_git
                            .insert(ticket, PendingGit::RepoForGit { reply, request });
                    }
                }
            }
        }
    }

    fn refuse_code_session(&mut self, stream_id: &str, id: &Value, method: &str, why: &str) {
        if self.streams.get(stream_id).is_none_or(|s| s.closed) {
            return;
        }
        self.say(&format!("{stream_id}: a thread's {method} refused: {why}"));
        if !id.is_undefined() && !id.is_null() {
            let mut err = Object::new();
            err.insert("code", INVALID_PARAMS);
            err.insert("message", why);
            let mut msg = Object::new();
            msg.insert("jsonrpc", "2.0");
            msg.insert("id", id.clone());
            msg.insert("error", err);
            self.send_to_device(stream_id, msg);
        }
    }

    fn code_session_request(
        &mut self,
        stream_id: &str,
        message: Object,
        code: Option<CodeSession>,
        app_asked: Option<AppSession>,
        notes_asked: Option<bool>,
    ) {
        let id = message.value("id").clone();
        let method = message.value("method").to_qstring();
        let Some(code) = code else {
            self.refuse_code_session(
                stream_id,
                &id,
                &method,
                "The request's project is none (brulion/code)",
            );
            return;
        };
        if self.projects.is_none() && !code.is_scratch() {
            self.refuse_code_session(
                stream_id,
                &id,
                &method,
                "This computer runs no threads of Code mode (acp serve without --projects)",
            );
            return;
        }
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        if let Some(s) = self.streams.get_mut(stream_id) {
            s.held.push_back(HeldMessage {
                message: Object::new(),
                ticket,
            });
        }
        self.resolve_code_place(
            &code,
            PlaceContinuation::CodeSession {
                stream_id: stream_id.to_owned(),
                ticket,
                message,
                app_asked,
                notes_asked,
            },
        );
    }

    fn checkpoint_then_prompt(&mut self, stream_id: &str, message: Object, session: &str) {
        let Some((place, device)) = self
            .streams
            .get(stream_id)
            .and_then(|s| Some((s.code_sessions.get(session)?.clone(), s.device.clone())))
        else {
            return;
        };
        let held_ticket = self.next_ticket;
        self.next_ticket += 1;
        let turn = left(
            &message
                .value("params")
                .to_object()
                .value("_meta")
                .to_object()
                .value(TURN_META_KEY)
                .to_qstring(),
            200,
        )
        .to_owned();
        let prompt = id_key(message.value("id"));
        if let Some(s) = self.streams.get_mut(stream_id) {
            s.held.push_back(HeldMessage {
                message,
                ticket: held_ticket,
            });
        }
        let cp_id = self.git.new_checkpoint_id();
        match self.git.checkpoint(&place.folder, &cp_id) {
            GitOp::Ready(outcome) => self.finish_checkpoint(
                stream_id,
                &device,
                held_ticket,
                session,
                &turn,
                &cp_id,
                &place,
                &prompt,
                outcome,
            ),
            GitOp::Pending(git_ticket) => {
                self.pending_git.insert(
                    git_ticket,
                    PendingGit::Checkpoint(Box::new(PendingCheckpoint {
                        stream_id: stream_id.to_owned(),
                        device,
                        ticket: held_ticket,
                        session: session.to_owned(),
                        turn,
                        id: cp_id,
                        place,
                        prompt,
                    })),
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_checkpoint(
        &mut self,
        stream_id: &str,
        device: &str,
        held_ticket: u64,
        session: &str,
        turn: &str,
        cp_id: &str,
        place: &CodePlace,
        prompt: &str,
        outcome: GitOutcome,
    ) {
        let Some(idx) = self
            .streams
            .get(stream_id)
            .filter(|s| !s.closed)
            .and_then(|s| s.held.iter().position(|h| h.ticket == held_ticket))
        else {
            return;
        };
        if outcome.ok {
            let at = iso_secs(self.clock.now_utc_ms());
            let c = RemoteCheckpoint {
                session: session.to_owned(),
                turn: turn.to_owned(),
                id: cp_id.to_owned(),
                at: at.clone(),
            };
            let tkey = turn_key(device, session);
            if let Some(kept) = self.turns.get_mut(&tkey)
                && kept.prompt == prompt
                && kept.stream == stream_id
            {
                kept.checkpoint = cp_id.to_owned();
                kept.checkpoint_at = at;
            }
            let retired = self.streams.get(stream_id).is_some_and(|s| s.retired);
            if !retired {
                self.send_to_device(stream_id, checkpoint_notification(&c));
            }
            let mut dropped = Vec::new();
            if let Some(s) = self.streams.get_mut(stream_id) {
                let list = s.checkpoints.entry(session.to_owned()).or_default();
                list.push_back(cp_id.to_owned());
                let keep = self.options.max_checkpoints.max(1);
                while list.len() > keep {
                    if let Some(old) = list.pop_front() {
                        dropped.push(old);
                    }
                }
            }
            if !dropped.is_empty() {
                self.git.drop_checkpoints(&place.folder, &dropped);
            }
            self.say(&format!(
                "{stream_id}: checkpoint {cp_id} of {} before a turn",
                place.folder
            ));
        } else {
            self.say(&format!(
                "{stream_id}: no checkpoint of {}: {}",
                place.folder,
                left(&outcome.message, 300)
            ));
        }
        if let Some(s) = self.streams.get_mut(stream_id)
            && let Some(slot) = s.held.get_mut(idx)
        {
            slot.ticket = 0;
        }
        self.flush_held(stream_id);
    }

    fn request_place(
        &mut self,
        project: &str,
        worktree: &str,
        reply: Reply,
        cont: PlaceContinuation,
    ) {
        let Some(projects) = &mut self.projects else {
            self.send_reply(
                reply,
                api_error(
                    404,
                    "no_projects",
                    "This computer offers no projects (acp serve without --projects)",
                ),
            );
            return;
        };
        if projects.find(project).is_none() {
            self.send_reply(
                reply,
                api_error(
                    404,
                    "unknown_project",
                    &format!("This computer has no project {}", left(project, 100)),
                ),
            );
            return;
        }
        let mut obj = Object::new();
        obj.insert("project", project);
        obj.insert("worktree", worktree);
        let Some(code) = CodeSession::from_json(&Value::Object(obj)) else {
            self.send_reply(
                reply,
                api_error(400, "bad_worktree", "The worktree is no absolute folder"),
            );
            return;
        };
        self.resolve_code_place(&code, cont);
    }

    fn open_terminal(
        &mut self,
        device: &PairedDevice,
        project: &str,
        request: &Request,
        reply: Reply,
    ) {
        if !device.scopes.contains(Scope::Start) {
            self.send_reply(reply, api_error(403, "scope", "start"));
            return;
        }
        let body = parse(&request.body)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let Some(open) = RemoteTerminalOpen::from_json(&body) else {
            self.send_reply(
                reply,
                api_error(400, "bad_terminal", "The terminal's request does not read"),
            );
            return;
        };
        if project == SCRATCH_PROJECT {
            let mut obj = Object::new();
            obj.insert("project", project);
            obj.insert("thread", open.thread.as_str());
            let Some(code) = CodeSession::from_json(&Value::Object(obj)) else {
                self.send_reply(
                    reply,
                    api_error(400, "bad_thread", "The thread's folder is no name"),
                );
                return;
            };
            let resp = match self.scratch_place(&code) {
                Ok(place) => self.terminals.open(&device.id, &place.folder, &open),
                Err(err) => api_error(500, "no_folder", &err),
            };
            self.send_reply(reply, resp);
            return;
        }
        let wt = open.worktree.clone();
        self.request_place(
            project,
            &wt,
            reply,
            PlaceContinuation::OpenTerminal {
                device_id: device.id.clone(),
                open,
                reply,
            },
        );
    }

    fn projects_request(
        &mut self,
        device: &PairedDevice,
        parts: &[&str],
        request: &Request,
        reply: Reply,
    ) {
        if parts.len() == 1 {
            let resp = self.project_list();
            self.send_reply(reply, resp);
            return;
        }
        let project = parts[1];
        if let Some(kind) = RemoteGitRequest::kind_of(parts[2]) {
            let body_val = parse(&request.body).unwrap_or(Value::Undefined);
            match RemoteGitRequest::from_json(kind, &body_val) {
                Ok(asked) => self.git_request(project, asked, reply),
                Err(code) => {
                    self.send_reply(
                        reply,
                        api_error(400, &code, &format!("The request does not read ({code})")),
                    );
                }
            }
            return;
        }
        match parts[2] {
            "worktrees" => self.create_worktree(device, project, request, reply),
            "changes" => self.project_changes(project, request, reply),
            "branches" => self.project_branches(project, reply),
            _ => self.project_diff(project, request, reply),
        }
    }

    fn project_list(&mut self) -> Response {
        let Some(store) = &mut self.projects else {
            return api_error(
                404,
                "no_projects",
                "This computer offers no projects (acp serve without --projects)",
            );
        };
        let list: Vec<Value> = store
            .projects()
            .iter()
            .map(|p| {
                let mut o = Object::new();
                o.insert("id", p.id.as_str());
                o.insert("name", p.name.as_str());
                o.insert("path", p.path.as_str());
                Value::Object(o)
            })
            .collect();
        let mut out = Object::new();
        out.insert("projects", Value::Array(list));
        Response::json(200, &out)
    }

    fn create_worktree(
        &mut self,
        device: &PairedDevice,
        project: &str,
        request: &Request,
        reply: Reply,
    ) {
        let parsed = parse(&request.body).ok();
        let body = parsed
            .as_ref()
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let title = simplified(&body.value("title").to_qstring());
        let from = body.value("base").to_qstring().trim().to_owned();
        if parsed.as_ref().is_none_or(|v| !v.is_object())
            || title.is_empty()
            || utf16_len(&title) > MAX_WORKTREE_TITLE_CHARS
        {
            self.send_reply(
                reply,
                api_error(
                    400,
                    "bad_title",
                    &format!("A title of 1 to {MAX_WORKTREE_TITLE_CHARS} characters is needed"),
                ),
            );
            return;
        }
        if !from.is_empty() && !is_valid_branch_name(&from) {
            self.send_reply(reply, api_error(400, "bad_base", "That is no branch"));
            return;
        }
        let id = match message_id_of(&body) {
            Ok(id) => id,
            Err(resp) => {
                self.send_reply(reply, resp);
                return;
            }
        };
        let Some(projects) = &mut self.projects else {
            self.send_reply(
                reply,
                api_error(
                    404,
                    "no_projects",
                    "This computer offers no projects (acp serve without --projects)",
                ),
            );
            return;
        };
        let Some(p) = projects.find(project) else {
            self.send_reply(
                reply,
                api_error(
                    404,
                    "unknown_project",
                    &format!("This computer has no project {}", left(project, 100)),
                ),
            );
            return;
        };
        let (folder, is_dir) = {
            let fs = self.fs.borrow();
            let c = fs.canonicalize(&p.path).unwrap_or_default();
            let d = !c.is_empty() && fs.is_dir(&c);
            (c, d)
        };
        if !is_dir {
            self.send_reply(
                reply,
                api_error(
                    409,
                    "no_folder",
                    "The folder of the project is not there on this computer",
                ),
            );
            return;
        }
        // Asked again for the same start: the worktree made for it, unless it was removed since.
        let ask = id.map(|id| WorktreeAsk {
            device: device.id.clone(),
            project: p.id.clone(),
            id,
            base: from.clone(),
        });
        if let Some(ask) = &ask {
            let now = self.clock.monotonic_ms();
            match self.worktree_asks.known(ask, reply, now) {
                AskedWorktree::New => {}
                AskedWorktree::Making => return,
                AskedWorktree::Made { folder, branch } => {
                    if self.fs.borrow().is_dir(&folder) {
                        self.send_reply(reply, worktree_answer(&folder, &branch));
                        return;
                    }
                    self.worktree_asks.forget(ask);
                }
            }
        }
        let fs_ref = self.fs.clone();
        let git = &self.git;
        let taken = |path: &str| {
            let name = path.rsplit('/').next().unwrap_or(path);
            fs_ref.borrow().exists(path) || git.has_branch(&folder, &format!("brulion/{name}"))
        };
        let place = worktree_place(&p.worktrees_root, &p.id, &title, Some(&taken));
        let parent = parent_dir(&place.folder);
        if self.fs.borrow_mut().mkdir_all(&parent).is_err() {
            self.send_reply(
                reply,
                api_error(500, "cannot_write", "The worktrees' folder cannot be made"),
            );
            return;
        }
        self.say(&format!(
            "a worktree of {} for a thread: {} on {}",
            p.id, place.folder, place.branch
        ));
        let base_ref = if from.is_empty() { "HEAD" } else { &from };
        if let Some(ask) = &ask {
            self.worktree_asks.making(ask);
        }
        match self
            .git
            .add_worktree(&folder, &place.folder, &place.branch, base_ref)
        {
            GitOp::Ready(outcome) => {
                self.finish_add_worktree(reply, &place.folder, &place.branch, ask, outcome)
            }
            GitOp::Pending(ticket) => {
                self.pending_git.insert(
                    ticket,
                    PendingGit::AddWorktree {
                        reply,
                        folder: place.folder,
                        branch: place.branch,
                        ask,
                    },
                );
            }
        }
    }

    fn finish_add_worktree(
        &mut self,
        reply: Reply,
        folder: &str,
        branch: &str,
        ask: Option<WorktreeAsk>,
        outcome: GitOutcome,
    ) {
        let mut replies = vec![reply];
        if let Some(ask) = ask {
            let made = outcome.ok.then_some((folder, branch));
            let now = self.clock.monotonic_ms();
            replies.extend(self.worktree_asks.finished(&ask, made, now));
        }
        if !outcome.ok {
            self.say(&format!(
                "worktree not made: {}",
                left(&outcome.message, 300)
            ));
        }
        for reply in replies {
            let resp = if outcome.ok {
                worktree_answer(folder, branch)
            } else {
                git_failed(&outcome.message)
            };
            self.send_reply(reply, resp);
        }
    }

    fn project_branches(&mut self, project: &str, reply: Reply) {
        self.request_place(project, "", reply, PlaceContinuation::Branches { reply });
    }

    fn finish_origin_head(&mut self, reply: Reply, folder: &str, head: Option<String>) {
        let origin_head = head
            .map(|h| h.split('\n').next().unwrap_or("").trim().to_owned())
            .unwrap_or_default();
        match self.git.branches(folder) {
            GitOp::Ready(list) => self.finish_branches(reply, &origin_head, list),
            GitOp::Pending(ticket) => {
                self.pending_git
                    .insert(ticket, PendingGit::Branches { reply, origin_head });
            }
        }
    }

    fn finish_branches(&mut self, reply: Reply, origin_head: &str, list: GitBranchList) {
        if !list.ok {
            self.send_reply(reply, git_failed(&list.error));
            return;
        }
        let picked = picker_branches(&list.branches, origin_head);
        let mut out: Vec<RemoteBranch> = picked
            .into_iter()
            .take(MAX_REMOTE_BRANCHES)
            .map(|p| RemoteBranch {
                name: p.branch.name,
                remote: p.branch.remote,
                current: p.branch.current,
                is_default: p.is_default,
            })
            .collect();
        out.truncate(MAX_REMOTE_BRANCHES);
        let mut obj = Object::new();
        obj.insert("branches", Value::Array(remote_branches_json(&out)));
        self.send_reply(reply, Response::json(200, &obj));
    }

    fn project_changes(&mut self, project: &str, request: &Request, reply: Reply) {
        let query = UrlQuery::from_query(&request.query);
        let since = percent_decoded(&query.query_item_value("since"));
        if !since.is_empty() && !is_valid_checkpoint_id(&since) {
            self.send_reply(
                reply,
                api_error(400, "bad_checkpoint", "That is no checkpoint"),
            );
            return;
        }
        let worktree = percent_decoded(&query.query_item_value("worktree"));
        self.request_place(
            project,
            &worktree,
            reply,
            PlaceContinuation::Changes { reply, since },
        );
    }

    fn finish_changes(&mut self, reply: Reply, ok: bool, error: &str, all: &[GitFileChange]) {
        if !ok {
            self.send_reply(reply, git_failed(error));
            return;
        }
        let mut list = Vec::new();
        for c in all.iter().take(MAX_REMOTE_CHANGES) {
            let mut o = Object::new();
            o.insert("path", c.path.as_str());
            o.insert("change", change_name(c.change));
            o.insert("additions", c.additions);
            o.insert("deletions", c.deletions);
            o.insert("binary", c.binary);
            if !c.old_path.is_empty() {
                o.insert("oldPath", c.old_path.as_str());
            }
            list.push(Value::Object(o));
        }
        let mut out = Object::new();
        out.insert("changes", Value::Array(list));
        out.insert("truncated", all.len() > MAX_REMOTE_CHANGES);
        self.send_reply(reply, Response::json(200, &out));
    }

    fn project_diff(&mut self, project: &str, request: &Request, reply: Reply) {
        let query = UrlQuery::from_query(&request.query);
        let since = percent_decoded(&query.query_item_value("since"));
        let path = percent_decoded(&query.query_item_value("path"));
        let old_path = percent_decoded(&query.query_item_value("oldPath"));
        if !since.is_empty() && !is_valid_checkpoint_id(&since) {
            self.send_reply(
                reply,
                api_error(400, "bad_checkpoint", "That is no checkpoint"),
            );
            return;
        }
        if !is_safe_relative_path(&path)
            || (!old_path.is_empty() && !is_safe_relative_path(&old_path))
        {
            self.send_reply(
                reply,
                api_error(400, "bad_path", "That is no path of the project"),
            );
            return;
        }
        let worktree = percent_decoded(&query.query_item_value("worktree"));
        self.request_place(
            project,
            &worktree,
            reply,
            PlaceContinuation::Diff {
                reply,
                since,
                path,
                old_path,
            },
        );
    }

    fn finish_file_texts(&mut self, reply: Reply, t: GitFileTexts) {
        if !t.ok {
            self.send_reply(reply, git_failed(&t.error));
            return;
        }
        let mut out = Object::new();
        out.insert("path", t.path.as_str());
        out.insert("oldText", t.old_text.as_str());
        out.insert("newText", t.new_text.as_str());
        out.insert("oldExists", t.old_exists);
        out.insert("newExists", t.new_exists);
        out.insert("binary", t.binary);
        out.insert("tooLarge", t.too_large);
        self.send_reply(reply, Response::json(200, &out));
    }

    fn turn_runs_in(&self, folder: &str) -> bool {
        let Some(wanted) = self.fs.borrow().canonicalize(folder) else {
            return false;
        };
        let fs = self.fs.borrow();
        for t in self.turns.values() {
            if t.state != HostTurnState::Running {
                continue;
            }
            if let Some(s) = self.streams.get(&t.stream)
                && let Some(place) = s.code_sessions.get(&t.session)
                && fs.canonicalize(&place.folder).as_deref() == Some(wanted.as_str())
            {
                return true;
            }
        }
        false
    }

    fn git_request(&mut self, project: &str, request: RemoteGitRequest, reply: Reply) {
        if let Some(code) = git_refusal(&request) {
            self.send_reply(
                reply,
                api_error(400, code, "That is no path of the project or no branch"),
            );
            return;
        }
        let worktree = request.worktree.clone();
        self.request_place(
            project,
            &worktree,
            reply,
            PlaceContinuation::Git {
                reply,
                request: Box::new(request),
            },
        );
    }

    fn finish_repo_for_git(&mut self, reply: Reply, request: RemoteGitRequest, info: GitRepoInfo) {
        if !info.is_repo || info.bare || info.top_level.is_empty() {
            self.send_reply(
                reply,
                api_error(
                    409,
                    "not_a_repository",
                    "The project's folder is no git repository",
                ),
            );
            return;
        }
        let top = info.top_level;
        self.say(&format!(
            "a device's {} in {top}",
            RemoteGitRequest::endpoint(request.kind)
        ));
        match request.kind {
            GitKind::Commit => match self.git.status(&top) {
                GitOp::Ready(s) => self.finish_commit_status(reply, &top, &request, s),
                GitOp::Pending(ticket) => {
                    self.pending_git.insert(
                        ticket,
                        PendingGit::CommitStatus {
                            reply,
                            top,
                            request: Box::new(request),
                        },
                    );
                }
            },
            GitKind::Push => match self.git.push(&top) {
                GitOp::Ready(o) => self.finish_push_done(reply, &top, o),
                GitOp::Pending(ticket) => {
                    self.pending_git
                        .insert(ticket, PendingGit::PushDone { reply, top });
                }
            },
            GitKind::PullRequest => match self.git.push(&top) {
                GitOp::Ready(o) => self.finish_pr_push_done(reply, &top, request, o),
                GitOp::Pending(ticket) => {
                    self.pending_git.insert(
                        ticket,
                        PendingGit::PrPushDone {
                            reply,
                            top,
                            request: Box::new(request),
                        },
                    );
                }
            },
            GitKind::Revert => match self.git.restore(&top, &request.checkpoint) {
                GitOp::Ready(report) => self.finish_restore_done(reply, report),
                GitOp::Pending(ticket) => {
                    self.pending_git
                        .insert(ticket, PendingGit::RestoreDone { reply });
                }
            },
        }
    }

    fn finish_commit_status(
        &mut self,
        reply: Reply,
        top: &str,
        request: &RemoteGitRequest,
        s: GitStatusReport,
    ) {
        if !s.ok {
            self.send_reply(reply, git_failed(&s.error));
            return;
        }
        let commit = commit_of(request, &s.changes);
        if commit.paths.is_empty() {
            self.send_reply(
                reply,
                api_error(409, "nothing_to_commit", "Nothing to commit"),
            );
            return;
        }
        let branch = if s.status.branch.detached {
            String::new()
        } else {
            s.status.branch.head
        };
        match self.git.commit(top, &commit) {
            GitOp::Ready(o) => self.finish_commit_done(reply, &branch, o),
            GitOp::Pending(ticket) => {
                self.pending_git
                    .insert(ticket, PendingGit::CommitDone { reply, branch });
            }
        }
    }

    fn finish_commit_done(&mut self, reply: Reply, branch: &str, o: GitOutcome) {
        if !o.ok {
            self.send_reply(reply, git_failed(&o.message));
            return;
        }
        let r = RemoteGitResult {
            message: o.message,
            commit: o.value,
            branch: branch.to_owned(),
            ..RemoteGitResult::default()
        };
        self.send_reply(reply, Response::json(200, &r.to_json()));
    }

    fn finish_push_done(&mut self, reply: Reply, top: &str, pushed: GitOutcome) {
        if !pushed.ok {
            self.send_reply(reply, git_failed(&pushed.message));
            return;
        }
        match self.git.status(top) {
            GitOp::Ready(s) => self.finish_push_status(reply, &pushed.message, s),
            GitOp::Pending(ticket) => {
                self.pending_git.insert(
                    ticket,
                    PendingGit::PushStatus {
                        reply,
                        message: pushed.message,
                    },
                );
            }
        }
    }

    fn finish_push_status(&mut self, reply: Reply, message: &str, s: GitStatusReport) {
        let branch = s.status.branch.head;
        let remote = remote_of_upstream(&s.status.branch.upstream, &branch);
        let r = RemoteGitResult {
            message: message.to_owned(),
            branch,
            remote,
            ..RemoteGitResult::default()
        };
        self.send_reply(reply, Response::json(200, &r.to_json()));
    }

    fn finish_pr_push_done(
        &mut self,
        reply: Reply,
        top: &str,
        request: RemoteGitRequest,
        pushed: GitOutcome,
    ) {
        if !pushed.ok {
            self.send_reply(
                reply,
                api_error(409, "push_failed", left(&pushed.message, 1000)),
            );
            return;
        }
        match self.git.status(top) {
            GitOp::Ready(s) => self.finish_pr_status(reply, top, request, s),
            GitOp::Pending(ticket) => {
                self.pending_git.insert(
                    ticket,
                    PendingGit::PrStatus {
                        reply,
                        top: top.to_owned(),
                        request: Box::new(request),
                    },
                );
            }
        }
    }

    fn finish_pr_status(
        &mut self,
        reply: Reply,
        top: &str,
        request: RemoteGitRequest,
        s: GitStatusReport,
    ) {
        let head = s.status.branch.head;
        match self.git.pull_request_target(top, &head) {
            GitOp::Ready(fork) => self.finish_pr_fork_target(reply, top, &head, &request, fork),
            GitOp::Pending(ticket) => {
                self.pending_git.insert(
                    ticket,
                    PendingGit::PrForkTarget {
                        reply,
                        top: top.to_owned(),
                        head,
                        request: Box::new(request),
                    },
                );
            }
        }
    }

    fn finish_pr_fork_target(
        &mut self,
        reply: Reply,
        top: &str,
        head: &str,
        request: &RemoteGitRequest,
        fork: ForkTarget,
    ) {
        let pr = GitPullRequest {
            title: request.title.trim().to_owned(),
            body: request.body.clone(),
            draft: request.draft,
            base: request.base.clone(),
            head: if fork.head.is_empty() {
                head.to_owned()
            } else {
                fork.head
            },
            repo: fork.repo,
        };
        match self.git.create_pull_request(top, &pr) {
            GitOp::Ready(o) => self.finish_pr_created(reply, head, o),
            GitOp::Pending(ticket) => {
                self.pending_git.insert(
                    ticket,
                    PendingGit::PrCreated {
                        reply,
                        head: head.to_owned(),
                    },
                );
            }
        }
    }

    fn finish_pr_created(&mut self, reply: Reply, head: &str, o: GitOutcome) {
        if !o.ok {
            self.send_reply(reply, git_failed(&o.message));
            return;
        }
        let number = pull_request_number(&o.url);
        let r = RemoteGitResult {
            message: o.message,
            branch: head.to_owned(),
            url: o.url,
            number,
            ..RemoteGitResult::default()
        };
        self.send_reply(reply, Response::json(200, &r.to_json()));
    }

    fn finish_restore_done(&mut self, reply: Reply, report: GitRestoreReport) {
        if !report.ok {
            self.send_reply(reply, git_failed(&report.error));
            return;
        }
        let mut msg = format!(
            "Put back {} files, deleted {}",
            report.restored.len(),
            report.removed.len()
        );
        if !report.kept.is_empty() {
            let shown: Vec<&str> = report.kept.iter().take(20).map(String::as_str).collect();
            msg.push_str(&format!("; left as they are: {}", shown.join(", ")));
        }
        let r = RemoteGitResult {
            message: msg,
            restored: report
                .restored
                .into_iter()
                .take(MAX_REMOTE_CHANGES)
                .collect(),
            removed: report
                .removed
                .into_iter()
                .take(MAX_REMOTE_CHANGES)
                .collect(),
            kept: report.kept.into_iter().take(MAX_REMOTE_CHANGES).collect(),
            ..RemoteGitResult::default()
        };
        self.send_reply(reply, Response::json(200, &r.to_json()));
    }

    // ---- Agent-to-host requests (`fs/*`, `terminal/*`) ------------------------------------------

    fn serve_agent_request(&mut self, stream_id: &str, request: &Object) {
        let id = request.value("id").clone();
        let method = request.value("method").to_qstring();
        let params = request.value("params").to_object();
        match method.as_str() {
            "fs/read_text_file" => self.read_file(stream_id, &id, &params),
            "fs/write_text_file" => self.write_file(stream_id, &id, &params),
            _ if method.starts_with("terminal/") => {
                self.terminal_request(stream_id, &id, &method, &params)
            }
            _ => self.respond_agent_error(
                stream_id,
                &id,
                METHOD_NOT_FOUND,
                &format!("Method not found: {method}"),
            ),
        }
    }

    fn code_session_of(&self, stream_id: &str, params: &Object) -> Option<CodePlace> {
        let session = params.value("sessionId").to_qstring();
        self.streams
            .get(stream_id)
            .and_then(|s| s.code_sessions.get(&session).cloned())
    }

    fn notebook_path(&self, file: &str) -> String {
        if self.root.is_empty() || file.is_empty() || file.contains('\0') {
            return String::new();
        }
        let combined = if file.starts_with('/') {
            file.to_owned()
        } else {
            dir_file_path(&self.root, file)
        };
        let full = clean_path(&combined);
        let prefix = if self.root.ends_with('/') {
            self.root.clone()
        } else {
            format!("{}/", self.root)
        };
        let Some(rel) = full.strip_prefix(&prefix) else {
            return String::new();
        };
        let fs = self.fs.borrow();
        let canonical_root = fs.canonicalize(&self.root);
        let mut probe = full.clone();
        while !fs.exists(&probe) {
            let parent = parent_dir(&probe);
            if parent == probe {
                break;
            }
            probe = parent;
        }
        if let (Some(croot), Some(real)) = (canonical_root, fs.canonicalize(&probe)) {
            let cprefix = if croot.ends_with('/') {
                croot.clone()
            } else {
                format!("{croot}/")
            };
            if real != croot && !real.starts_with(&cprefix) {
                return String::new();
            }
        }
        let norm = paths::normalize(rel);
        let first = norm.split('/').next().unwrap_or("");
        if norm.is_empty()
            || first == ".brulion"
            || first == TRASH_FOLDER
            || paths::is_ignored(&norm)
        {
            return String::new();
        }
        norm
    }

    fn read_file(&mut self, stream_id: &str, id: &Value, params: &Object) {
        if let Some(place) = self.code_session_of(stream_id, params)
            && !place.folder.is_empty()
        {
            self.read_code_file(stream_id, id, &place, params);
            return;
        }
        let path = self.notebook_path(&params.value("path").to_qstring());
        if path.is_empty() {
            let root = self.root.clone();
            self.respond_agent_error(
                stream_id,
                id,
                INVALID_PARAMS,
                &format!("Only files of the notebook can be read: {root}"),
            );
            return;
        }
        let current = self.notebook.read(&path);
        if !current.exists {
            self.respond_agent_error(
                stream_id,
                id,
                RESOURCE_NOT_FOUND,
                &format!("No such file: {path}"),
            );
            return;
        }
        let content = text_lines(
            &current.text,
            params.value("line").to_int(),
            params.value("limit").to_int(),
        );
        let mut res = Object::new();
        res.insert("content", content.as_str());
        self.respond_agent(stream_id, id, Value::Object(res));
    }

    fn write_file(&mut self, stream_id: &str, id: &Value, params: &Object) {
        if let Some(place) = self.code_session_of(stream_id, params)
            && !place.folder.is_empty()
        {
            self.write_code_file(stream_id, id, &place, params);
            return;
        }
        let path = self.notebook_path(&params.value("path").to_qstring());
        if path.is_empty() {
            let root = self.root.clone();
            self.respond_agent_error(
                stream_id,
                id,
                INVALID_PARAMS,
                &format!("Only files of the notebook can be written: {root}"),
            );
            return;
        }
        if is_encrypted_note_path(&path) {
            self.respond_agent_error(
                stream_id,
                id,
                INVALID_PARAMS,
                &format!("{path} is an encrypted page: it is changed only in Brulion"),
            );
            return;
        }
        let content = params.value("content").to_qstring();
        match self.notebook.write(&path, &content) {
            Ok(written) => {
                if written {
                    self.say(&format!("{stream_id} wrote {path}"));
                    if let Some(sync) = &mut self.sync {
                        sync.changed();
                    }
                }
                self.respond_agent(stream_id, id, Value::Null);
            }
            Err(err) => {
                let suffix = if err.is_empty() {
                    String::new()
                } else {
                    format!(": {err}")
                };
                self.respond_agent_error(
                    stream_id,
                    id,
                    -32603,
                    &format!("{path} could not be written{suffix}"),
                );
            }
        }
    }

    fn read_code_file(&mut self, stream_id: &str, id: &Value, place: &CodePlace, params: &Object) {
        let file = {
            let fs = self.fs.borrow();
            code_file_path_with(
                &*fs,
                &place.folder,
                &params.value("path").to_qstring(),
                false,
            )
        };
        if file.is_empty() {
            self.respond_agent_error(
                stream_id,
                id,
                INVALID_PARAMS,
                &format!(
                    "Only files of the project's folder can be read: {}",
                    place.folder
                ),
            );
            return;
        }
        let read_res = {
            let fs = self.fs.borrow();
            if fs.is_dir(&file) {
                Err("not a file".to_owned())
            } else if let Some(size) = fs.file_size(&file)
                && size > MAX_CODE_FILE_BYTES
            {
                let mb = MAX_CODE_FILE_BYTES >> 20;
                drop(fs);
                self.respond_agent_error(
                    stream_id,
                    id,
                    INVALID_PARAMS,
                    &format!("{file} is too big to read so ({mb} MiB at most)"),
                );
                return;
            } else {
                fs.read(&file)
            }
        };
        let Ok(bytes) = read_res else {
            self.respond_agent_error(
                stream_id,
                id,
                RESOURCE_NOT_FOUND,
                &format!("No such file: {file}"),
            );
            return;
        };
        let content = text_lines(
            &from_utf8(&bytes),
            params.value("line").to_int(),
            params.value("limit").to_int(),
        );
        let mut res = Object::new();
        res.insert("content", content.as_str());
        self.respond_agent(stream_id, id, Value::Object(res));
    }

    fn write_code_file(&mut self, stream_id: &str, id: &Value, place: &CodePlace, params: &Object) {
        let file = {
            let fs = self.fs.borrow();
            code_file_path_with(
                &*fs,
                &place.folder,
                &params.value("path").to_qstring(),
                true,
            )
        };
        if file.is_empty() {
            self.respond_agent_error(
                stream_id,
                id,
                INVALID_PARAMS,
                &format!(
                    "Only files of the project's folder (not of its .git) can be written: {}",
                    place.folder
                ),
            );
            return;
        }
        let content = params.value("content").to_qstring();
        if self
            .fs
            .borrow_mut()
            .write_atomic(&file, content.as_bytes())
            .is_err()
        {
            self.respond_agent_error(
                stream_id,
                id,
                -32603,
                &format!("{file} could not be written"),
            );
            return;
        }
        self.say(&format!("{stream_id} wrote {file}"));
        self.respond_agent(stream_id, id, Value::Null);
    }

    fn terminal_request(&mut self, stream_id: &str, id: &Value, method: &str, params: &Object) {
        if method == "terminal/create" {
            let command = params.value("command").to_qstring();
            let count = self.streams.get(stream_id).map_or(0, |s| s.terminals.len());
            if command.is_empty() || count >= MAX_TERMINALS {
                let msg = if command.is_empty() {
                    "No command"
                } else {
                    "Too many terminals"
                };
                self.respond_agent_error(stream_id, id, INVALID_PARAMS, msg);
                return;
            }
            let place = self.code_session_of(stream_id, params);
            let cwd_param = params.value("cwd").to_qstring();
            let cwd = if let Some(ref p) = place
                && !p.folder.is_empty()
            {
                let home = if cwd_param.is_empty() {
                    p.folder.clone()
                } else {
                    let fs = self.fs.borrow();
                    code_file_path_with(&*fs, &p.folder, &cwd_param, false)
                };
                if home.is_empty() || !self.fs.borrow().is_dir(&home) {
                    self.respond_agent_error(
                        stream_id,
                        id,
                        INVALID_PARAMS,
                        &format!(
                            "A command runs in the project's folder or a folder inside it: {}",
                            p.folder
                        ),
                    );
                    return;
                }
                home
            } else if cwd_param.is_empty() || !self.fs.borrow().is_dir(&cwd_param) {
                self.root.clone()
            } else {
                cwd_param
            };
            let args: Vec<String> = params
                .value("args")
                .items()
                .iter()
                .map(Value::to_qstring)
                .collect();
            let limit_raw = params.value("outputByteLimit").to_double();
            let limit = if limit_raw > 0.0 {
                limit_raw as usize
            } else {
                DEFAULT_OUTPUT_LIMIT
            };
            let env: Vec<(String, String)> = params
                .value("env")
                .items()
                .iter()
                .map(|v| {
                    let o = v.to_object();
                    (o.value("name").to_qstring(), o.value("value").to_qstring())
                })
                .collect();
            let term_id = format!("term-{}", self.next_terminal);
            self.next_terminal += 1;
            let agent_name = self
                .streams
                .get(stream_id)
                .map(|s| s.agent.name.clone())
                .unwrap_or_default();
            let mut cmd_display = command.clone();
            for a in &args {
                cmd_display.push(' ');
                cmd_display.push_str(a);
            }
            self.say(&format!(
                "{stream_id} {agent_name} runs {}",
                left(&cmd_display, 300)
            ));

            match self
                .commands
                .spawn(stream_id, &term_id, &command, &args, &cwd, &env)
            {
                Ok(process) => {
                    if let Some(s) = self.streams.get_mut(stream_id) {
                        s.terminals.insert(
                            term_id.clone(),
                            CommandTerminal {
                                process,
                                output: Vec::new(),
                                limit,
                                truncated: false,
                                ended: false,
                                exit_code: Value::Null,
                                signal: String::new(),
                                waiting: Vec::new(),
                            },
                        );
                    }
                }
                Err(err) => {
                    let mut out = err.into_bytes();
                    out.push(b'\n');
                    if let Some(s) = self.streams.get_mut(stream_id) {
                        s.terminals.insert(
                            term_id.clone(),
                            CommandTerminal {
                                process: Box::new(DeadCommandProcess),
                                output: out,
                                limit,
                                truncated: false,
                                ended: true,
                                exit_code: Value::from(127),
                                signal: String::new(),
                                waiting: Vec::new(),
                            },
                        );
                    }
                }
            }
            let mut res = Object::new();
            res.insert("terminalId", term_id.as_str());
            self.respond_agent(stream_id, id, Value::Object(res));
            return;
        }

        let term_id = params.value("terminalId").to_qstring();
        let exists = self
            .streams
            .get(stream_id)
            .is_some_and(|s| s.terminals.contains_key(&term_id));
        if !exists {
            self.respond_agent_error(
                stream_id,
                id,
                INVALID_PARAMS,
                &format!("No such terminal: {term_id}"),
            );
            return;
        }

        match method {
            "terminal/output" => {
                let Some(res) = self
                    .streams
                    .get(stream_id)
                    .and_then(|s| s.terminals.get(&term_id))
                    .map(|t| {
                        let exit = if t.ended {
                            let mut e = Object::new();
                            e.insert("exitCode", t.exit_code.clone());
                            e.insert(
                                "signal",
                                if t.signal.is_empty() {
                                    Value::Null
                                } else {
                                    Value::from(t.signal.as_str())
                                },
                            );
                            Value::Object(e)
                        } else {
                            Value::Null
                        };
                        let mut o = Object::new();
                        o.insert("output", from_utf8(&t.output));
                        o.insert("truncated", t.truncated);
                        o.insert("exitStatus", exit);
                        Value::Object(o)
                    })
                else {
                    return;
                };
                self.respond_agent(stream_id, id, res);
            }
            "terminal/wait_for_exit" => {
                let ended_val = self
                    .streams
                    .get_mut(stream_id)
                    .and_then(|s| s.terminals.get_mut(&term_id))
                    .and_then(|t| {
                        if t.ended {
                            let mut e = Object::new();
                            e.insert("exitCode", t.exit_code.clone());
                            e.insert(
                                "signal",
                                if t.signal.is_empty() {
                                    Value::Null
                                } else {
                                    Value::from(t.signal.as_str())
                                },
                            );
                            Some(Value::Object(e))
                        } else {
                            t.waiting.push(id.clone());
                            None
                        }
                    });
                if let Some(exit) = ended_val {
                    self.respond_agent(stream_id, id, exit);
                }
            }
            "terminal/kill" => {
                if let Some(s) = self.streams.get_mut(stream_id)
                    && let Some(t) = s.terminals.get_mut(&term_id)
                    && t.process.is_running()
                {
                    t.process.kill();
                }
                self.respond_agent(stream_id, id, Value::Null);
            }
            "terminal/release" => {
                let waiting = if let Some(s) = self.streams.get_mut(stream_id)
                    && let Some(mut t) = s.terminals.remove(&term_id)
                {
                    if t.process.is_running() {
                        t.process.kill();
                    }
                    t.waiting
                } else {
                    Vec::new()
                };
                for waiter in waiting {
                    let mut e = Object::new();
                    e.insert("exitCode", Value::Null);
                    e.insert("signal", "SIGKILL");
                    self.respond_agent(stream_id, &waiter, Value::Object(e));
                }
                self.respond_agent(stream_id, id, Value::Null);
            }
            _ => self.respond_agent_error(
                stream_id,
                id,
                METHOD_NOT_FOUND,
                &format!("Method not found: {method}"),
            ),
        }
    }

    fn finish_command_terminal(
        &mut self,
        stream_id: &str,
        terminal_id: &str,
        code: Value,
        signal: String,
    ) {
        let waiting = {
            let Some(s) = self.streams.get_mut(stream_id) else {
                return;
            };
            let Some(t) = s.terminals.get_mut(terminal_id) else {
                return;
            };
            if t.ended {
                return;
            }
            t.ended = true;
            t.process = Box::new(DeadCommandProcess);
            t.exit_code = code.clone();
            t.signal = signal.clone();
            std::mem::take(&mut t.waiting)
        };
        for waiter in waiting {
            let mut e = Object::new();
            e.insert("exitCode", code.clone());
            e.insert(
                "signal",
                if signal.is_empty() {
                    Value::Null
                } else {
                    Value::from(signal.as_str())
                },
            );
            self.respond_agent(stream_id, &waiter, Value::Object(e));
        }
    }

    fn end_command_terminals(&mut self, stream_id: &str) {
        if let Some(s) = self.streams.get_mut(stream_id) {
            for (_, mut t) in std::mem::take(&mut s.terminals) {
                if t.process.is_running() {
                    t.process.kill();
                }
            }
        }
    }
}

struct DeadCommandProcess;

impl CommandProcess for DeadCommandProcess {
    fn kill(&mut self) {}
    fn is_running(&self) -> bool {
        false
    }
}

impl Drop for AcpHost {
    fn drop(&mut self) {
        let ids: Vec<String> = self.streams.keys().cloned().collect();
        for id in ids {
            self.fail_app_calls(&id, control_error::NOT_READY, "acp serve stopped");
            self.end_command_terminals(&id);
            if let Some(mut s) = self.streams.remove(&id)
                && let Some(mut proc) = s.process.take()
                && proc.is_running()
            {
                proc.kill();
            }
        }
    }
}

// ---- Route/helper functions ---------------------------------------------------------------------

fn only_method(method: &str, allowed: &str) -> Option<Response> {
    if method == allowed {
        None
    } else {
        Some(api_error(405, "method", "Method not allowed"))
    }
}

/// The scope a paired device needs for a request to an agent's stream, a session's turn or a
/// project (`chats/*` go by `scope_for`, `terminals/*` by their own check); `None`: no scope
/// (`info`, `devices`, stopping the device's own stream). The method is one `on_headers` let in.
fn device_scope_for(method: &str, endpoint: &str) -> Option<Scope> {
    let parts: Vec<&str> = endpoint.split('/').collect();
    match parts.as_slice() {
        ["streams"] | ["projects", _, "worktrees" | "terminals"] => Some(Scope::Start),
        ["streams", _, "send"] => Some(Scope::Steer),
        ["streams", _, "receive"]
        | ["projects"]
        | ["projects", _, "changes" | "diff" | "branches"] => Some(Scope::See),
        ["sessions", _, "turn"] if method == "GET" => Some(Scope::See),
        ["sessions", _, "turn"] => Some(Scope::Steer),
        ["projects", _, action] if RemoteGitRequest::kind_of(action).is_some() => {
            Some(Scope::Steer)
        }
        _ => None,
    }
}

fn projects_headers(parts: &[&str], method: &str, max_body: &mut i64) -> Option<Response> {
    if parts.len() == 1 {
        return only_method(method, "GET");
    }
    let action = if parts.len() == 3 { parts[2] } else { "" };
    let git = RemoteGitRequest::kind_of(action).is_some();
    let post = git || action == "worktrees" || action == "terminals";
    if !post && action != "changes" && action != "diff" && action != "branches" {
        return Some(api_error(404, "not_found", "Not found"));
    }
    *max_body = if git {
        MAX_REMOTE_GIT_BODY_BYTES as i64
    } else if post {
        4096
    } else {
        0
    };
    only_method(method, if post { "POST" } else { "GET" })
}

fn chats_headers(parts: &[&str], method: &str, max_body: &mut i64) -> Option<Response> {
    const ACTIONS: &[&str] = &[
        "send", "start", "stop", "answer", "option", "resume", "delete", "rename",
    ];
    let what = if parts.len() == 2 { parts[1] } else { "" };
    let action = ACTIONS.contains(&what);
    if parts.len() > 2 || (parts.len() == 2 && what != "page" && what != "picture" && !action) {
        return Some(api_error(404, "not_found", "Not found"));
    }
    if method != if action { "POST" } else { "GET" } {
        return Some(api_error(405, "method", "Method not allowed"));
    }
    *max_body = if !action {
        0
    } else if what == "send" || what == "start" {
        MAX_CHAT_MESSAGE_BODY
    } else {
        MAX_CHAT_SMALL_BODY
    };
    None
}

/// Optional explicit `_meta["brulion/notes"]: bool` policy on `session/new`, `session/load`, or
/// `session/resume`, stripped before forwarding to the agent subprocess.
fn take_notes_access_meta(message: &mut Object) -> Option<bool> {
    const NOTES_META_KEY: &str = "brulion/notes";
    let method = message.value("method").to_qstring();
    if method != "session/new" && method != "session/load" && method != "session/resume" {
        return None;
    }
    let mut params = message.value("params").to_object();
    if !params.value("_meta").is_object() {
        return None;
    }
    let mut meta = params.value("_meta").to_object();
    if !meta.contains_key(NOTES_META_KEY) {
        return None;
    }
    let val = meta.remove(NOTES_META_KEY).unwrap_or_default();
    if meta.is_empty() {
        params.remove("_meta");
    } else {
        params.insert("_meta", meta);
    }
    message.insert("params", params);
    match val {
        Value::Bool(b) => Some(b),
        _ => None,
    }
}

fn app_error(r: &IpcResponse) -> Response {
    if r.transport_error {
        return api_error(
            503,
            "app_unavailable",
            &format!("The app on this computer does not answer: {}", r.message),
        );
    }
    let status = match r.code.as_str() {
        "not_found" => 404,
        "busy" | "no_question" | "not_held" => 409,
        "bad_option" | "bad_params" | "ambiguous_ref" | "bad_pictures" => 400,
        "refused" | "unauthorized" => 403,
        "not_ready" => 503,
        _ => 502,
    };
    let code = if r.code.is_empty() { "failed" } else { &r.code };
    api_error(status, code, left(&r.message, 2000))
}

fn app_unavailable() -> Response {
    api_error(
        503,
        "app_unavailable",
        "The app on this computer does not answer (it shares its conversations while it runs)",
    )
}

fn path_answer(path: &str, result: &Object, mut more: Object) -> Response {
    let p = result.value("path").to_qstring();
    more.insert("path", if p.is_empty() { path } else { &p });
    Response::json(200, &more)
}

/// The `id` a device gave what it asks for, so that asking again does not do it twice; none:
/// `None`.
fn message_id_of(body: &Object) -> Result<Option<String>, Response> {
    let value = body.value("id");
    if value.is_undefined() || value.is_null() {
        return Ok(None);
    }
    match value.as_str().filter(|id| is_message_id(id)) {
        Some(id) => Ok(Some(id.to_owned())),
        None => Err(api_error(
            400,
            "bad_request",
            &format!(
                "id is {MIN_MESSAGE_ID_CHARS} to {MAX_MESSAGE_ID_CHARS} letters, digits, \"-\" and \"_\""
            ),
        )),
    }
}

/// Hands the message's `id` on to the app, with the device it is an id of.
fn name_message(params: &mut Object, device: &str, body: &Object) -> Result<(), Response> {
    if let Some(id) = message_id_of(body)? {
        params.insert("id", id.as_str());
        params.insert("from", device);
    }
    Ok(())
}

/// Whether the app refused a call for the `id` (or `from`) of its message alone.
fn refuses_message_id(r: &IpcResponse) -> bool {
    !r.transport_error
        && r.code == control_error::BAD_PARAMS
        && matches!(
            r.details.value("param").to_qstring().as_str(),
            "id" | "from"
        )
}

fn worktree_answer(folder: &str, branch: &str) -> Response {
    let mut o = Object::new();
    o.insert("folder", folder);
    o.insert("branch", branch);
    Response::json(201, &o)
}

fn chat_send_params(device: &str, path: &str, body: &Object) -> Result<Object, Response> {
    let text = body.value("text");
    let mode = body.value("mode").to_qstring();
    let pictures = remote_pictures_from_json(body.value("pictures"))
        .map_err(|why| api_error(400, "bad_pictures", &why))?;
    let Some(text_str) = text.as_str() else {
        return Err(api_error(
            400,
            "bad_request",
            "The message (text) is needed",
        ));
    };
    if text_str.trim().is_empty() && pictures.is_empty() {
        return Err(api_error(
            400,
            "bad_request",
            "The message (text) is needed",
        ));
    }
    if !mode.is_empty() && mode != "queue" && mode != "steer" {
        return Err(api_error(
            400,
            "bad_mode",
            "mode is \"\", \"queue\" or \"steer\"",
        ));
    }
    let mut params = Object::new();
    params.insert("path", path);
    params.insert("text", text_str);
    if !mode.is_empty() {
        params.insert("mode", mode.as_str());
    }
    if !pictures.is_empty() {
        params.insert("pictures", Value::Array(pictures_json(&pictures)));
    }
    name_message(&mut params, device, body)?;
    Ok(params)
}

fn chat_start_params(device: &str, body: &Object) -> Result<Object, Response> {
    let project_val = body.value("project");
    if !project_val.is_undefined() && !project_val.is_null() && !project_val.is_string() {
        return Err(api_error(400, "bad_request", "project is a string"));
    }
    let project = project_val.to_qstring().trim().to_owned();
    let text = body.value("text");
    let Some(text_str) = text.as_str() else {
        return Err(api_error(
            400,
            "bad_request",
            "The first message (text) is needed",
        ));
    };
    let pictures = remote_pictures_from_json(body.value("pictures"))
        .map_err(|why| api_error(400, "bad_pictures", &why))?;
    if text_str.trim().is_empty() && pictures.is_empty() {
        return Err(api_error(
            400,
            "bad_request",
            "The first message (text) is needed",
        ));
    }
    let mut params = Object::new();
    if !project.is_empty() {
        params.insert("project", project.as_str());
    }
    params.insert("text", text_str);
    for key in ["partner", "worktree", "branch"] {
        let v = body.value(key);
        if !v.is_undefined() && !v.is_null() && !v.is_string() {
            return Err(api_error(400, "bad_request", &format!("{key} is a string")));
        }
        let trimmed = v.to_qstring().trim().to_owned();
        if !trimmed.is_empty() {
            params.insert(key, trimmed.as_str());
        }
    }
    if !pictures.is_empty() {
        params.insert("pictures", Value::Array(pictures_json(&pictures)));
    }
    name_message(&mut params, device, body)?;
    Ok(params)
}

fn app_call_timeout_ms(method: &str, params: &Object, base: u64) -> u64 {
    match method {
        "waitFor" => {
            let ms = params.value("ms").to_integer_or(5000).clamp(0, 120_000) as u64;
            ms.saturating_add(base)
        }
        "events" => {
            let wait = params.value("wait").to_integer_or(0).clamp(0, 30_000) as u64;
            wait.saturating_add(base)
        }
        "chatWait" => {
            let ms = params.value("ms").to_integer_or(60_000).clamp(0, 600_000) as u64;
            ms.saturating_add(base)
        }
        "eval" | "load" => base.saturating_mul(3).saturating_add(10_000),
        _ => base,
    }
}

fn git_failed(message: &str) -> Response {
    api_error(409, "git_failed", left(message, 1000))
}

fn remote_of_upstream(upstream: &str, branch: &str) -> String {
    if !branch.is_empty() {
        let suffix = format!("/{branch}");
        if let Some(stripped) = upstream.strip_suffix(&suffix) {
            return stripped.to_owned();
        }
    }
    upstream.split('/').next().unwrap_or("").to_owned()
}

fn git_refusal(request: &RemoteGitRequest) -> Option<&'static str> {
    if !request.files.iter().all(|f| is_safe_relative_path(f)) {
        return Some("bad_files");
    }
    if !request.base.is_empty() && !is_valid_branch_name(&request.base) {
        return Some("bad_base");
    }
    None
}

fn taken_for_commit(f: &GitFileChange, wanted: &BTreeSet<&str>) -> bool {
    if f.change == Change::Ignored || f.path.ends_with('/') {
        return false;
    }
    wanted.is_empty()
        || wanted.contains(f.path.as_str())
        || (!f.old_path.is_empty() && wanted.contains(f.old_path.as_str()))
}

fn commit_of(request: &RemoteGitRequest, changes: &[GitFileChange]) -> GitCommitRequest {
    let wanted: BTreeSet<&str> = request.files.iter().map(String::as_str).collect();
    let mut commit = GitCommitRequest {
        message: request.message.clone(),
        mode: if wanted.is_empty() {
            "all".to_owned()
        } else {
            "paths".to_owned()
        },
        paths: Vec::new(),
        untracked: Vec::new(),
    };
    for f in changes {
        if !taken_for_commit(f, &wanted) {
            continue;
        }
        commit.paths.push(f.path.clone());
        if !f.old_path.is_empty() {
            commit.paths.push(f.old_path.clone());
        }
        if f.change == Change::Untracked {
            commit.untracked.push(f.path.clone());
        }
    }
    commit
}

// ---- Companion CLI commands (`acp pair`, `acp clients`, `acp grant`, `acp revoke`) --------------

/// Result of a companion ACP host command (`acp pair`, `acp clients`, `acp grant`, `acp revoke`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AcpCommandOutput {
    pub ok: bool,
    pub exit_code: i32,
    pub error_code: String,
    pub error_message: String,
    pub error_details: Object,
    pub value: Object,
    pub text: String,
}

impl AcpCommandOutput {
    fn success(value: Object, text: String) -> Self {
        Self {
            ok: true,
            exit_code: 0,
            value,
            text,
            ..Self::default()
        }
    }

    fn failure(exit_code: i32, code: &str, message: String, details: Object) -> Self {
        Self {
            ok: false,
            exit_code,
            error_code: code.to_owned(),
            error_message: message,
            error_details: details,
            ..Self::default()
        }
    }
}

const EXIT_USAGE: i32 = 2;
const EXIT_NOT_FOUND: i32 = 3;
const EXIT_UNAVAILABLE: i32 = 5;

/// Pure logic of `brulion-cli acp pair`.
pub fn acp_pair(
    state_file: &str,
    fs: FsHandle,
    clock: &ClockHandle,
    dry_run: bool,
) -> AcpCommandOutput {
    let code = new_pairing_code();
    let expires_ms = clock.now_utc_ms() + PAIRING_MINUTES * 60 * 1000;
    if dry_run {
        let mut v = Object::new();
        v.insert("stateFile", state_file);
        v.insert("dryRun", true);
        return AcpCommandOutput::success(v, String::new());
    }
    let mut store = HostStateStore::new(state_file, fs);
    if let Err(err) = store.update(|s| {
        s.pairing_hash = secret_hash(&code);
        s.pairing_expires_ms = Some(expires_ms);
        s.pairing_attempts = 0;
        true
    }) {
        let mut d = Object::new();
        d.insert("path", state_file);
        return AcpCommandOutput::failure(
            EXIT_UNAVAILABLE,
            "cannot_write",
            tr!("brulion::cli", "Cannot write %1: %2", state_file, err),
            d,
        );
    }
    let shown = format_pairing_code(&code);
    let url = store.state().public_url.clone();
    let link = pairing_link(&url, &shown);
    let mut text = String::new();
    if !link.is_empty() {
        text.push_str(&terminal_qr_code(&link));
        text.push_str(&tr!(
            "brulion::cli",
            "Scan it with the phone's camera (Brulion opens the pairing, filled in), or open: %1",
            link
        ));
        text.push_str("\n\n");
    }
    text.push_str(&tr!(
        "brulion::cli",
        "Pairing code: %1 (valid for %2 minutes, once)",
        shown,
        PAIRING_MINUTES
    ));
    text.push('\n');
    if !url.is_empty() {
        text.push_str(&tr!("brulion::cli", "Address: %1", url));
        text.push('\n');
    }
    text.push_str(&tr!(
        "brulion::cli",
        "In Brulion on the device: Settings → AI → AI agents → Add → An agent on another computer."
    ));
    text.push('\n');

    let mut v = Object::new();
    v.insert("stateFile", state_file);
    v.insert("code", shown.as_str());
    v.insert("expires", iso_secs(expires_ms));
    v.insert("url", url.as_str());
    v.insert("link", link.as_str());
    AcpCommandOutput::success(v, text)
}

/// Pure logic of `brulion-cli acp clients`.
pub fn acp_clients(state_file: &str, fs: FsHandle, clock: &ClockHandle) -> AcpCommandOutput {
    let mut store = HostStateStore::new(state_file, fs);
    if let Err(err) = store.refresh() {
        let mut d = Object::new();
        d.insert("path", state_file);
        return AcpCommandOutput::failure(
            EXIT_UNAVAILABLE,
            "cannot_read",
            tr!("brulion::cli", "Cannot read %1: %2", state_file, err),
            d,
        );
    }
    let mut devices = Vec::new();
    let mut text = String::new();
    for d in &store.state().devices {
        let scopes = scope_names(d.scopes);
        let paired_iso = time_text_opt(d.created_ms);
        let last_iso = time_text_opt(d.last_used_ms);
        let mut o = Object::new();
        o.insert("id", d.id.as_str());
        o.insert("name", d.name.as_str());
        o.insert("paired", paired_iso.as_str());
        o.insert("lastUsed", last_iso.as_str());
        o.insert("scopes", string_array(&scopes));
        devices.push(Value::Object(o));
        let p_str = tr!("brulion::cli", "paired %1", paired_iso);
        let l_str = tr!("brulion::cli", "last used %1", last_iso);
        text.push_str(&format!(
            "{}  {}  [{}]  {}  {}\n",
            d.id,
            d.name,
            scopes.join(","),
            p_str,
            l_str
        ));
    }
    if devices.is_empty() {
        text = format!("{}\n", tr!("brulion::cli", "No devices are paired."));
    }
    let s = store.state();
    let waiting = !s.pairing_hash.is_empty()
        && s.pairing_expires_ms
            .is_some_and(|exp| exp > clock.now_utc_ms());
    let mut v = Object::new();
    v.insert("stateFile", state_file);
    v.insert("devices", Value::Array(devices));
    v.insert("pairingCodeValid", waiting);
    v.insert("url", s.public_url.as_str());
    AcpCommandOutput::success(v, text)
}

/// Pure logic of `brulion-cli acp grant <device> <scopes>`.
pub fn acp_grant(
    state_file: &str,
    device: &str,
    scopes_csv: &str,
    fs: FsHandle,
) -> AcpCommandOutput {
    let target = device.trim();
    let names: Vec<String> = scopes_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let scopes = match scopes_from(&names) {
        Ok(s) => s,
        Err(unknown) => {
            return AcpCommandOutput::failure(
                EXIT_USAGE,
                "bad_scope",
                tr!("brulion::cli", "No scope %1: see, steer, start", unknown),
                Object::new(),
            );
        }
    };
    let mut store = HostStateStore::new(state_file, fs);
    let mut found = false;
    let res = store.update(|s| {
        for d in &mut s.devices {
            if d.id == target {
                d.scopes = scopes;
                found = true;
            }
        }
        found
    });
    if let Err(err) = res
        && found
    {
        let mut d = Object::new();
        d.insert("path", state_file);
        return AcpCommandOutput::failure(
            EXIT_UNAVAILABLE,
            "cannot_write",
            tr!("brulion::cli", "Cannot write %1: %2", state_file, err),
            d,
        );
    }
    if !found {
        let mut d = Object::new();
        d.insert("device", target);
        return AcpCommandOutput::failure(
            EXIT_NOT_FOUND,
            "not_found",
            tr!("brulion::cli", "No device %1", target),
            d,
        );
    }
    let granted = scope_names(scopes);
    let mut v = Object::new();
    v.insert("stateFile", state_file);
    v.insert("device", target);
    v.insert("scopes", string_array(&granted));
    let shown = if granted.is_empty() {
        "-".to_owned()
    } else {
        granted.join(", ")
    };
    let text = format!("{}\n", tr!("brulion::cli", "%1 may: %2", target, shown));
    AcpCommandOutput::success(v, text)
}

/// Pure logic of `brulion-cli acp revoke [device] [--all] [--scope <scope>]`.
pub fn acp_revoke(
    state_file: &str,
    device: &str,
    all: bool,
    scope: &str,
    fs: FsHandle,
) -> AcpCommandOutput {
    let target = device.trim();
    let scope = scope.trim();
    if !scope.is_empty() {
        let taken = scopes_from(&[scope.to_owned()]).ok();
        let Some(taken) = taken.filter(|_| !all && !target.is_empty()) else {
            return AcpCommandOutput::failure(
                EXIT_USAGE,
                "bad_scope",
                tr!(
                    "brulion::cli",
                    "Name a device and one scope: see, steer, start"
                ),
                Object::new(),
            );
        };
        let mut store = HostStateStore::new(state_file, fs);
        let mut found = false;
        let _ = store.update(|s| {
            for d in &mut s.devices {
                if d.id == target {
                    d.scopes = scopes_without(d.scopes, taken);
                    found = true;
                }
            }
            found
        });
        if !found {
            let mut d = Object::new();
            d.insert("device", target);
            return AcpCommandOutput::failure(
                EXIT_NOT_FOUND,
                "not_found",
                tr!("brulion::cli", "No device %1", target),
                d,
            );
        }
        let mut v = Object::new();
        v.insert("stateFile", state_file);
        v.insert("device", target);
        v.insert("revokedScope", scope);
        let text = format!(
            "{}\n",
            tr!("brulion::cli", "%1 may no longer: %2", target, scope)
        );
        return AcpCommandOutput::success(v, text);
    }

    if target.is_empty() == !all {
        return AcpCommandOutput::failure(
            EXIT_USAGE,
            "revoke_what",
            tr!("brulion::cli", "Name a device (acp clients), or give --all"),
            Object::new(),
        );
    }
    let mut store = HostStateStore::new(state_file, fs);
    let mut revoked: Vec<String> = Vec::new();
    let res = store.update(|s| {
        s.devices.retain(|d| {
            let matched = all || d.id == target;
            if matched {
                revoked.push(d.id.clone());
            }
            !matched
        });
        if all {
            s.pairing_hash.clear();
            return true;
        }
        !revoked.is_empty()
    });
    if let Err(err) = res {
        let mut d = Object::new();
        d.insert("path", state_file);
        return AcpCommandOutput::failure(
            EXIT_UNAVAILABLE,
            "cannot_write",
            tr!("brulion::cli", "Cannot write %1: %2", state_file, err),
            d,
        );
    }
    if !all && revoked.is_empty() {
        let mut d = Object::new();
        d.insert("device", target);
        return AcpCommandOutput::failure(
            EXIT_NOT_FOUND,
            "not_found",
            tr!("brulion::cli", "No device %1", target),
            d,
        );
    }
    let mut v = Object::new();
    v.insert("stateFile", state_file);
    v.insert("revoked", string_array(&revoked));
    let text = format!(
        "{}\n",
        tr!("brulion::cli", "Devices unpaired: %1", revoked.len())
    );
    AcpCommandOutput::success(v, text)
}

/// Validates `--listen` address text into a [`HostAddress`] (matching `serveAcpHost` / `mcpremote`).
pub fn parse_host_listen(listen: &str) -> Result<HostAddress, String> {
    let trimmed = listen.trim();
    let addr = match trimmed {
        "" | "localhost" => HostAddress::parse("127.0.0.1"),
        "*" | "0.0.0.0" => HostAddress::parse("0.0.0.0"),
        "::" => HostAddress::parse("::"),
        other => HostAddress::parse(other),
    };
    if addr.is_null() {
        return Err(tr!("brulion::cli", "--listen takes an IP address"));
    }
    Ok(addr)
}

/// Builds the startup announcement JSON object printed by `acp serve`.
#[allow(clippy::too_many_arguments)]
pub fn host_started_envelope(
    command_id: &str,
    vault_root: &str,
    host: &AcpHost,
    address: &HostAddress,
    agents: &[HostAgent],
    tools: bool,
    app_chats: bool,
    sync_enabled: bool,
    projects_file: &str,
    tailnet_info: Option<&Object>,
    state_file: &str,
) -> Object {
    let agent_values: Vec<Value> = agents
        .iter()
        .map(|a| {
            let mut o = Object::new();
            o.insert("id", a.id.as_str());
            o.insert("name", a.name.as_str());
            o.insert("command", command_program_name(&a.command));
            Value::Object(o)
        })
        .collect();
    let mut result = Object::new();
    result.insert("url", host.public_url());
    result.insert("endpoint", host.endpoint());
    result.insert("port", i64::from(host.port()));
    result.insert("address", address.to_string());
    result.insert("tls", host.is_tls());
    result.insert("agents", Value::Array(agent_values));
    result.insert("tools", tools);
    result.insert("appTools", !host.tunnel_socket().is_empty());
    result.insert("appChats", app_chats);
    result.insert("sync", sync_enabled);
    result.insert(
        "projects",
        if projects_file.is_empty() {
            Value::Null
        } else {
            Value::from(projects_file)
        },
    );
    result.insert(
        "tailnet",
        match tailnet_info {
            Some(t) if !t.is_empty() => Value::Object(t.clone()),
            _ => Value::Null,
        },
    );
    result.insert("stateFile", state_file);

    let mut out = Object::new();
    out.insert("ok", true);
    out.insert("command", command_id);
    out.insert("vault", vault_root);
    out.insert("result", result);
    out.insert("warnings", Value::Array(Vec::new()));
    out
}

/// Formats `Cannot listen on %1 port %2: %3` using the verbatim `brulion::cli` catalog entry.
pub fn format_cannot_listen(address: &HostAddress, port: u16, reason: &str) -> String {
    tr!(
        "brulion::cli",
        "Cannot listen on %1 port %2: %3",
        address,
        port,
        reason
    )
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn antigravity_and_agy_presets_parse() {
        let from_full = parse_host_agent("antigravity").expect("antigravity preset");
        assert_eq!(from_full.id, "antigravity");
        assert_eq!(from_full.name, "Antigravity");
        assert_eq!(from_full.command, "agy acp");

        let from_alias = parse_host_agent("agy").expect("agy alias preset");
        assert_eq!(from_alias, from_full);

        let err = parse_host_agent("unknown_agent").unwrap_err();
        assert!(err.contains("antigravity"), "unexpected error: {err}");
    }
}
