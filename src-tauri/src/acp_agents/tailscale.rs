//! Tailscale LocalAPI adapters, host probe gating, and remote Host Offer / Trust evaluation.

use std::env;
use std::fs;
use std::io::Read;
#[cfg(unix)]
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use brulion_acp::{hostoffer, remote};
use brulion_qtjson::{Object as QtObject, Value as QtValue, parse as parse_qtjson};
use brulion_qurl::{ParsingMode, Url as QUrl, UrlQuery};
use brulion_tailscale::local_api::{
    Environment as TailscaleEnvironment, LocalApi, LocalSocket, ProgramOutput, SocketError,
    SpawnError, Spawner as TailscaleSpawner, default_program as default_tailscale_program,
    default_socket_path as default_tailscale_socket_path,
};
use brulion_tailscale::{
    HostAddress, Identity as TailscaleIdentity, PeerFacts, Status as TailscaleStatus, TrustPlan,
    decide, is_tailnet_host, is_tailnet_name, plan_trust,
};
use tauri::{AppHandle, Manager, Runtime};

use super::discovery::{
    current_home_dir, find_executable_in_dirs, is_executable_file, standard_search_dirs,
};
use super::dto::{AcpInspectedOfferDto, AcpNotebookOfferDto, TailscalePeerDto, TailscaleStatusDto};
use crate::backend::AppBackend;

/// Set by isolated profile launchers (e.g. `scripts/app-control.sh`) to prevent leaking host
/// network identity (such as host Tailscale tailnet info) into isolated instances.
pub(crate) const ISOLATED_PROFILE_ENV: &str = "BRULION_ISOLATED_PROFILE";

/// Explicit toggle for host `tailscaled` probing:
/// - truthy (`1`, `true`, `yes`, `on`): disables host `tailscaled` probing;
/// - falsy (`0`, `false`, `no`, `off`): allows probing even if `BRULION_ISOLATED_PROFILE` is set.
pub(crate) const NO_TAILSCALE_PROBE_ENV: &str = "BRULION_NO_TAILSCALE_PROBE";

fn parse_env_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Pure env check for whether host `tailscaled` probing is suppressed by process environment.
pub(crate) fn host_tailscale_probe_disabled_in_env(
    get_env: impl Fn(&str) -> Option<String>,
) -> bool {
    if let Some(flag) = get_env(NO_TAILSCALE_PROBE_ENV).and_then(|v| parse_env_bool(&v)) {
        return flag;
    }
    if let Some(isolated) = get_env(ISOLATED_PROFILE_ENV).and_then(|v| parse_env_bool(&v)) {
        return isolated;
    }
    false
}

/// Returns `true` when host `tailscaled` probing is disabled for this process environment.
pub(crate) fn is_host_tailscale_probe_disabled() -> bool {
    host_tailscale_probe_disabled_in_env(|name| env::var(name).ok())
}

/// Inputs governing whether host `tailscaled` may be probed for a given request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct TailscaleProbeContext {
    /// Host `tailscaled` probing is blocked by env (`BRULION_ISOLATED_PROFILE` or
    /// `BRULION_NO_TAILSCALE_PROBE`).
    pub(super) env_disabled: bool,
    /// This profile has at least one persisted paired remote ACP device.
    pub(super) has_paired_devices: bool,
    /// The active notebook advertises at least one synced remote host offer.
    pub(super) has_notebook_offers: bool,
    /// Host sharing (`acpShare`) is running, configured for Tailscale, or has paired clients.
    pub(super) has_share_activity: bool,
    /// The user explicitly opted in during this session (e.g. via `inspectOffer`/`pair` or host
    /// sharing).
    pub(super) session_opted_in: bool,
    /// The current call is an explicit user action requesting Tailscale inspection.
    pub(super) explicit_request: bool,
}

pub(super) fn should_probe_host_tailscale(ctx: TailscaleProbeContext) -> bool {
    if ctx.env_disabled {
        return false;
    }
    ctx.has_paired_devices
        || ctx.has_notebook_offers
        || ctx.has_share_activity
        || ctx.session_opted_in
        || ctx.explicit_request
}

pub(super) fn tailscale_probe_skipped_dto() -> TailscaleStatusDto {
    TailscaleStatusDto {
        available: false,
        running: false,
        backend_state: "Disabled".to_owned(),
        error: None,
        ..TailscaleStatusDto::default()
    }
}

pub(super) fn probe_tailscale_status_with<F>(
    ctx: TailscaleProbeContext,
    probe: F,
) -> (Option<TailscaleStatus>, TailscaleStatusDto)
where
    F: FnOnce() -> (Option<TailscaleStatus>, TailscaleStatusDto),
{
    if !should_probe_host_tailscale(ctx) {
        return (None, tailscale_probe_skipped_dto());
    }
    probe()
}

struct OsTailscaleEnv {
    search_dirs: Vec<PathBuf>,
}

impl OsTailscaleEnv {
    fn new() -> Self {
        let home = current_home_dir();
        Self {
            search_dirs: standard_search_dirs(&home),
        }
    }
}

impl TailscaleEnvironment for OsTailscaleEnv {
    fn var(&self, name: &str) -> Option<String> {
        env::var(name).ok()
    }

    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }

    fn is_executable(&self, path: &str) -> bool {
        is_executable_file(Path::new(path))
    }

    fn find_executable(&self, name: &str) -> Option<String> {
        find_executable_in_dirs(name, &self.search_dirs)
    }

    fn is_windows(&self) -> bool {
        cfg!(windows)
    }
}

struct OsTailscaleSocket;

impl LocalSocket for OsTailscaleSocket {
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
                if e.kind() == io::ErrorKind::TimedOut || e.kind() == io::ErrorKind::WouldBlock {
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
                        if e.kind() == io::ErrorKind::TimedOut
                            || e.kind() == io::ErrorKind::WouldBlock =>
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

struct OsTailscaleSpawner;

impl TailscaleSpawner for OsTailscaleSpawner {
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
        let stdout_thread = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut reader) = stdout_pipe.take() {
                let _ = reader.read_to_end(&mut buf);
            }
            buf
        });
        let stderr_thread = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut reader) = stderr_pipe.take() {
                let _ = reader.read_to_end(&mut buf);
            }
            buf
        });

        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(200));
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let stdout = stdout_thread.join().unwrap_or_default();
                    let stderr = stderr_thread.join().unwrap_or_default();
                    return Ok(ProgramOutput {
                        normal_exit: status.code().is_some(),
                        exit_code: status.code().unwrap_or(-1),
                        stdout,
                        stderr,
                    });
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = stdout_thread.join();
                        let _ = stderr_thread.join();
                        return Err(SpawnError::Timeout);
                    }
                    thread::sleep(Duration::from_millis(25));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(SpawnError::FailedToStart(e.to_string()));
                }
            }
        }
    }
}

pub(super) fn tailscale_status_to_dto(status: &TailscaleStatus) -> TailscaleStatusDto {
    let peers = status
        .peers
        .iter()
        .map(|p| TailscalePeerDto {
            dns_name: p.dns_name.clone(),
            host_name: p.host_name.clone(),
            os: p.os.clone(),
            online: p.online,
            is_own_device: status.user_id != 0 && p.user_id == status.user_id,
        })
        .collect();
    TailscaleStatusDto {
        available: true,
        running: status.running(),
        backend_state: status.backend_state.clone(),
        dns_name: status.dns_name.clone(),
        host_name: status.host_name.clone(),
        ipv4: status.ipv4().map(|addr| addr.to_string()),
        login: status.login.clone(),
        display_name: status.display_name.clone(),
        tailnet: status.tailnet.clone(),
        peers,
        error: None,
    }
}

pub(super) fn probe_tailscale_status() -> (Option<TailscaleStatus>, TailscaleStatusDto) {
    let ts_env = OsTailscaleEnv::new();
    let socket_path = default_tailscale_socket_path(&ts_env);
    let program_path = default_tailscale_program(&ts_env);
    if socket_path.is_empty() && program_path.is_empty() {
        return (
            None,
            TailscaleStatusDto {
                available: false,
                running: false,
                backend_state: "Offline".to_owned(),
                error: Some("Tailscale is not installed or running on this device".to_owned()),
                ..TailscaleStatusDto::default()
            },
        );
    }
    let mut api = LocalApi::new(socket_path, program_path);
    api.set_timeout_ms(2_500);
    let mut socket = OsTailscaleSocket;
    let mut spawner = OsTailscaleSpawner;
    match api.status(&mut socket, &mut spawner) {
        Ok(status) => {
            let dto = tailscale_status_to_dto(&status);
            (Some(status), dto)
        }
        Err(err_msg) => (
            None,
            TailscaleStatusDto {
                available: false,
                running: false,
                backend_state: "Offline".to_owned(),
                error: Some(err_msg),
                ..TailscaleStatusDto::default()
            },
        ),
    }
}

/// Internal parsed host offer before redaction (token is never logged or exposed in `Debug`).
pub(super) struct ParsedOffer {
    pub(super) dto: AcpInspectedOfferDto,
    pub(super) token: String,
    pub(super) pairing_code: String,
}

pub(super) fn evaluate_offer_trust(
    host: &str,
    local_status: Option<&TailscaleStatus>,
) -> (bool, TrustPlan, bool, String) {
    let tailnet_host = is_tailnet_host(host);
    let trimmed_host = host.trim().trim_start_matches('[').trim_end_matches(']');
    let parsed_addr = HostAddress::parse(trimmed_host);
    let peer_addr = if !parsed_addr.is_null() {
        parsed_addr
    } else if is_tailnet_name(trimmed_host) {
        // MagicDNS `.ts.net` routes exclusively over Tailscale's CGNAT WireGuard tunnel.
        HostAddress::parse("100.64.0.1")
    } else {
        HostAddress::default()
    };

    let facts = PeerFacts {
        peer: peer_addr,
        listens_on_loopback_only: false,
        behind_serve: false,
        has_serve_header: false,
        serve_login: String::new(),
    };
    let plan = plan_trust(&facts);

    let lower_host = trimmed_host.trim_end_matches('.').to_ascii_lowercase();
    let matched_peer = local_status.and_then(|st| {
        st.peers
            .iter()
            .find(|p| p.dns_name.eq_ignore_ascii_case(&lower_host))
    });

    let whois_identity = match (local_status, matched_peer) {
        (Some(st), Some(peer)) => {
            let login = if st.user_id != 0 && peer.user_id == st.user_id {
                st.login.clone()
            } else {
                String::new()
            };
            Some(TailscaleIdentity {
                login,
                display_name: st.display_name.clone(),
                node: peer.host_name.clone(),
                node_dns_name: peer.dns_name.clone(),
                tags: Vec::new(),
                user_id: peer.user_id,
            })
        }
        (Some(st), None)
            if tailnet_host
                && st.running()
                && !st.dns_name.is_empty()
                && lower_host == st.dns_name =>
        {
            Some(TailscaleIdentity {
                login: st.login.clone(),
                display_name: st.display_name.clone(),
                node: st.host_name.clone(),
                node_dns_name: st.dns_name.clone(),
                tags: Vec::new(),
                user_id: st.user_id,
            })
        }
        _ => None,
    };

    let allowed_logins: Vec<String> = local_status
        .filter(|st| !st.login.trim().is_empty())
        .map(|st| vec![st.login.clone()])
        .unwrap_or_default();
    let this_node = local_status.map_or("", |st| st.dns_name.as_str());

    let judgement = decide(&facts, whois_identity.as_ref(), &allowed_logins, this_node);
    let reason = if judgement.trusted {
        judgement.why
    } else if tailnet_host && local_status.is_none_or(|st| !st.running()) {
        "Tailnet host verified (WireGuard address); local Tailscale daemon offline".to_owned()
    } else {
        judgement.why
    };
    (tailnet_host, plan, judgement.trusted, reason)
}

pub(super) fn inspect_offer_input(
    raw: &str,
    override_name: Option<&str>,
    local_status: Option<&TailscaleStatus>,
) -> ParsedOffer {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParsedOffer {
            dto: AcpInspectedOfferDto {
                valid: false,
                url: String::new(),
                host: String::new(),
                display_name: String::new(),
                is_tailnet_host: false,
                ask_whois: false,
                serve_header: false,
                trusted: false,
                trust_reason: String::new(),
                has_pairing_code: false,
                has_token: false,
                agents: Vec::new(),
                error: Some("Offer or host URL must not be empty".to_owned()),
            },
            token: String::new(),
            pairing_code: String::new(),
        };
    }

    let mut url_candidate = String::new();
    let mut display_name = String::new();
    let mut pairing_code = String::new();
    let mut token = String::new();
    let mut agents: Vec<String> = Vec::new();

    if trimmed.starts_with('{') {
        if let Ok(QtValue::Object(obj)) = parse_qtjson(trimmed.as_bytes()) {
            let wrapped = if obj.contains_key(hostoffer::HOST_OFFERS_KEY) {
                obj
            } else {
                let mut container = QtObject::new();
                container.insert(
                    hostoffer::HOST_OFFERS_KEY,
                    QtValue::Array(vec![QtValue::Object(obj)]),
                );
                container
            };
            if let Some(offer) = hostoffer::host_offers(&wrapped).into_iter().next() {
                url_candidate = offer.url;
                display_name = offer.host;
                agents = offer.agents.into_iter().map(|a| a.id).collect();
            }
        }
    } else if trimmed.to_ascii_lowercase().starts_with("brulion://") {
        let parsed = QUrl::parse(trimmed, ParsingMode::Tolerant);
        let query = UrlQuery::from_url(&parsed);
        let q_url = query.query_item_value_decoded("url");
        if !q_url.trim().is_empty() {
            url_candidate = q_url.trim().to_owned();
        } else {
            let h = parsed.host();
            let port = parsed.port();
            if !h.is_empty() && !h.eq_ignore_ascii_case("pair") && !h.eq_ignore_ascii_case("acp") {
                url_candidate = if port > 0 {
                    format!("https://{h}:{port}")
                } else {
                    format!("https://{h}")
                };
            }
        }
        let q_host = query.query_item_value_decoded("host");
        let q_name = query.query_item_value_decoded("name");
        if !q_name.trim().is_empty() {
            display_name = q_name.trim().to_owned();
        } else if !q_host.trim().is_empty() {
            display_name = q_host.trim().to_owned();
        }
        let q_code = query.query_item_value_decoded("code");
        if !q_code.trim().is_empty() {
            pairing_code = remote::normalize_pairing_code(&q_code);
        }
        let q_token = query.query_item_value_decoded("token");
        if !q_token.trim().is_empty() {
            token = q_token.trim().to_owned();
        }
        let q_agents = query.query_item_value_decoded("agents");
        if !q_agents.trim().is_empty() {
            agents = q_agents
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
        }
    } else {
        url_candidate = trimmed.to_owned();
    }

    let base = remote::normalize_remote_base(&url_candidate);
    if !base.is_valid() {
        return ParsedOffer {
            dto: AcpInspectedOfferDto {
                valid: false,
                url: String::new(),
                host: String::new(),
                display_name: String::new(),
                is_tailnet_host: false,
                ask_whois: false,
                serve_header: false,
                trusted: false,
                trust_reason: String::new(),
                has_pairing_code: !pairing_code.is_empty(),
                has_token: !token.is_empty(),
                agents,
                error: Some(
                    "Invalid host offer or URL (expected https://, http://, brulion://, or HostOffer JSON)"
                        .to_owned(),
                ),
            },
            token: String::new(),
            pairing_code: String::new(),
        };
    }

    let host = base.host();
    let normalized_url = base.to_display_string();
    if let Some(name) = override_name.map(str::trim).filter(|s| !s.is_empty()) {
        display_name = name.to_owned();
    }
    if display_name.is_empty() {
        display_name = host.split('.').next().unwrap_or(&host).to_owned();
    }

    let (tailnet_host, plan, trusted, trust_reason) = evaluate_offer_trust(&host, local_status);

    ParsedOffer {
        dto: AcpInspectedOfferDto {
            valid: true,
            url: normalized_url,
            host,
            display_name,
            is_tailnet_host: tailnet_host,
            ask_whois: plan.ask_whois,
            serve_header: plan.serve_header,
            trusted,
            trust_reason,
            has_pairing_code: !pairing_code.is_empty(),
            has_token: !token.is_empty(),
            agents,
            error: None,
        },
        token,
        pairing_code,
    }
}

pub(super) fn read_notebook_host_offers(vault_root: Option<&str>) -> Vec<AcpNotebookOfferDto> {
    let Some(root) = vault_root.filter(|s| !s.trim().is_empty()) else {
        return Vec::new();
    };
    let config_path = Path::new(root).join(".brulion").join("config.json");
    let Ok(bytes) = fs::read(config_path) else {
        return Vec::new();
    };
    let Ok(QtValue::Object(obj)) = parse_qtjson(&bytes) else {
        return Vec::new();
    };
    hostoffer::host_offers(&obj)
        .into_iter()
        .map(|offer| AcpNotebookOfferDto {
            url: offer.url,
            host: offer.host,
            agents: offer.agents.into_iter().map(|a| a.id).collect(),
        })
        .collect()
}

pub(super) fn read_active_vault_path<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let backend = app.state::<Mutex<AppBackend>>();
    let guard = backend.lock().unwrap_or_else(|e| e.into_inner());
    guard.active_vault_path().map(str::to_owned)
}
