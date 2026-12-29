//! GUI Host Sharing (`acpShare`): supervise `brulion-cli acp serve`, publish notebook host
//! offers, generate pairing codes/QR, and manage paired clients.

use std::env;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::UdpSocket;
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use brulion_acp::{
    CODE_META_KEY, CodeSession, SCRATCH_PROJECT, hostoffer, is_project_id, project_slug, remote,
};
use brulion_qtjson::{Object as QtObject, Value as QtValue, parse as parse_qtjson};
use brulion_tailscale::Status as TailscaleStatus;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use super::dto::{AcpAgentInfoDto, AcpShareClientDto, AcpShareStatusDto, TailscaleStatusDto};
use super::runtime::AcpAgentsRuntime;
use super::stderr::{ShareHostStderr, share_host_exit_error};
use super::tailscale::{
    TailscaleProbeContext, is_host_tailscale_probe_disabled, probe_tailscale_status,
    probe_tailscale_status_with, read_active_vault_path, read_notebook_host_offers,
};
use super::{current_utc_ms, format_utc_iso, next_id};
use crate::paths::PersistedAcpShareConfig;

pub(super) struct AcpShareHostState {
    pub(super) running: bool,
    pub(super) port: u16,
    pub(super) use_tailscale: bool,
    pub(super) trust_tailnet: bool,
    /// The server. It holds its standard input: the server ends with the app, however that ends.
    pub(super) child: Option<Child>,
    /// The notebook it serves, whose `config.json` has the offer, whichever is open since.
    pub(super) vault_root: Option<String>,
    /// The app quits: nothing is shared any more, also by a start that is under way.
    pub(super) is_over: bool,
    /// The running share host's stderr, drained from its start.
    pub(super) child_stderr: Option<ShareHostStderr>,
    pub(super) share_grant_token: Option<String>,
    pub(super) own_token: Option<String>,
    pub(super) projects_file: Option<PathBuf>,
    pub(super) pairing_code: Option<String>,
    pub(super) pairing_expires_at_ms: Option<i64>,
    pub(super) paired_clients: Vec<AcpShareClientDto>,
    pub(super) error: Option<String>,
}

impl Default for AcpShareHostState {
    fn default() -> Self {
        Self {
            running: false,
            port: 8790,
            use_tailscale: false,
            trust_tailnet: true,
            child: None,
            vault_root: None,
            is_over: false,
            child_stderr: None,
            share_grant_token: None,
            own_token: None,
            projects_file: None,
            pairing_code: None,
            pairing_expires_at_ms: None,
            paired_clients: Vec::new(),
            error: None,
        }
    }
}

impl fmt::Debug for AcpShareHostState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpShareHostState")
            .field("running", &self.running)
            .field("port", &self.port)
            .field("use_tailscale", &self.use_tailscale)
            .field("trust_tailnet", &self.trust_tailnet)
            .field("paired_clients_len", &self.paired_clients.len())
            .finish()
    }
}

impl Drop for AcpShareHostState {
    fn drop(&mut self) {
        self.end_child();
    }
}

impl AcpShareHostState {
    /// The server ends by itself once its standard input does, and its agents with it; one that
    /// does not is killed.
    pub(super) fn end_child(&mut self) {
        const PATIENCE: Duration = Duration::from_secs(2);
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            let until = Instant::now() + PATIENCE;
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < until {
                thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        self.child_stderr = None;
    }
}

const PAIRING_CODE_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";

pub(super) fn find_brulion_cli() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        dirs.push(parent.to_path_buf());
        // Dev build convenience: src-tauri/target/{debug,release} -> ../../rust/target/{debug,release}
        if let Some(profile) = parent.file_name().and_then(|n| n.to_str())
            && let Some(repo_root) = parent
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
        {
            dirs.push(repo_root.join("rust").join("target").join(profile));
            dirs.push(repo_root.join("rust").join("target").join("release"));
            dirs.push(repo_root.join("rust").join("target").join("debug"));
        }
    }
    if let Some(path_var) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path_var));
    }
    #[cfg(windows)]
    let names = ["brulion-cli.exe", "brulion-cli"];
    #[cfg(not(windows))]
    let names = ["brulion-cli"];
    for d in dirs {
        for n in names {
            let p = d.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub(super) fn qr_svg_for_uri(uri: &str) -> Option<String> {
    let code = brulion_qr::encode(uri)?;
    let size = code.size;
    let pad = 2;
    let total = size + pad * 2;
    let mut paths = String::new();
    for y in 0..size {
        for x in 0..size {
            if code.dark(x, y) {
                paths.push_str(&format!("M{},{}h1v1h-1z", x + pad, y + pad));
            }
        }
    }
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total} {total}\" shape-rendering=\"crispEdges\"><rect width=\"{total}\" height=\"{total}\" fill=\"currentColor\" fill-opacity=\"0\"/><path d=\"{paths}\" fill=\"currentColor\"/></svg>"
    ))
}

pub(super) fn generate_pairing_code_8() -> String {
    let alpha_len = PAIRING_CODE_ALPHABET.len();
    let max_unbiased = (256 / alpha_len) * alpha_len;
    let mut out = String::with_capacity(9);
    let mut buf = [0u8; 32];
    let mut chars_picked = 0usize;
    while chars_picked < 8 {
        brulion_crypto::system_random(&mut buf);
        for &byte in &buf {
            if usize::from(byte) >= max_unbiased {
                continue;
            }
            if chars_picked == 4 {
                out.push('-');
            }
            out.push(PAIRING_CODE_ALPHABET[usize::from(byte) % alpha_len] as char);
            chars_picked += 1;
            if chars_picked == 8 {
                break;
            }
        }
    }
    out
}

pub(super) fn write_private_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Cannot create directory {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.tmp.{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("acp-remote.json"),
        next_id("w")
    );
    let tmp_path = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(tmp_name);
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut file = opts
        .open(&tmp_path)
        .map_err(|e| format!("Cannot create temp file {}: {e}", tmp_path.display()))?;
    #[cfg(unix)]
    let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
    if let Err(e) = file.write_all(bytes).and_then(|()| file.flush()) {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Cannot write {}: {e}", tmp_path.display()));
    }
    drop(file);
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Cannot replace {}: {e}", path.display())
    })
}

fn load_or_init_acp_remote_json(path: &Path) -> serde_json::Map<String, serde_json::Value> {
    if let Ok(raw) = fs::read_to_string(path)
        && let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw)
        && map.get("format").and_then(serde_json::Value::as_str) == Some("brulion-acp-host")
    {
        return map;
    }
    let mut map = serde_json::Map::new();
    map.insert(
        "format".to_owned(),
        serde_json::Value::String("brulion-acp-host".to_owned()),
    );
    map.insert("version".to_owned(), serde_json::Value::Number(1.into()));
    map.insert("devices".to_owned(), serde_json::Value::Array(Vec::new()));
    map
}

pub(super) fn persist_pairing_code_to_file(
    path: &Path,
    display_code: &str,
    expires_at_ms: i64,
) -> Result<(), String> {
    let raw_code = remote::normalize_pairing_code(display_code);
    if raw_code.len() != 8 {
        return Err("Pairing code must contain 8 alphanumeric characters".to_owned());
    }
    let expires_iso = format_utc_iso(expires_at_ms)
        .ok_or_else(|| "Invalid pairing expiry timestamp".to_owned())?;
    let mut map = load_or_init_acp_remote_json(path);
    let hash = brulion_crypto::sha256_hex(raw_code.as_bytes());
    map.insert(
        "pairing".to_owned(),
        serde_json::json!({
            "hash": hash,
            "expires": expires_iso,
            "attempts": 0,
        }),
    );
    let json = serde_json::to_string_pretty(&serde_json::Value::Object(map))
        .map_err(|e| format!("Cannot serialize acp-remote.json: {e}"))?;
    write_private_file_atomic(path, json.as_bytes())
}

pub(super) fn load_share_clients_from_file(path: &Path) -> Vec<AcpShareClientDto> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&raw) else {
        return Vec::new();
    };
    if map.get("format").and_then(serde_json::Value::as_str) != Some("brulion-acp-host") {
        return Vec::new();
    }
    let Some(devices) = map.get("devices").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in devices {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        if id.is_empty() {
            continue;
        }
        let name = obj
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&id)
            .to_owned();
        let last_used = obj
            .get("lastUsed")
            .and_then(serde_json::Value::as_str)
            .or_else(|| obj.get("created").and_then(serde_json::Value::as_str))
            .unwrap_or("")
            .to_owned();
        let scopes = obj
            .get("scopes")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                let raw_scopes: Vec<String> = arr
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect();
                normalize_share_scopes(&raw_scopes)
            })
            .unwrap_or_else(|| vec!["see".to_owned(), "steer".to_owned(), "start".to_owned()]);
        out.push(AcpShareClientDto {
            id,
            name,
            last_used,
            scopes,
        });
    }
    out
}

pub(super) fn update_device_scopes_in_file(
    path: &Path,
    device_id: &str,
    scopes: &[String],
) -> Result<bool, String> {
    let mut map = load_or_init_acp_remote_json(path);
    let mut changed = false;
    if let Some(devices) = map
        .get_mut("devices")
        .and_then(serde_json::Value::as_array_mut)
    {
        for item in devices.iter_mut() {
            if let Some(obj) = item.as_object_mut()
                && obj.get("id").and_then(serde_json::Value::as_str) == Some(device_id)
            {
                obj.insert(
                    "scopes".to_owned(),
                    serde_json::Value::Array(
                        scopes
                            .iter()
                            .map(|s| serde_json::Value::String(s.clone()))
                            .collect(),
                    ),
                );
                changed = true;
            }
        }
    }
    if changed {
        let json = serde_json::to_string_pretty(&serde_json::Value::Object(map))
            .map_err(|e| format!("Cannot serialize acp-remote.json: {e}"))?;
        write_private_file_atomic(path, json.as_bytes())?;
    }
    Ok(changed)
}

pub(super) fn remove_device_from_file(path: &Path, device_id: &str) -> Result<bool, String> {
    let mut map = load_or_init_acp_remote_json(path);
    let mut removed = false;
    if let Some(devices) = map
        .get_mut("devices")
        .and_then(serde_json::Value::as_array_mut)
    {
        let before = devices.len();
        devices.retain(|item| {
            item.as_object()
                .and_then(|o| o.get("id"))
                .and_then(serde_json::Value::as_str)
                != Some(device_id)
        });
        removed = devices.len() < before;
    }
    if removed {
        let json = serde_json::to_string_pretty(&serde_json::Value::Object(map))
            .map_err(|e| format!("Cannot serialize acp-remote.json: {e}"))?;
        write_private_file_atomic(path, json.as_bytes())?;
    }
    Ok(removed)
}

/// Normalizes client scopes to valid `brulion-cli acp grant` scopes (`see`, `steer`, `start`),
/// mapping legacy UI names (`notes` -> `see`, `code` -> `steer`, `agents` -> `start`).
pub(super) fn normalize_share_scopes(scopes: &[String]) -> Vec<String> {
    let mut see = false;
    let mut steer = false;
    let mut start = false;
    for s in scopes {
        match s.trim().to_ascii_lowercase().as_str() {
            "see" | "notes" => see = true,
            "steer" | "code" => steer = true,
            "start" | "agents" => start = true,
            "all" => {
                see = true;
                steer = true;
                start = true;
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    if see {
        out.push("see".to_owned());
    }
    if steer {
        out.push("steer".to_owned());
    }
    if start {
        out.push("start".to_owned());
    }
    out
}

#[cfg(test)]
pub(super) fn build_acp_share_serve_args(
    port: u16,
    state_file: &Path,
    vault_root: Option<&str>,
    use_tailscale: bool,
    trust_tailnet: bool,
    agents_file: &Path,
) -> Vec<String> {
    build_acp_share_serve_args_full(
        port,
        state_file,
        vault_root,
        agents_file,
        None,
        None,
        use_tailscale,
        trust_tailnet,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_acp_share_serve_args_full(
    port: u16,
    state_file: &Path,
    vault_root: Option<&str>,
    agents_file: &Path,
    projects_file: Option<&Path>,
    lan_public_url: Option<&str>,
    use_tailscale: bool,
    trust_tailnet: bool,
) -> Vec<String> {
    let mut args = vec![
        "acp".to_owned(),
        "serve".to_owned(),
        "--port".to_owned(),
        port.to_string(),
        "--state-file".to_owned(),
        state_file.to_string_lossy().into_owned(),
        "--stop-on-eof".to_owned(),
    ];
    if let Some(root) = vault_root.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--vault".to_owned());
        args.push(root.to_owned());
    }
    args.push("--agents".to_owned());
    args.push(agents_file.to_string_lossy().into_owned());
    if let Some(pf) = projects_file {
        args.push("--projects".to_owned());
        args.push(pf.to_string_lossy().into_owned());
    }
    if use_tailscale {
        args.push("--tailscale".to_owned());
    } else if let Some(pub_url) = lan_public_url.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--listen".to_owned());
        args.push("0.0.0.0".to_owned());
        args.push("--public-url".to_owned());
        args.push(pub_url.to_owned());
        args.push("--allow-http".to_owned());
    }
    if !use_tailscale || !trust_tailnet {
        args.push("--no-tailnet-trust".to_owned());
    }
    args
}

/// Writes the current Code mode projects to `<app_data>/agent-share/projects.json` for
/// `brulion-cli acp serve --projects`. Returns `Some(path)` on success.
pub(crate) fn export_shared_projects_file<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let acp = app.try_state::<AcpAgentsRuntime>()?;
    let projects = app
        .try_state::<crate::code_mode::CodeModeRuntime>()
        .map(|cm| cm.host_projects())
        .unwrap_or_default();
    let path = acp.share_projects_path();
    let bytes = brulion_acp::host_projects_json(&projects);
    if write_private_file_atomic(&path, &bytes).is_ok() {
        Some(path)
    } else {
        None
    }
}

pub(super) fn generate_hex_token_256() -> String {
    let mut bytes = [0u8; 32];
    brulion_crypto::system_random(&mut bytes);
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub(super) fn build_acp_share_grant_args(
    device_id: &str,
    scopes: &[String],
    state_file: &Path,
) -> Vec<String> {
    let mut args = vec![
        "acp".to_owned(),
        "grant".to_owned(),
        "--state-file".to_owned(),
        state_file.to_string_lossy().into_owned(),
        device_id.to_owned(),
    ];
    let scope_arg = if scopes.is_empty() {
        "none".to_owned()
    } else {
        scopes.join(",")
    };
    args.push(scope_arg);
    args
}

/// An agent as `brulion-cli acp serve --agents` reads it.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub(super) struct ShareAgent {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) command: String,
}

/// Without the command: a key may be among its arguments.
impl fmt::Debug for ShareAgent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShareAgent")
            .field("id", &self.id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Every installed agent, built in or the user's own, with the command the app itself would run.
pub(super) fn select_share_agents(discovered: &[AcpAgentInfoDto]) -> Vec<ShareAgent> {
    let mut selected: Vec<ShareAgent> = Vec::new();
    for agent in discovered.iter().filter(|a| a.installed) {
        // One id the server refuses would refuse the whole file.
        let valid = !agent.id.is_empty()
            && agent.id.len() <= 64
            && agent
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !valid || selected.iter().any(|a| a.id == agent.id) {
            log::warn!(
                "An agent with an unusable or repeated id is not shared: {:?}",
                agent.id
            );
            continue;
        }
        let program = agent.resolved_path.as_deref().unwrap_or(&agent.command);
        // The server starts agents in the notebook's folder, where a relative path is another.
        let program = if program.contains(['/', '\\']) {
            std::path::absolute(program).map_or_else(
                |_| program.to_owned(),
                |path| path.to_string_lossy().into_owned(),
            )
        } else {
            program.to_owned()
        };
        selected.push(ShareAgent {
            id: agent.id.clone(),
            name: agent.name.clone(),
            command: join_share_command(
                std::iter::once(program.as_str()).chain(agent.args.iter().map(String::as_str)),
            ),
        });
    }
    selected
}

/// Joins words into a command line that `split_command` of `brulion-cli acp serve` splits into
/// the same words: there whitespace separates, `"` quotes, and within quotes `""` and `\"` are a
/// quote. So backslashes stay outside of the quotes, where they are always themselves.
pub(super) fn join_share_command<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for (i, word) in words.enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if word.is_empty() {
            out.push_str("\"\"");
        }
        // Parts end after a run of backslashes, so two quoted ones never touch.
        let mut rest = word;
        while !rest.is_empty() {
            let text_end = rest.find('\\').unwrap_or(rest.len());
            let (text, tail) = rest.split_at(text_end);
            if text.contains(|c: char| c == '"' || c.is_whitespace()) {
                out.push('"');
                out.push_str(&text.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(text);
            }
            rest = tail.trim_start_matches('\\');
            out.push_str(&tail[..tail.len() - rest.len()]);
        }
    }
    out
}

/// Tells the running share of agents that were added, removed or installed since: the server
/// reads the file again by itself, and the notebook's offer names the same agents. Does nothing
/// while the app shares nothing.
pub(super) fn refresh_shared_agents<R: Runtime>(app: &AppHandle<R>) {
    let Some(runtime) = app.try_state::<AcpAgentsRuntime>() else {
        return;
    };
    if !runtime.is_sharing() {
        return;
    }
    let _guard = runtime
        .share_agents_lock
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !runtime.is_sharing() {
        return;
    }
    match runtime.write_shared_agents(false) {
        Ok((agents, true)) => {
            let status = build_share_status(app);
            if status.running
                && let Some(root) = runtime.shared_vault_root()
            {
                publish_share_host_offer_to_vault(&root, None, &status, &agents);
            }
        }
        Ok((_, false)) => {}
        // (Not why: that names a folder.)
        Err(_) => log::warn!("The list of the shared agents could not be written"),
    }
}

/// [`refresh_shared_agents`] on a thread of its own, for callers on the control loop: starting
/// the share holds the lock while it waits for that loop.
#[cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]
pub(crate) fn refresh_shared_agents_later<R: Runtime>(app: &AppHandle<R>) {
    if !app
        .try_state::<AcpAgentsRuntime>()
        .is_some_and(|runtime| runtime.is_sharing())
    {
        return;
    }
    let app = app.clone();
    thread::spawn(move || refresh_shared_agents(&app));
}

fn detect_lan_ipv4() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("1.1.1.1:80").ok()?;
    let addr = sock.local_addr().ok()?;
    let ip = addr.ip();
    if ip.is_ipv4() && !ip.is_loopback() && !ip.is_unspecified() {
        Some(ip.to_string())
    } else {
        None
    }
}

fn detect_local_host_url(port: u16) -> String {
    let host = detect_lan_ipv4()
        .or_else(|| {
            env::var("HOSTNAME")
                .or_else(|_| env::var("COMPUTERNAME"))
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "127.0.0.1".to_owned());
    format!("http://{host}:{port}")
}

pub(super) fn build_share_status<R: Runtime>(app: &AppHandle<R>) -> AcpShareStatusDto {
    build_share_status_explicit(app, false)
}

fn build_share_status_explicit<R: Runtime>(
    app: &AppHandle<R>,
    explicit_probe: bool,
) -> AcpShareStatusDto {
    build_share_status_with_explicit(
        app,
        is_host_tailscale_probe_disabled(),
        explicit_probe,
        probe_tailscale_status,
    )
}

#[cfg(test)]
pub(super) fn build_share_status_with<R: Runtime, F>(
    app: &AppHandle<R>,
    env_disabled: bool,
    probe_ts: F,
) -> AcpShareStatusDto
where
    F: FnOnce() -> (Option<TailscaleStatus>, TailscaleStatusDto),
{
    build_share_status_with_explicit(app, env_disabled, false, probe_ts)
}

pub(super) fn build_share_status_with_explicit<R: Runtime, F>(
    app: &AppHandle<R>,
    env_disabled: bool,
    explicit_probe: bool,
    probe_ts: F,
) -> AcpShareStatusDto
where
    F: FnOnce() -> (Option<TailscaleStatus>, TailscaleStatusDto),
{
    let runtime = app.state::<AcpAgentsRuntime>();
    let state_file = runtime.acp_remote_state_path();
    let cli_available = find_brulion_cli().is_some();
    let persisted_clients = load_share_clients_from_file(&state_file);
    let persisted_devices = runtime.load_persisted_state().acp_devices;
    let vault_root = read_active_vault_path(app);
    let notebook_offers = read_notebook_host_offers(vault_root.as_deref());

    let (
        running,
        port,
        use_tailscale,
        trust_tailnet,
        pairing_code,
        pairing_expires_at_ms,
        paired_clients,
        error,
    ) = {
        let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
        host.paired_clients = persisted_clients;
        if let Some(child) = host.child.as_mut()
            && let Ok(Some(exit)) = child.try_wait()
        {
            let detail = host
                .child_stderr
                .take()
                .map(|mut stderr| stderr.detail_after_exit())
                .unwrap_or_default();
            host.running = false;
            host.child = None;
            host.own_token = None;
            if let Some(old_token) = host.share_grant_token.take()
                && let Some(ipc) = app.try_state::<crate::ipc_server::IpcRuntime>()
            {
                ipc.revoke_share_grant(&old_token);
            }
            if !exit.success() {
                host.error = Some(share_host_exit_error(
                    "brulion-cli acp serve exited",
                    exit,
                    &detail,
                ));
            }
        }

        let now_ms = current_utc_ms();
        if let Some(exp) = host.pairing_expires_at_ms
            && exp <= now_ms
        {
            host.pairing_code = None;
            host.pairing_expires_at_ms = None;
        }

        (
            host.running,
            host.port,
            host.use_tailscale,
            host.trust_tailnet,
            host.pairing_code.clone(),
            host.pairing_expires_at_ms,
            host.paired_clients.clone(),
            host.error.clone(),
        )
    };

    if explicit_probe && !env_disabled {
        runtime.set_tailscale_probe_opted_in(true);
    }

    let probe_ctx = TailscaleProbeContext {
        env_disabled,
        has_paired_devices: !persisted_devices.is_empty(),
        has_notebook_offers: !notebook_offers.is_empty(),
        has_share_activity: running || use_tailscale || !paired_clients.is_empty(),
        session_opted_in: runtime.is_tailscale_probe_opted_in(),
        explicit_request: explicit_probe,
    };
    let (_ts_raw, ts_dto) = probe_tailscale_status_with(probe_ctx, probe_ts);

    let lan_url = detect_local_host_url(port);
    let trimmed_dns = ts_dto.dns_name.trim();
    let tailscale_url = if !trimmed_dns.is_empty() {
        Some(format!(
            "http://{}:{}",
            trimmed_dns.trim_end_matches('.'),
            port
        ))
    } else {
        None
    };
    let effective_url = if use_tailscale {
        tailscale_url.clone().unwrap_or_else(|| lan_url.clone())
    } else {
        lan_url.clone()
    };

    let pairing_uri = pairing_code.as_ref().map(|code| {
        format!(
            "brulion://pair?url={}&code={code}",
            brulion_qt::percent_encoded(&effective_url)
        )
    });
    let pairing_qr_svg = pairing_uri.as_deref().and_then(qr_svg_for_uri);

    let state = if error.is_some() && !running {
        "error".to_owned()
    } else if running {
        "running".to_owned()
    } else {
        "stopped".to_owned()
    };

    AcpShareStatusDto {
        running,
        state,
        port,
        lan_url,
        tailscale_url,
        tailscale_available: ts_dto.running,
        use_tailscale,
        trust_tailnet,
        cli_available,
        pairing_code,
        pairing_uri,
        pairing_expires_at_ms,
        pairing_qr_svg,
        paired_clients,
        error,
    }
}

/// Builds `_meta` sent on `session/new` / `session/resume` / `session/load` for a paired remote
/// ACP host stream (`target_device_id`): attaches `CODE_META_KEY` (`"brulion/code"`) whenever a
/// Code or scratch project is set so the host runs in that project/worktree rather than its vault
/// root, and explicitly records `"brulion/notes"` so `notes_access` is respected on the host.
pub(super) fn build_remote_session_meta(
    project: &str,
    working_dir: &str,
    branch: &str,
    notes_access: bool,
) -> QtObject {
    const NOTES_META_KEY: &str = "brulion/notes";
    let mut meta = QtObject::new();
    meta.insert(NOTES_META_KEY, QtValue::Bool(notes_access));

    let trimmed_proj = project.trim();
    let is_notes_label = trimmed_proj.is_empty()
        || trimmed_proj.eq_ignore_ascii_case("notes")
        || trimmed_proj.eq_ignore_ascii_case("notatki")
        || trimmed_proj.eq_ignore_ascii_case("notizen");
    if !is_notes_label {
        let code_session = if trimmed_proj.eq_ignore_ascii_case(SCRATCH_PROJECT) {
            let thread_name = Path::new(working_dir.trim())
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::trim)
                .filter(|s| is_project_id(s))
                .unwrap_or("scratch")
                .to_owned();
            CodeSession {
                project: SCRATCH_PROJECT.to_owned(),
                worktree: String::new(),
                branch: String::new(),
                thread: thread_name,
            }
        } else {
            let proj_id = if is_project_id(trimmed_proj) {
                trimmed_proj.to_owned()
            } else {
                project_slug(trimmed_proj)
            };
            let wt = working_dir.trim();
            let is_abs = wt.starts_with('/')
                || (wt.len() >= 3
                    && wt.as_bytes()[0].is_ascii_alphabetic()
                    && wt.as_bytes()[1] == b':');
            CodeSession {
                project: proj_id,
                worktree: if is_abs { wt.to_owned() } else { String::new() },
                branch: branch.trim().to_owned(),
                thread: String::new(),
            }
        };
        if !code_session.project.is_empty() {
            meta.insert(CODE_META_KEY, code_session.to_json());
        }
    }
    meta
}

/// Writes `.brulion/config.json` atomically via a `.brulion-tmp-*` sibling file, skipping the
/// write completely when the parsed JSON object or serialized bytes did not change (preventing
/// spurious filesystem-watcher full reloads).
pub(super) fn write_vault_config_atomic_if_changed(
    cfg_path: &Path,
    original_obj: &QtObject,
    existing_raw: &[u8],
    updated_obj: &QtObject,
) {
    if updated_obj == original_obj {
        return;
    }
    let out = brulion_qtjson::to_json(
        &QtValue::Object(updated_obj.clone()),
        brulion_qtjson::JsonFormat::Indented,
    );
    if out.as_bytes() == existing_raw {
        return;
    }
    let Some(parent) = cfg_path.parent() else {
        return;
    };
    let tmp_name = format!(
        ".brulion-tmp-config-{}-{}.json",
        std::process::id(),
        next_id("cfg")
    );
    let tmp_path = parent.join(tmp_name);
    let write_ok = fs::File::create(&tmp_path)
        .and_then(|mut file| {
            file.write_all(out.as_bytes())?;
            file.sync_all()
        })
        .is_ok();
    if write_ok {
        if fs::rename(&tmp_path, cfg_path).is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
    } else {
        let _ = fs::remove_file(&tmp_path);
    }
}

fn remove_share_host_offer_from_vault(vault_root: &str, prev_status: &AcpShareStatusDto) {
    let cfg_path = Path::new(vault_root).join(".brulion").join("config.json");
    if let Ok(raw) = fs::read(&cfg_path)
        && let Ok(QtValue::Object(obj)) = parse_qtjson(&raw)
    {
        let mut updated = hostoffer::without_host_offer(&obj, &prev_status.lan_url);
        if let Some(ref ts_url) = prev_status.tailscale_url {
            updated = hostoffer::without_host_offer(&updated, ts_url);
        }
        write_vault_config_atomic_if_changed(&cfg_path, &obj, &raw, &updated);
    }
}

pub(super) fn publish_share_host_offer_to_vault(
    vault_root: &str,
    prev_status: Option<&AcpShareStatusDto>,
    status: &AcpShareStatusDto,
    share_agents: &[ShareAgent],
) {
    let offer_url = if status.use_tailscale {
        status
            .tailscale_url
            .clone()
            .unwrap_or_else(|| status.lan_url.clone())
    } else {
        status.lan_url.clone()
    };
    let cfg_path = Path::new(vault_root).join(".brulion").join("config.json");
    if let Ok(raw) = fs::read(&cfg_path)
        && let Ok(QtValue::Object(obj)) = parse_qtjson(&raw)
    {
        let mut base = obj.clone();
        if let Some(prev) = prev_status {
            base = hostoffer::without_host_offer(&base, &prev.lan_url);
            if let Some(ref ts_url) = prev.tailscale_url {
                base = hostoffer::without_host_offer(&base, ts_url);
            }
        }
        let offered_agents: Vec<remote::RemoteAgent> = share_agents
            .iter()
            .map(|agent| remote::RemoteAgent {
                id: agent.id.clone(),
                name: agent.name.clone(),
                command: String::new(),
            })
            .collect();
        let offer = hostoffer::HostOffer {
            url: offer_url,
            host: env::var("HOSTNAME")
                .or_else(|_| env::var("COMPUTERNAME"))
                .unwrap_or_else(|_| "Brulion Host".to_owned()),
            agents: offered_agents,
        };
        let updated = hostoffer::with_host_offer(&base, &offer);
        write_vault_config_atomic_if_changed(&cfg_path, &obj, &raw, &updated);
    }
}

/// 12. Returns current GUI Host Sharing (`acpShare`) server status, Tailscale/LAN URLs, active
/// pairing code/QR, and paired client scopes.
///
/// On fresh unenabled profiles `tailscaled` is not probed automatically unless `probe_tailscale`
/// is explicitly `Some(true)` (and probing is not blocked by process environment).
#[tauri::command]
pub async fn acp_share_status<R: Runtime>(
    app: AppHandle<R>,
    probe_tailscale: Option<bool>,
) -> Result<AcpShareStatusDto, String> {
    let explicit_probe = probe_tailscale.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || build_share_status_explicit(&app, explicit_probe))
        .await
        .map_err(|e| format!("ACP share status task failed: {e}"))
}

/// 12b. Persists GUI Host Sharing (`acpShare`) preferences (`port`, `useTailscale`,
/// `trustTailnet`) without starting or stopping the server, returning the refreshed status.
#[tauri::command]
pub async fn acp_share_configure<R: Runtime>(
    app: AppHandle<R>,
    port: Option<u16>,
    use_tailscale: Option<bool>,
    trust_tailnet: Option<bool>,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let next_config = {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(p) = port {
                host.port = p.clamp(1024, 65535);
            }
            if let Some(ts) = use_tailscale {
                host.use_tailscale = ts;
            }
            if let Some(trust) = trust_tailnet {
                host.trust_tailnet = trust;
            }
            PersistedAcpShareConfig {
                port: host.port,
                use_tailscale: host.use_tailscale,
                trust_tailnet: host.trust_tailnet,
            }
        };
        if next_config.use_tailscale && !is_host_tailscale_probe_disabled() {
            runtime.set_tailscale_probe_opted_in(true);
        }
        runtime.save_share_config(next_config)?;
        Ok::<_, String>(build_share_status(&app_for_work))
    })
    .await
    .map_err(|e| format!("ACP share configure task failed: {e}"))?
}

/// 13. Starts sharing this computer's ACP agents (`brulion-cli acp serve` + vault host-offer
/// publication). Fails cleanly instead of faking a running state when `brulion-cli` is missing or
/// exits immediately.
#[tauri::command]
pub async fn acp_share_start<R: Runtime>(
    app: AppHandle<R>,
    port: Option<u16>,
    use_tailscale: Option<bool>,
    trust_tailnet: Option<bool>,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let state_file = runtime.acp_remote_state_path();
        let cli_path = find_brulion_cli();
        let _guard = runtime
            .share_agents_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (share_agents, agents_error) = match runtime.write_shared_agents(true) {
            Ok((agents, _)) => (agents, None),
            Err(why) => (Vec::new(), Some(why)),
        };

        let prev_status = {
            // (Of one that ended by itself the offer is still in its notebook.)
            let is_offered = {
                let host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
                host.running || host.vault_root.is_some()
            };
            if is_offered {
                Some(build_share_status(&app_for_work))
            } else {
                None
            }
        };

        let prev_root = runtime.shared_vault_root();
        // (Started again, for another port say, it goes on with the notebook it serves.)
        let vault_root = prev_root
            .clone()
            .filter(|_| prev_status.as_ref().is_some_and(|prev| prev.running))
            .or_else(|| read_active_vault_path(&app_for_work));

        let projects_file = export_shared_projects_file(&app_for_work);
        let share_grant = app_for_work
            .try_state::<crate::ipc_server::IpcRuntime>()
            .and_then(|ipc| ipc.issue_share_grant("acp-serve"));

        let (started_ok, saved_config) = {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(p) = port {
                host.port = p.clamp(1024, 65535);
            }
            if let Some(ts) = use_tailscale {
                host.use_tailscale = ts;
            }
            if let Some(trust) = trust_tailnet {
                host.trust_tailnet = trust;
            }
            let next_config = PersistedAcpShareConfig {
                port: host.port,
                use_tailscale: host.use_tailscale,
                trust_tailnet: host.trust_tailnet,
            };
            let agents_error = agents_error
                .or_else(|| host.is_over.then(|| "Brulion is closing".to_owned()));
            host.error = None;
            host.running = false;
            host.own_token = None;
            host.projects_file = projects_file.clone();

            if let Some(old_token) = host.share_grant_token.take()
                && let Some(ipc) = app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
            {
                ipc.revoke_share_grant(&old_token);
            }

            host.end_child();

            let ok = if let Some(why) = agents_error {
                host.error = Some(why);
                if let Some((_, ref grant_token)) = share_grant
                    && let Some(ipc) = app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
                {
                    ipc.revoke_share_grant(grant_token);
                }
                false
            } else if let Some(cli) = cli_path {
                if share_agents.is_empty() && share_grant.is_none() {
                    host.error = Some(
                        "No installed ACP coding agent found and desktop share bridge is unavailable"
                            .to_owned(),
                    );
                    false
                } else {
                    let lan_url = detect_local_host_url(host.port);
                    let serve_args = build_acp_share_serve_args_full(
                        host.port,
                        &state_file,
                        vault_root.as_deref(),
                        &runtime.share_agents_path(),
                        projects_file.as_deref(),
                        Some(&lan_url),
                        host.use_tailscale,
                        host.trust_tailnet,
                    );
                    let own_token = generate_hex_token_256();
                    let mut cmd = Command::new(&cli);
                    cmd.args(&serve_args)
                        .env(brulion_acp::OWN_APP_TOKEN_VARIABLE, &own_token)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .stderr(Stdio::piped());
                    // The app's share grant: a Unix socket's path, or on Windows its loopback
                    // port (`tcp://127.0.0.1:<port>`), with the grant's token.
                    if let Some((ref app_address, ref grant_token)) = share_grant {
                        cmd.env(brulion_ipc::client::SOCKET_VARIABLE, app_address)
                            .env(brulion_ipc::client::SHARE_TOKEN_VARIABLE, grant_token);
                    }
                    match cmd.spawn() {
                        Ok(mut child) => {
                            // Drain stderr from the start: a share host that fills the pipe
                            // would otherwise block for ever in `write(2)`.
                            let mut child_stderr = ShareHostStderr::start(&mut child);
                            // Briefly verify the child did not fail immediately (bad flag/port/etc.).
                            thread::sleep(Duration::from_millis(120));
                            match child.try_wait() {
                                Ok(Some(exit)) => {
                                    host.error = Some(share_host_exit_error(
                                        "brulion-cli acp serve exited immediately",
                                        exit,
                                        &child_stderr.detail_after_exit(),
                                    ));
                                    host.running = false;
                                    if let Some((_, ref grant_token)) = share_grant
                                        && let Some(ipc) =
                                            app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
                                    {
                                        ipc.revoke_share_grant(grant_token);
                                    }
                                    false
                                }
                                Ok(None) => {
                                    host.child = Some(child);
                                    host.child_stderr = Some(child_stderr);
                                    host.running = true;
                                    host.own_token = Some(own_token);
                                    host.share_grant_token =
                                        share_grant.as_ref().map(|(_, tok)| tok.clone());
                                    true
                                }
                                Err(e) => {
                                    let _ = child.kill();
                                    let _ = child.wait();
                                    host.error = Some(format!(
                                        "Failed checking brulion-cli acp serve process: {e}"
                                    ));
                                    host.running = false;
                                    if let Some((_, ref grant_token)) = share_grant
                                        && let Some(ipc) =
                                            app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
                                    {
                                        ipc.revoke_share_grant(grant_token);
                                    }
                                    false
                                }
                            }
                        }
                        Err(e) => {
                            host.running = false;
                            host.error = Some(format!("Cannot spawn brulion-cli acp serve: {e}"));
                            if let Some((_, ref grant_token)) = share_grant
                                && let Some(ipc) =
                                    app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
                            {
                                ipc.revoke_share_grant(grant_token);
                            }
                            false
                        }
                    }
                }
            } else {
                host.running = false;
                host.error = Some(
                    "brulion-cli binary was not found on PATH or next to the application".to_owned(),
                );
                if let Some((_, ref grant_token)) = share_grant
                    && let Some(ipc) = app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
                {
                    ipc.revoke_share_grant(grant_token);
                }
                false
            };
            host.vault_root = vault_root.clone().filter(|_| ok);
            (ok, next_config)
        };

        if !started_ok {
            let _ = fs::remove_file(runtime.share_agents_path());
        }
        let _ = runtime.save_share_config(saved_config.clone());

        // Publish/update host offer inside `<vault>/.brulion/config.json` only when actually running.
        if (started_ok || saved_config.use_tailscale) && !is_host_tailscale_probe_disabled() {
            runtime.set_tailscale_probe_opted_in(true);
        }
        let served = vault_root.as_ref().filter(|_| started_ok);
        if let (Some(prev), Some(root)) = (&prev_status, &prev_root)
            && served != Some(root)
        {
            remove_share_host_offer_from_vault(root, prev);
        }
        if let Some(root) = served {
            let status = build_share_status(&app_for_work);
            publish_share_host_offer_to_vault(root, prev_status.as_ref(), &status, &share_agents);
        }

        build_share_status(&app_for_work)
    })
    .await
    .map_err(|e| format!("ACP share start task failed: {e}"))
}

/// 14. Stops GUI Host Sharing (`acpShare`) and removes this host's offer from the vault.
#[tauri::command]
pub async fn acp_share_stop<R: Runtime>(app: AppHandle<R>) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let _guard = runtime
            .share_agents_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_status = build_share_status(&app_for_work);
        let served = {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(old_token) = host.share_grant_token.take()
                && let Some(ipc) = app_for_work.try_state::<crate::ipc_server::IpcRuntime>()
            {
                ipc.revoke_share_grant(&old_token);
            }
            host.end_child();
            host.running = false;
            host.own_token = None;
            host.pairing_code = None;
            host.pairing_expires_at_ms = None;
            host.error = None;
            host.vault_root.take()
        };
        let _ = fs::remove_file(runtime.share_agents_path());
        // (Not started by this run of the app: an offer may be left from the one before.)
        if let Some(root) = served.or_else(|| read_active_vault_path(&app_for_work)) {
            remove_share_host_offer_from_vault(&root, &prev_status);
        }
        build_share_status(&app_for_work)
    })
    .await
    .map_err(|e| format!("ACP share stop task failed: {e}"))
}

/// 15. Generates a cryptographically random 10-minute one-time pairing code (`ABCD-EFGH`),
/// persists its SHA-256 hash into `acp-remote.json` so `acp serve` accepts it, and returns the
/// `brulion://pair` URI and QR SVG.
#[tauri::command]
pub async fn acp_share_create_pairing_code<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let state_file = runtime.acp_remote_state_path();
        let code = generate_pairing_code_8();
        let expires_at_ms = current_utc_ms() + 10 * 60 * 1000;
        persist_pairing_code_to_file(&state_file, &code, expires_at_ms)?;
        {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            host.pairing_code = Some(code);
            host.pairing_expires_at_ms = Some(expires_at_ms);
        }
        Ok::<_, String>(build_share_status(&app_for_work))
    })
    .await
    .map_err(|e| format!("ACP share pairing code task failed: {e}"))?
}

/// 16. Revokes a paired client device from GUI Host Sharing.
#[tauri::command]
pub async fn acp_share_revoke_device<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed = device_id.trim();
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let state_file = runtime.acp_remote_state_path();
        if !trimmed.is_empty() {
            let cli_ok = if let Some(cli) = find_brulion_cli() {
                Command::new(cli)
                    .args([
                        "acp",
                        "revoke",
                        "--state-file",
                        &state_file.to_string_lossy(),
                        trimmed,
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            } else {
                false
            };
            if !cli_ok {
                let _ = remove_device_from_file(&state_file, trimmed);
            }
        }
        {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            host.paired_clients.retain(|c| c.id != trimmed);
        }
        build_share_status(&app_for_work)
    })
    .await
    .map_err(|e| format!("ACP share revoke task failed: {e}"))
}

/// 17. Updates allowed scopes (`see`, `steer`, `start`, also mapping legacy UI names `notes`,
/// `code`, `agents`) for a paired client device.
#[tauri::command]
pub async fn acp_share_update_scopes<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    scopes: Vec<String>,
) -> Result<AcpShareStatusDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed = device_id.trim();
        let clean_scopes = normalize_share_scopes(&scopes);
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let state_file = runtime.acp_remote_state_path();
        if !trimmed.is_empty() {
            let cli_ok = if let Some(cli) = find_brulion_cli() {
                let grant_args = build_acp_share_grant_args(trimmed, &clean_scopes, &state_file);
                Command::new(cli)
                    .args(&grant_args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            } else {
                false
            };
            if !cli_ok {
                let _ = update_device_scopes_in_file(&state_file, trimmed, &clean_scopes);
            }
        }
        {
            let mut host = runtime.share_host.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(client) = host.paired_clients.iter_mut().find(|c| c.id == trimmed) {
                client.scopes = clean_scopes;
            }
        }
        build_share_status(&app_for_work)
    })
    .await
    .map_err(|e| format!("ACP share update scopes task failed: {e}"))
}
