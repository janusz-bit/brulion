//! Bounded HTTP client helpers and remote host overview/published-device fetching.

use std::time::Duration;

use brulion_acp::appchats::{RemoteChats, is_remote_chat_path};
use brulion_acp::isotime::iso_ms;
use brulion_acp::{
    DEVICES_FEATURE, RemoteDevices, Scope, connection_name, connection_of, device_kind_name,
};
use brulion_chat::{Role as ChatRole, parse as parse_chat_markdown};
use brulion_qt::percent_encoded;
use brulion_qtjson::{Value as QtValue, parse as parse_qt_json};
use serde_json::Value;

use super::dto::*;
use super::paths::current_utc_ms;
use super::{DEFAULT_OVERVIEW_TIMEOUT_SECS, REMOTE_HTTP_MAX_BODY_BYTES};
use crate::acp_agents::build_no_redirect_http_client;
use crate::paths::PersistedAcpDevice;

pub(super) fn endpoint_url(base: &str, endpoint: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    let clean_ep = endpoint.trim_start_matches('/');
    if trimmed.ends_with("/acp/v1") {
        format!("{trimmed}/{clean_ep}")
    } else {
        format!("{trimmed}/acp/v1/{clean_ep}")
    }
}

pub(super) fn extract_api_error_message(status: u16, body: &[u8]) -> (String, String) {
    if let Ok(parsed) = serde_json::from_slice::<Value>(body)
        && let Some(err) = parsed.get("error").and_then(Value::as_object)
    {
        let code = err
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("error")
            .to_owned();
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if !msg.is_empty() {
            return (code, msg);
        }
        return (code.clone(), format!("HTTP {status} ({code})"));
    }
    (format!("http_{status}"), format!("HTTP {status}"))
}

pub(super) async fn http_get_bounded(
    client: &tauri_plugin_http::reqwest::Client,
    url: &str,
    token: &str,
    timeout_secs: u64,
) -> Result<(u16, Vec<u8>), String> {
    let mut req = client
        .get(url)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(timeout_secs));
    if !token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", token.trim()));
    }
    let mut resp = req.send().await.map_err(|e| e.without_url().to_string())?;
    let status = resp.status().as_u16();
    if (300..400).contains(&status) {
        return Err(format!("Refused HTTP {status} redirect from remote host"));
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if out.len().saturating_add(chunk.len()) > REMOTE_HTTP_MAX_BODY_BYTES {
            return Err("Remote host response exceeded maximum size".to_owned());
        }
        out.extend_from_slice(&chunk);
    }
    Ok((status, out))
}

/// Why a POST has no answer.
pub(super) enum PostFailure {
    /// The connection was not made: the host has nothing of it.
    NotReached(String),
    /// It was, and no answer came whole: the host may have done what was asked.
    Lost(String),
    /// An answer that is not taken (a redirect, one too large).
    BadAnswer(String),
}

impl PostFailure {
    fn of(error: tauri_plugin_http::reqwest::Error) -> Self {
        let not_reached = error.is_connect() || error.is_builder();
        let why = error.without_url().to_string();
        if not_reached {
            Self::NotReached(why)
        } else {
            Self::Lost(why)
        }
    }
}

pub(super) async fn post_json(
    client: &tauri_plugin_http::reqwest::Client,
    url: &str,
    token: &str,
    body: &Value,
    timeout_secs: u64,
) -> Result<(u16, Vec<u8>), PostFailure> {
    let mut req = client
        .post(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .body(body.to_string())
        .timeout(Duration::from_secs(timeout_secs));
    if !token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", token.trim()));
    }
    let mut resp = req.send().await.map_err(PostFailure::of)?;
    let status = resp.status().as_u16();
    if (300..400).contains(&status) {
        return Err(PostFailure::BadAnswer(format!(
            "Refused HTTP {status} redirect from remote host"
        )));
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(PostFailure::of)? {
        if out.len().saturating_add(chunk.len()) > REMOTE_HTTP_MAX_BODY_BYTES {
            return Err(PostFailure::BadAnswer(
                "Remote host response exceeded maximum size".to_owned(),
            ));
        }
        out.extend_from_slice(&chunk);
    }
    Ok((status, out))
}

pub(super) async fn http_post_json_bounded(
    client: &tauri_plugin_http::reqwest::Client,
    url: &str,
    token: &str,
    body: &Value,
    timeout_secs: u64,
) -> Result<(u16, Vec<u8>), String> {
    post_json(client, url, token, body, timeout_secs)
        .await
        .map_err(|failure| match failure {
            PostFailure::NotReached(why) | PostFailure::Lost(why) | PostFailure::BadAnswer(why) => {
                why
            }
        })
}

pub(super) async fn http_delete_bounded(
    client: &tauri_plugin_http::reqwest::Client,
    url: &str,
    token: &str,
    timeout_secs: u64,
) -> Result<(u16, Vec<u8>), String> {
    let mut req = client
        .delete(url)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(timeout_secs));
    if !token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", token.trim()));
    }
    let mut resp = req.send().await.map_err(|e| e.without_url().to_string())?;
    let status = resp.status().as_u16();
    if (300..400).contains(&status) {
        return Err(format!("Refused HTTP {status} redirect from remote host"));
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if out.len().saturating_add(chunk.len()) > REMOTE_HTTP_MAX_BODY_BYTES {
            return Err("Remote host response exceeded maximum size".to_owned());
        }
        out.extend_from_slice(&chunk);
    }
    Ok((status, out))
}

pub(super) fn parse_remote_chats_bytes(bytes: &[u8]) -> Result<RemoteChats, String> {
    let val = parse_qt_json(bytes).map_err(|_| "Invalid JSON from remote host".to_owned())?;
    let obj = val
        .as_object()
        .ok_or_else(|| "Expected JSON object from remote host".to_owned())?;
    RemoteChats::from_json(obj).ok_or_else(|| "Invalid chats payload from remote host".to_owned())
}

pub(super) fn parse_markdown_messages(text: &str) -> Vec<RemoteThreadMessageDto> {
    let conv = parse_chat_markdown(text);
    conv.messages
        .into_iter()
        .enumerate()
        .map(|(idx, m)| {
            let role = match m.role {
                ChatRole::User => "user",
                ChatRole::Assistant => "assistant",
            };
            let timestamp = m
                .time
                .map(|dt| format!("{:02}:{:02}", dt.hour(), dt.minute()))
                .unwrap_or_default();
            remote_thread_message(format!("remote-msg-{}", idx + 1), role, &m.text, timestamp)
        })
        .collect()
}

pub(super) async fn fetch_single_host_overview(
    dev: PersistedAcpDevice,
    watch_path: Option<String>,
) -> RemoteHostStateDto {
    let mut state = RemoteHostStateDto {
        device_id: dev.id.clone(),
        name: dev.name.clone(),
        host: dev.host.clone(),
        url: dev.url.clone(),
        online: false,
        app_available: false,
        features: Vec::new(),
        revision: 0,
        chats: Vec::new(),
        detail: None,
        agents: Vec::new(),
        projects: Vec::new(),
        error: None,
        via_device_id: None,
        via_name: None,
        kind: None,
        connection: None,
        last_seen: None,
        can_steer: None,
        can_start: None,
        cached: false,
        last_synced_at: None,
    };

    let client = match build_no_redirect_http_client(4, DEFAULT_OVERVIEW_TIMEOUT_SECS) {
        Ok(c) => c,
        Err(err) => {
            state.error = Some(err);
            return state;
        }
    };

    // 1. GET /acp/v1/info
    let info_url = endpoint_url(&dev.url, "info");
    match http_get_bounded(
        &client,
        &info_url,
        &dev.token,
        DEFAULT_OVERVIEW_TIMEOUT_SECS,
    )
    .await
    {
        Ok((200, body)) => {
            state.online = true;
            if let Ok(parsed) = serde_json::from_slice::<Value>(&body) {
                if let Some(feats) = parsed.get("features").and_then(Value::as_array) {
                    state.features = feats
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                }
                if let Some(agents) = parsed.get("agents").and_then(Value::as_array) {
                    for a in agents {
                        let id = a.get("id").and_then(Value::as_str).unwrap_or_default();
                        let name = a.get("name").and_then(Value::as_str).unwrap_or(id);
                        if !id.is_empty() {
                            state.agents.push(RemoteChatPartnerDto {
                                id: format!("acp:{id}"),
                                name: name.to_owned(),
                                running: 0,
                            });
                        }
                    }
                }
            }
        }
        Ok((status, body)) => {
            let (_code, msg) = extract_api_error_message(status, &body);
            state.error = Some(msg);
            return state;
        }
        Err(err) => {
            state.error = Some(err);
            return state;
        }
    }

    // 2. GET /acp/v1/chats?since=-1&wait=0[&path=...]
    let mut chats_ep = "chats?since=-1&wait=0".to_owned();
    if let Some(p) = watch_path
        .as_deref()
        .map(str::trim)
        .filter(|p| is_remote_chat_path(p))
    {
        chats_ep.push_str("&path=");
        chats_ep.push_str(&percent_encoded(p));
    }
    let chats_url = endpoint_url(&dev.url, &chats_ep);
    match http_get_bounded(
        &client,
        &chats_url,
        &dev.token,
        DEFAULT_OVERVIEW_TIMEOUT_SECS,
    )
    .await
    {
        Ok((200, body)) => match parse_remote_chats_bytes(&body) {
            Ok(rc) => {
                state.app_available = true;
                state.revision = rc.revision;
                state.chats = rc
                    .chats
                    .into_iter()
                    .map(RemoteThreadSummaryDto::from)
                    .collect();
                state.detail = rc.detail.map(RemoteThreadDetailDto::from);
                if !rc.agents.is_empty() {
                    state.agents = rc
                        .agents
                        .into_iter()
                        .map(|a| RemoteChatPartnerDto {
                            id: a.id,
                            name: a.name,
                            running: a.running,
                        })
                        .collect();
                }
            }
            Err(err) => {
                state.error = Some(err);
            }
        },
        Ok((503, body)) => {
            state.app_available = false;
            let (code, msg) = extract_api_error_message(503, &body);
            if code != "app_unavailable" {
                state.error = Some(msg);
            }
        }
        Ok((404, _)) => {
            state.app_available = false;
        }
        Ok((status, body)) => {
            let (_code, msg) = extract_api_error_message(status, &body);
            state.error = Some(msg);
        }
        Err(err) => {
            state.error = Some(err);
        }
    }

    // 3. GET /acp/v1/projects
    let projects_url = endpoint_url(&dev.url, "projects");
    if let Ok((200, body)) = http_get_bounded(
        &client,
        &projects_url,
        &dev.token,
        DEFAULT_OVERVIEW_TIMEOUT_SECS,
    )
    .await
        && let Ok(parsed) = serde_json::from_slice::<Value>(&body)
        && let Some(items) = parsed.get("projects").and_then(Value::as_array)
    {
        for p in items {
            let id = p
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            let name = p.get("name").and_then(Value::as_str).unwrap_or(id).trim();
            let path = p
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            if !id.is_empty() {
                state.projects.push(RemoteProjectDto {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    path: path.to_owned(),
                });
            }
        }
    }

    state
}

/// The conversation the interface shows in full: of a host's own app, or of a device that
/// publishes through a host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RemoteWatch {
    host_id: String,
    relay: Option<String>,
    pub(super) path: String,
}

impl RemoteWatch {
    pub(super) fn new(device_id: Option<&str>, path: Option<&str>) -> Option<Self> {
        let path = path.map(str::trim).filter(|p| is_remote_chat_path(p))?;
        let (host_id, relay) = split_remote_device_id(device_id?).ok()?;
        Some(Self {
            host_id: host_id.to_owned(),
            relay: relay.map(str::to_owned),
            path: path.to_owned(),
        })
    }

    /// The watched conversation of `host_id`'s own app.
    fn on_host(&self, host_id: &str) -> Option<String> {
        (self.host_id == host_id && self.relay.is_none()).then(|| self.path.clone())
    }

    /// The watched conversation of a device that publishes through `host_id`: `(device, path)`.
    pub(super) fn published_on(&self, host_id: &str) -> Option<(String, String)> {
        if self.host_id != host_id {
            return None;
        }
        self.relay
            .as_ref()
            .map(|device| (device.clone(), self.path.clone()))
    }
}

/// A paired host and, after it, the devices that publish through it (a host that lists them:
/// GET info's feature `devices`).
pub(super) async fn fetch_host_with_published(
    dev: PersistedAcpDevice,
    watch: Option<RemoteWatch>,
) -> Vec<RemoteHostStateDto> {
    let host_watch = watch.as_ref().and_then(|w| w.on_host(&dev.id));
    let state = fetch_single_host_overview(dev.clone(), host_watch).await;
    let lists_devices = state.online && state.features.iter().any(|f| f == DEVICES_FEATURE);
    let mut out = vec![state];
    if lists_devices {
        let followed = watch.as_ref().and_then(|w| w.published_on(&dev.id));
        out.extend(fetch_published_devices(&dev, followed).await);
    }
    out
}

/// The devices that publish through `host` (`GET devices`), each with its conversations as the
/// host keeps them (`GET chats?device=<id>`): not the host itself, not this device (the host's
/// `you`), not one this device may not see. `followed`: the device and conversation shown in
/// full here, whose details that device then publishes.
pub(super) async fn fetch_published_devices(
    host: &PersistedAcpDevice,
    followed: Option<(String, String)>,
) -> Vec<RemoteHostStateDto> {
    let Ok(client) = build_no_redirect_http_client(4, DEFAULT_OVERVIEW_TIMEOUT_SECS) else {
        return Vec::new();
    };
    let devices_url = endpoint_url(&host.url, "devices");
    let Ok((200, body)) = http_get_bounded(
        &client,
        &devices_url,
        &host.token,
        DEFAULT_OVERVIEW_TIMEOUT_SECS,
    )
    .await
    else {
        return Vec::new();
    };
    let Ok(QtValue::Object(listed)) = parse_qt_json(&body) else {
        return Vec::new();
    };
    let listed = RemoteDevices::from_json(&listed);
    let now = current_utc_ms();

    let mut out = Vec::new();
    for device in listed.devices {
        if device.id == "host" || device.id == listed.you || !device.scopes.contains(Scope::See) {
            continue;
        }
        let target = RemoteTarget {
            host: host.clone(),
            relay: Some(device.id.clone()),
        };
        let mut state = RemoteHostStateDto {
            device_id: target.device_id(),
            name: if device.name.is_empty() {
                device.id.clone()
            } else {
                device.name.clone()
            },
            host: host.host.clone(),
            url: String::new(),
            online: false,
            app_available: true,
            features: device.features.clone(),
            revision: 0,
            chats: Vec::new(),
            detail: None,
            agents: Vec::new(),
            projects: Vec::new(),
            error: None,
            via_device_id: Some(host.id.clone()),
            via_name: Some(host.name.clone()),
            kind: Some(device_kind_name(device.kind).to_owned()),
            connection: Some(
                connection_name(connection_of(device.last_seen, device.active, now)).to_owned(),
            ),
            last_seen: device.last_seen.map(iso_ms),
            can_steer: Some(device.scopes.contains(Scope::Steer)),
            can_start: Some(device.scopes.contains(Scope::Start)),
            cached: false,
            last_synced_at: None,
        };

        let mut chats_ep = "chats?since=-1&wait=0".to_owned();
        if let Some((_, path)) = followed.as_ref().filter(|(id, _)| *id == device.id) {
            chats_ep.push_str("&path=");
            chats_ep.push_str(&percent_encoded(path));
        }
        let chats_url = endpoint_url(&host.url, &target.chats_endpoint(chats_ep));
        match http_get_bounded(
            &client,
            &chats_url,
            &host.token,
            DEFAULT_OVERVIEW_TIMEOUT_SECS,
        )
        .await
        {
            Ok((200, body)) => match parse_remote_chats_bytes(&body) {
                Ok(rc) => {
                    state.online = true;
                    state.revision = rc.revision;
                    state.chats = rc
                        .chats
                        .into_iter()
                        .map(RemoteThreadSummaryDto::from)
                        .collect();
                    state.detail = rc.detail.map(RemoteThreadDetailDto::from);
                    state.agents = rc
                        .agents
                        .into_iter()
                        .map(|a| RemoteChatPartnerDto {
                            id: a.id,
                            name: a.name,
                            running: a.running,
                        })
                        .collect();
                }
                Err(err) => state.error = Some(err),
            },
            // Unpaired on the host, or not allowed any more, between the two answers.
            Ok((403 | 404, _)) => continue,
            Ok((status, body)) => {
                let (_code, msg) = extract_api_error_message(status, &body);
                state.error = Some(msg);
            }
            Err(err) => state.error = Some(err),
        }
        out.push(state);
    }
    out
}
