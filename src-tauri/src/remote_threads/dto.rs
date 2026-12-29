//! Client-side and orchestrator DTOs plus paired/relayed remote target resolution.

use brulion_acp::appchats::{
    RemoteChat, RemoteChatDetail, RemoteChatQuestion, chat_picture_display_name,
    split_chat_pictures,
};
use brulion_acp::{DeviceKind, device_kind_name};
use brulion_app_shell::AgentThread;
use brulion_qt::percent_encoded;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};

use crate::acp_agents::{
    AcpActivityDto, AcpAgentsRuntime, AcpApprovalRequestDto, AcpSessionInfoDto,
};
use crate::paths::PersistedAcpDevice;

// ---------------------------------------------------------------------------
// Phone / Client Side DTOs & HTTP Helpers (works on Android + Desktop)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadSummaryDto {
    pub path: String,
    pub name: String,
    pub partner: String,
    pub partner_name: String,
    pub state: String,
    pub status: String,
    pub question: String,
    pub failure: String,
    pub project: String,
    pub worktree: String,
    pub branch: String,
    pub messages: i32,
    pub waiting: i32,
    pub held: bool,
    pub ended: String,
    pub changed: i32,
}

impl From<RemoteChat> for RemoteThreadSummaryDto {
    fn from(c: RemoteChat) -> Self {
        Self {
            path: c.path,
            name: c.name,
            partner: c.partner,
            partner_name: c.partner_name,
            state: c.state,
            status: c.status,
            question: c.question,
            failure: c.failure,
            project: c.project,
            worktree: c.worktree,
            branch: c.branch,
            messages: c.messages,
            waiting: c.waiting,
            held: c.held,
            ended: c.ended,
            changed: c.changed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadQuestionDto {
    pub text: String,
    pub details: String,
    pub options: Vec<String>,
    pub plan: String,
    pub file: String,
    pub old_text: String,
    pub new_text: String,
}

impl From<RemoteChatQuestion> for RemoteThreadQuestionDto {
    fn from(q: RemoteChatQuestion) -> Self {
        Self {
            text: q.text,
            details: q.details,
            options: q.options,
            plan: q.plan,
            file: q.file,
            old_text: q.old_text,
            new_text: q.new_text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadToolDto {
    pub title: String,
    pub status: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadStepDto {
    pub content: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadOptionChoiceDto {
    pub value: String,
    pub name: String,
    pub group: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadOptionDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub boolean: bool,
    pub current: String,
    pub current_name: String,
    pub choices: Vec<RemoteThreadOptionChoiceDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadDetailDto {
    pub path: String,
    pub state: String,
    pub status: String,
    pub partial: String,
    pub partial_cut: bool,
    pub thoughts: String,
    pub failure: String,
    pub tools: Vec<RemoteThreadToolDto>,
    pub plan: Vec<RemoteThreadStepDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<RemoteThreadQuestionDto>,
    pub waiting: Vec<String>,
    pub held: bool,
    pub options: Vec<RemoteThreadOptionDto>,
    pub messages: i32,
}

impl From<RemoteChatDetail> for RemoteThreadDetailDto {
    fn from(d: RemoteChatDetail) -> Self {
        let question = if d.question.is_empty() {
            None
        } else {
            Some(RemoteThreadQuestionDto::from(d.question))
        };
        Self {
            path: d.path,
            state: d.state,
            status: d.status,
            partial: d.partial,
            partial_cut: d.partial_cut,
            thoughts: d.thoughts,
            failure: d.failure,
            tools: d
                .tools
                .into_iter()
                .map(|t| RemoteThreadToolDto {
                    title: t.title,
                    status: t.status,
                    kind: t.kind,
                })
                .collect(),
            plan: d
                .plan
                .into_iter()
                .map(|s| RemoteThreadStepDto {
                    content: s.content,
                    status: s.status,
                })
                .collect(),
            question,
            waiting: d.waiting.iter().map(|w| waiting_line(w)).collect(),
            held: d.held,
            options: d
                .options
                .into_iter()
                .map(|o| RemoteThreadOptionDto {
                    id: o.id,
                    name: o.name,
                    description: o.description,
                    boolean: o.boolean,
                    current: o.current,
                    current_name: o.current_name,
                    choices: o
                        .choices
                        .into_iter()
                        .map(|c| RemoteThreadOptionChoiceDto {
                            value: c.value,
                            name: c.name,
                            group: c.group,
                        })
                        .collect(),
                })
                .collect(),
            messages: d.messages,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteChatPartnerDto {
    pub id: String,
    pub name: String,
    pub running: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProjectDto {
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHostStateDto {
    pub device_id: String,
    pub name: String,
    pub host: String,
    pub url: String,
    pub online: bool,
    pub app_available: bool,
    pub features: Vec<String>,
    pub revision: i64,
    pub chats: Vec<RemoteThreadSummaryDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<RemoteThreadDetailDto>,
    pub agents: Vec<RemoteChatPartnerDto>,
    pub projects: Vec<RemoteProjectDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// A device that publishes through a host (a phone, the browser), not a host itself: the id
    /// of that host among the paired ones — "self" for this app's own `acp serve` — and its name.
    /// Its `device_id` is `<host>~<device>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_name: Option<String>,
    /// What a published device is: "phone", "browser" or "computer".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// A published device's connection as its host knows it: "online", "asleep" or "offline".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// When the host last heard of a published device (ISO 8601, UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<String>,
    /// What this device may do on a published device's threads (its host's and its own rules).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_steer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_start: Option<bool>,
    /// `true` when hydrated from the device-local offline cache because the host was unreachable
    /// or its desktop app was closed.
    #[serde(default)]
    pub cached: bool,
    /// When this device's remote overview was last synced live (ISO 8601, UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteOverviewDto {
    pub devices: Vec<RemoteHostStateDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadMessageDto {
    pub id: String,
    pub role: String,
    /// The message without its pictures' lines.
    pub text: String,
    pub timestamp: String,
    /// The pictures sent with the message, as the notebook names them
    /// ([`is_chat_picture_path`]; `acp_remote_thread_picture` gives each).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<RemoteThreadPictureDto>,
}

/// A picture of a remote thread's message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadPictureDto {
    /// Its file in the host's notebook ("assets/chat-<token>-photo.jpg").
    pub path: String,
    /// Its own name ("photo.jpg").
    pub name: String,
}

/// A message as a remote thread shows it: its text, and the pictures named in it apart.
pub(super) fn remote_thread_message(
    id: String,
    role: &str,
    text: &str,
    timestamp: String,
) -> RemoteThreadMessageDto {
    let (text, pictures) = split_chat_pictures(text);
    RemoteThreadMessageDto {
        id,
        role: role.to_owned(),
        text,
        timestamp,
        pictures: pictures
            .into_iter()
            .map(|path| RemoteThreadPictureDto {
                name: chat_picture_display_name(&path),
                path,
            })
            .collect(),
    }
}

/// A message that waits its turn, in a line: its text, its pictures by their names.
pub(super) fn waiting_line(text: &str) -> String {
    let (text, pictures) = split_chat_pictures(text);
    if pictures.is_empty() {
        return text;
    }
    let names = pictures
        .iter()
        .map(|p| chat_picture_display_name(p))
        .collect::<Vec<_>>()
        .join(", ");
    if text.is_empty() {
        names
    } else {
        format!("{text} ({names})")
    }
}

/// The bytes of a remote thread's picture (`acp_remote_thread_picture`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePictureDto {
    pub path: String,
    /// "image/png", "image/jpeg", "image/gif" or "image/webp": by the bytes.
    pub mime_type: String,
    /// The bytes, in base64.
    pub data: String,
}

/// A picture the interface sends with a message: its file's name and bytes in base64.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePictureInput {
    pub name: String,
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteThreadSnapshotDto {
    pub device_id: String,
    pub path: String,
    pub revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<RemoteThreadSummaryDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<RemoteThreadDetailDto>,
    pub messages: Vec<RemoteThreadMessageDto>,
    pub page_loaded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// `true` when returned from the device-local offline cache because the host was unreachable.
    #[serde(default)]
    pub cached: bool,
    /// When this transcript was last synced live (ISO 8601, UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteActionResultDto {
    pub ok: bool,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flag: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStartResultDto {
    pub ok: bool,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBranchDto {
    pub name: String,
    pub remote: bool,
    pub current: bool,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBranchesResultDto {
    pub ok: bool,
    pub branches: Vec<RemoteBranchDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFileChangeDto {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub change: String,
    pub additions: i32,
    pub deletions: i32,
    pub binary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProjectChangesDto {
    pub ok: bool,
    pub changes: Vec<RemoteFileChangeDto>,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub(super) fn find_paired_device<R: Runtime>(
    app: &AppHandle<R>,
    device_id: &str,
) -> Result<PersistedAcpDevice, String> {
    let trimmed = device_id.trim();
    if trimmed.is_empty() {
        return Err("deviceId is required".to_owned());
    }
    let runtime = app.state::<AcpAgentsRuntime>();
    runtime
        .paired_devices_raw()
        .into_iter()
        .find(|d| d.id == trimmed)
        .ok_or_else(|| format!("Paired device '{trimmed}' not found"))
}

/// Separates the id of a paired host from the id of a device that publishes through it, in the
/// one id the interface knows such a device by (`dev_1_ab12~dev_phone`).
pub(super) const RELAYED_ID_SEPARATOR: char = '~';
/// The id of this app's own `acp serve` among the hosts it asks.
pub(super) const OWN_HOST_ID: &str = "self";

/// Whom a remote request goes to: a host's own app, or a device that publishes through it (the
/// host relays what is asked of that one: `device=<id>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RemoteTarget {
    pub(super) host: PersistedAcpDevice,
    pub(super) relay: Option<String>,
}

impl RemoteTarget {
    /// The id the interface knows the target by.
    pub(super) fn device_id(&self) -> String {
        match &self.relay {
            Some(device) => relayed_device_id(&self.host.id, device),
            None => self.host.id.clone(),
        }
    }

    /// `GET chats…` of the target: the published device named in the query.
    pub(super) fn chats_endpoint(&self, mut endpoint: String) -> String {
        if let Some(device) = &self.relay {
            endpoint.push(if endpoint.contains('?') { '&' } else { '?' });
            endpoint.push_str("device=");
            endpoint.push_str(&percent_encoded(device));
        }
        endpoint
    }

    /// `POST chats/…` of the target: the published device named in the body.
    pub(super) fn name_in(&self, body: &mut serde_json::Map<String, Value>) {
        if let Some(device) = &self.relay {
            body.insert("device".to_owned(), Value::String(device.clone()));
        }
    }

    pub(super) fn named(&self, mut body: Value) -> Value {
        if let Some(map) = body.as_object_mut() {
            self.name_in(map);
        }
        body
    }
}

pub(super) fn relayed_device_id(host_id: &str, device_id: &str) -> String {
    format!("{host_id}{RELAYED_ID_SEPARATOR}{device_id}")
}

/// A device's id as a host gives it: letters, digits, "_" and "-", 64 at most.
pub(super) fn is_published_device_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `<host>` or `<host>~<device>`: the paired host's id and the device that publishes through it.
pub(super) fn split_remote_device_id(raw: &str) -> Result<(&str, Option<&str>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("deviceId is required".to_owned());
    }
    match trimmed.split_once(RELAYED_ID_SEPARATOR) {
        None => Ok((trimmed, None)),
        Some((host, device)) => {
            if host.is_empty() || !is_published_device_id(device) {
                return Err(format!("Invalid device id '{trimmed}'"));
            }
            Ok((host, Some(device)))
        }
    }
}

/// This app's own `acp serve` as one of the hosts it asks (its loopback address, the app's token
/// there).
pub(super) fn own_host_device(url: String, token: String) -> PersistedAcpDevice {
    PersistedAcpDevice {
        id: OWN_HOST_ID.to_owned(),
        name: String::new(),
        host: "127.0.0.1".to_owned(),
        url,
        token,
        tailnet_trusted: false,
        trust_reason: String::new(),
        device_kind: device_kind_name(DeviceKind::Computer).to_owned(),
        agents: Vec::new(),
        paired_at: String::new(),
    }
}

pub(super) fn find_remote_target<R: Runtime>(
    app: &AppHandle<R>,
    device_id: &str,
) -> Result<RemoteTarget, String> {
    let (host_id, relay) = split_remote_device_id(device_id)?;
    let host = if host_id == OWN_HOST_ID {
        let (url, token) = app
            .state::<AcpAgentsRuntime>()
            .own_share_host()
            .ok_or_else(|| "This computer does not share its agents now".to_owned())?;
        own_host_device(url, token)
    } else {
        find_paired_device(app, host_id)?
    };
    Ok(RemoteTarget {
        host,
        relay: relay.map(str::to_owned),
    })
}

/// Live ACP session metadata linked to a local Agents view thread (`acp_thread_session`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpThreadSessionDto {
    pub linked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streaming_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streaming_thoughts: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_approvals: Vec<AcpApprovalRequestDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<AcpActivityDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_access: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_info: Option<AcpSessionInfoDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queued_prompts: Vec<String>,
    #[serde(default)]
    pub queue_held: bool,
}

impl AcpThreadSessionDto {
    pub(super) fn unlinked() -> Self {
        Self {
            linked: false,
            session_id: None,
            path: None,
            thread_id: None,
            agent_id: None,
            agent_name: None,
            status: None,
            streaming_text: None,
            streaming_thoughts: None,
            pending_approvals: Vec::new(),
            activity: None,
            error: None,
            notes_access: None,
            working_dir: None,
            worktree_path: None,
            branch: None,
            acp_session_id: None,
            session_info: None,
            queued_prompts: Vec::new(),
            queue_held: false,
        }
    }

    pub(super) fn unlinked_with_saved(saved: Option<&AgentThread>) -> Self {
        let mut dto = Self::unlinked();
        if let Some(t) = saved {
            dto.thread_id = Some(t.id.clone());
            dto.notes_access = t.notes_access;
            dto.worktree_path = t.worktree_path.clone();
            dto.branch = t.branch.clone();
            dto.acp_session_id = t.acp_session_id.clone();
        }
        dto
    }
}

/// Result of routing a thread composer prompt to an ACP session (`acp_thread_send`,
/// `acp_thread_delegate`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpThreadSendResultDto {
    pub routed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_access: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub queued: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queued_prompts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_info: Option<AcpSessionInfoDto>,
    #[serde(default)]
    pub needs_acp_setup: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_reason: Option<String>,
    /// The agent runs on a paired computer, which may not have the message yet:
    /// `acp_message_delivery` tells what became of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_id: Option<String>,
}

impl AcpThreadSendResultDto {
    pub(super) fn unrouted() -> Self {
        Self {
            routed: false,
            session_id: None,
            path: None,
            thread_id: None,
            agent_id: None,
            agent_name: None,
            status: None,
            notes_access: None,
            working_dir: None,
            worktree_path: None,
            branch: None,
            env_mode: None,
            acp_session_id: None,
            queued: false,
            queued_prompts: Vec::new(),
            session_info: None,
            needs_acp_setup: false,
            setup_reason: None,
            delivery_id: None,
        }
    }

    pub(super) fn needs_setup(reason: String) -> Self {
        Self {
            needs_acp_setup: true,
            setup_reason: Some(reason),
            delivery_id: None,
            ..Self::unrouted()
        }
    }
}

/// Result of toggling vault Notes MCP access on a thread (`acp_thread_set_notes_access`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpThreadNotesAccessDto {
    pub ok: bool,
    pub thread_id: String,
    pub notes_access: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub restarted: bool,
}
