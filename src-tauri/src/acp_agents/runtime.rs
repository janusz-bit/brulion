//! Managed Tauri runtime state (`AcpAgentsRuntime`) owning active local/remote ACP sessions,
//! GUI host sharing state, ephemeral secret drops, and custom agent CRUD.

use std::collections::{HashMap, VecDeque};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::process::ChildStdin;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use brulion_acp::{PROTOCOL_VERSION, remote};
use brulion_qtjson::Object as QtObject;
use tauri::{AppHandle, Manager, Runtime};

use super::discovery::{
    BUILTIN_AGENTS, build_local_mcp_servers_with_profile, current_home_dir,
    discover_agents_in_dirs, find_executable_in_dirs, split_acp_command, standard_search_dirs,
    validate_custom_agent_id,
};
#[cfg(test)]
use super::dto::AcpMessageDto;
use super::dto::{
    AcpActiveSessionSummaryDto, AcpAgentInfoDto, AcpAgentsManageDto, AcpCapabilitiesDto,
    AcpQueueResultDto, AcpSessionInfoDto, AcpSessionPollDto, AcpSessionStartDto,
    LocalAcpSessionStartSpec, PersistedAcpAgentDto,
};
use super::secret_drop::SecretDropStore;
use super::session::{
    AcpLiveSessionSnapshot, AcpPromptPicture, AcpSessionHandle, AcpSessionSnapshot, SessionMsg,
    SessionThreadCtx,
};
use super::session_worker::run_session_thread;
use super::share::{
    AcpShareHostState, ShareAgent, build_remote_session_meta, find_brulion_cli,
    load_share_clients_from_file, select_share_agents, write_private_file_atomic,
};
use super::stderr::drain_stderr_lines;
use super::tailscale::read_active_vault_path;
use super::{STARTUP_HANDSHAKE_TIMEOUT, SessionRegistry, bump_chat_live_revision, next_id};
use crate::acp_delivery::{Deliveries, Ticket};
use crate::acp_remote_stream::{RemoteAgentTarget, UNSENT_LIMIT_MS};
use crate::paths::{
    PersistedAcpAgentConfig, PersistedAcpDevice, PersistedAcpShareConfig, PersistedAcpState,
    load_acp_state, save_acp_state,
};

/// Managed Tauri state owning active local/remote ACP sessions, GUI host sharing, ephemeral secret
/// drops, and state paths.
#[derive(Debug)]
pub struct AcpAgentsRuntime {
    pub(super) state_path: Option<PathBuf>,
    pub(super) cache_dir: Option<PathBuf>,
    pub(super) sessions: SessionRegistry,
    pub(super) secret_drops: Arc<SecretDropStore>,
    pub(super) share_host: Arc<Mutex<AcpShareHostState>>,
    /// Held while sharing starts or stops and while the shared agents are written, so that the
    /// file and the notebook's offer are of the latest agents and of a share that runs.
    pub(super) share_agents_lock: Mutex<()>,
    pub(super) tailscale_probe_enabled: AtomicBool,
    /// [`UNSENT_LIMIT_MS`] but in tests.
    pub(crate) unsent_limit_ms: u64,
    /// The messages for paired computers' agents whose windows wait to hear of them.
    pub(crate) deliveries: Deliveries,
}

impl AcpAgentsRuntime {
    pub fn with_paths(
        state_path: Option<PathBuf>,
        secret_base_dir: Option<PathBuf>,
        cache_dir: Option<PathBuf>,
    ) -> Self {
        let persisted_share = state_path
            .as_deref()
            .map(load_acp_state)
            .map(|s| s.acp_share)
            .unwrap_or_default();
        let mut initial_host = AcpShareHostState::default();
        initial_host.port = persisted_share.port;
        initial_host.use_tailscale = persisted_share.use_tailscale;
        initial_host.trust_tailnet = persisted_share.trust_tailnet;
        let base_dir = secret_base_dir
            .or_else(|| {
                state_path
                    .as_deref()
                    .and_then(Path::parent)
                    .map(|p| p.join("secret-drops"))
            })
            .unwrap_or_else(|| env::temp_dir().join("brulion-secret-drops"));
        let base_str = base_dir.to_string_lossy().into_owned();
        Self {
            state_path,
            cache_dir,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            secret_drops: Arc::new(SecretDropStore::new(&base_str)),
            share_host: Arc::new(Mutex::new(initial_host)),
            share_agents_lock: Mutex::new(()),
            tailscale_probe_enabled: AtomicBool::new(false),
            unsent_limit_ms: UNSENT_LIMIT_MS,
            deliveries: Deliveries::default(),
        }
    }

    /// Wipes every Secret Drop file now, whatever is left of its time, and refuses new ones: the
    /// app ends.
    pub(crate) fn close_secret_drops(&self) {
        self.secret_drops.close();
    }

    pub(super) fn is_tailscale_probe_opted_in(&self) -> bool {
        self.tailscale_probe_enabled.load(Ordering::Acquire)
    }

    pub(super) fn set_tailscale_probe_opted_in(&self, enabled: bool) {
        self.tailscale_probe_enabled
            .store(enabled, Ordering::Release);
    }

    pub(super) fn has_share_activity(&self) -> bool {
        let persisted_clients = load_share_clients_from_file(&self.acp_remote_state_path());
        if !persisted_clients.is_empty() {
            return true;
        }
        let host = self.share_host.lock().unwrap_or_else(|e| e.into_inner());
        host.running || host.use_tailscale
    }

    pub(super) fn load_persisted_state(&self) -> PersistedAcpState {
        self.state_path
            .as_deref()
            .map(load_acp_state)
            .unwrap_or_default()
    }

    pub(super) fn save_persisted_state(&self, state: &PersistedAcpState) -> Result<(), String> {
        let Some(path) = self.state_path.as_deref() else {
            return Err("Persisted shell state directory is unavailable".to_owned());
        };
        save_acp_state(path, state)
    }

    pub(super) fn save_share_config(&self, config: PersistedAcpShareConfig) -> Result<(), String> {
        if self.state_path.is_none() {
            return Ok(());
        }
        let mut persisted = self.load_persisted_state();
        persisted.acp_share = config;
        self.save_persisted_state(&persisted)
    }

    pub(super) fn acp_remote_state_path(&self) -> PathBuf {
        self.state_path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.join("acp-remote.json"))
            .unwrap_or_else(|| env::temp_dir().join("brulion-acp-remote.json"))
    }

    pub(crate) fn share_projects_path(&self) -> PathBuf {
        self.state_path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.join("agent-share").join("projects.json"))
            .unwrap_or_else(|| env::temp_dir().join("brulion-acp-projects.json"))
    }

    pub(super) fn share_agents_path(&self) -> PathBuf {
        self.state_path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.join("agent-share").join("agents.json"))
            .unwrap_or_else(|| env::temp_dir().join("brulion-acp-agents.json"))
    }

    pub(super) fn shared_vault_root(&self) -> Option<String> {
        let host = self.share_host.lock().unwrap_or_else(|e| e.into_inner());
        host.vault_root.clone()
    }

    /// The app quits: nobody reaches its agents any more, and the file with their commands goes.
    /// (The offer stays in the notebook: this computer is still paired.)
    pub(crate) fn end_sharing_on_exit(&self) {
        let mut host = self.share_host.lock().unwrap_or_else(|e| e.into_inner());
        host.is_over = true;
        host.end_child();
        host.running = false;
        let _ = fs::remove_file(self.share_agents_path());
    }

    pub(super) fn is_sharing(&self) -> bool {
        self.share_host
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
    }

    /// Writes the installed agents for `brulion-cli acp serve --agents`, unless the file has them
    /// already (`anew`: also then, with the rights of a file that is the owner's only). Returns them,
    /// and whether the file changed. The caller holds `share_agents_lock`.
    pub(super) fn write_shared_agents(
        &self,
        anew: bool,
    ) -> Result<(Vec<ShareAgent>, bool), String> {
        let agents = select_share_agents(&self.discover_local_agents_live());
        let bytes = serde_json::to_vec_pretty(&agents)
            .map_err(|e| format!("Cannot serialize the shared agents: {e}"))?;
        let path = self.share_agents_path();
        let host = self.share_host.lock().unwrap_or_else(|e| e.into_inner());
        if host.is_over {
            return Err("Brulion is closing".to_owned());
        }
        let changed = anew || fs::read(&path).map_or(true, |old| old != bytes);
        if changed {
            write_private_file_atomic(&path, &bytes)?;
        }
        Ok((agents, changed))
    }

    /// Location of the persistent device-local offline cache for Tailscale/ACP remote threads
    /// (`<app_data>/remote-threads-cache.json`).
    pub(crate) fn remote_threads_cache_path(&self) -> Option<PathBuf> {
        self.state_path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| p.join("remote-threads-cache.json"))
    }

    pub(crate) fn paired_devices_raw(&self) -> Vec<PersistedAcpDevice> {
        self.load_persisted_state().acp_devices
    }

    /// The app's own `acp serve` while it runs: its loopback address and the token that server
    /// knows the app by (`BRULION_ACP_OWN_TOKEN`). The app asks it, as any other host, for the
    /// devices that publish through it (`GET devices`, `chats…?device=`).
    pub(crate) fn own_share_host(&self) -> Option<(String, String)> {
        let host = self.share_host.lock().unwrap_or_else(|e| e.into_inner());
        if !host.running {
            return None;
        }
        let token = host.own_token.clone().filter(|t| !t.is_empty())?;
        Some((format!("http://127.0.0.1:{}", host.port), token))
    }
}

impl Drop for AcpAgentsRuntime {
    fn drop(&mut self) {
        self.close_secret_drops();
    }
}

#[cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]
impl AcpAgentsRuntime {
    pub(crate) fn discover_installed_agents(&self) -> Vec<AcpAgentInfoDto> {
        let home = current_home_dir();
        let dirs = standard_search_dirs(&home);
        let persisted = self.load_persisted_state();
        discover_agents_in_dirs(&dirs, &persisted.acp_agents)
            .into_iter()
            .filter(|a| a.installed)
            .collect()
    }

    pub(crate) fn all_sessions_live(&self) -> Vec<AcpLiveSessionSnapshot> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions
            .values()
            .map(|handle| {
                handle
                    .snapshot
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .to_live_snapshot()
            })
            .collect()
    }

    pub(crate) fn session_send_with_mode(
        &self,
        session_id: &str,
        prompt: String,
        mode: &str,
    ) -> Result<(), String> {
        self.session_send_with_pictures(session_id, prompt, mode, Vec::new())
    }

    /// [`Self::session_send_with_mode`] with the pictures the prompt comes with.
    pub(crate) fn session_send_with_pictures(
        &self,
        session_id: &str,
        prompt: String,
        mode: &str,
        pictures: Vec<AcpPromptPicture>,
    ) -> Result<(), String> {
        self.session_send_with_ticket(session_id, prompt, mode, pictures, None)
    }

    pub(super) fn forget_message(&self, session_id: &str, message_id: &str) {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = sessions.get(session_id) {
            let mut guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            guard.messages.retain(|m| m.id != message_id);
        }
    }

    /// Exposes the session's stdin writer mutex in tests so race tests can pause `start_prompt_turn`.
    #[cfg(test)]
    pub(crate) fn session_stdin_writer(
        &self,
        session_id: &str,
    ) -> Option<Arc<Mutex<Option<ChildStdin>>>> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions
            .get(session_id.trim())
            .map(|h| Arc::clone(&h.stdin_writer))
    }

    /// The session ends in the moment in which the next message comes to it.
    #[cfg(test)]
    pub(crate) fn end_with_the_next_message(&self, session_id: &str) {
        let handle = Arc::clone(&self.sessions.lock().unwrap()[session_id]);
        let (tx, rx) = mpsc::channel();
        *handle.tx.lock().unwrap() = tx;
        let (sessions, id) = (Arc::clone(&self.sessions), session_id.to_owned());
        thread::spawn(move || {
            let message = rx.recv();
            sessions.lock().unwrap().remove(&id);
            drop(message);
        });
    }

    /// The agent of this session runs on a paired computer.
    pub(crate) fn is_session_remote(&self, session_id: &str) -> bool {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions
            .get(session_id.trim())
            .is_some_and(|handle| handle.is_remote)
    }

    /// [`Self::session_send_with_pictures`]; the window that sends it hears with `ticket` whether
    /// it is there.
    pub(crate) fn session_send_with_ticket(
        &self,
        session_id: &str,
        prompt: String,
        mode: &str,
        pictures: Vec<AcpPromptPicture>,
        ticket: Option<Ticket>,
    ) -> Result<(), String> {
        self.session_send_with_ticket_status(session_id, prompt, mode, pictures, ticket)
            .map(|_| ())
    }

    /// Like [`Self::session_send_with_ticket`], returning `Ok(true)` if the prompt joined the
    /// session queue (e.g. a turn was already running) and `Ok(false)` if it started immediately.
    pub(crate) fn session_send_with_ticket_status(
        &self,
        session_id: &str,
        prompt: String,
        mode: &str,
        pictures: Vec<AcpPromptPicture>,
        ticket: Option<Ticket>,
    ) -> Result<bool, String> {
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        let msg = match mode.trim() {
            "queue" => SessionMsg::QueuePrompt {
                prompt,
                pictures,
                ticket,
                reply: reply_tx,
            },
            "steer" => SessionMsg::SteerPrompt {
                prompt,
                pictures,
                ticket,
                reply: reply_tx,
            },
            _ => SessionMsg::Prompt {
                turn_id: next_id("turn"),
                prompt,
                pictures,
                mode: None,
                ticket,
                reply: reply_tx,
            },
        };
        handle.send_msg(msg)?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP session prompt".to_owned())?
    }

    pub(crate) fn session_cancel(&self, session_id: &str) -> Result<bool, String> {
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.get(session_id.trim()).cloned()
        };
        let Some(handle) = handle else {
            return Ok(false);
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::Cancel { reply: reply_tx })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP cancel".to_owned())??;
        Ok(true)
    }

    pub(crate) fn session_answer_by_option(
        &self,
        session_id: &str,
        option_label_or_id: &str,
    ) -> Result<bool, String> {
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.get(session_id.trim()).cloned()
        };
        let Some(handle) = handle else {
            return Ok(false);
        };
        let trimmed = option_label_or_id.trim();
        let matched = {
            let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            guard.pending_approvals.first().map(|approval| {
                let opt = approval
                    .options
                    .iter()
                    .find(|o| {
                        o.id == trimmed || o.name == trimmed || o.name.eq_ignore_ascii_case(trimmed)
                    })
                    .or_else(|| {
                        if trimmed.eq_ignore_ascii_case("allow")
                            || trimmed.eq_ignore_ascii_case("approve")
                        {
                            approval
                                .options
                                .iter()
                                .find(|o| o.kind.starts_with("allow"))
                        } else if trimmed.eq_ignore_ascii_case("reject")
                            || trimmed.eq_ignore_ascii_case("deny")
                        {
                            approval
                                .options
                                .iter()
                                .find(|o| o.kind.starts_with("reject"))
                        } else {
                            None
                        }
                    });
                let approved = opt
                    .map(|o| !o.kind.starts_with("reject"))
                    .unwrap_or_else(|| !trimmed.eq_ignore_ascii_case("reject"));
                (
                    approval.request_id.clone(),
                    approved,
                    opt.map(|o| o.id.clone()),
                )
            })
        };
        let Some((request_id, approved, option_id)) = matched else {
            return Ok(false);
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::PermissionResponse {
            request_id,
            approved,
            option_id,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP permission response".to_owned())??;
        Ok(true)
    }

    pub(crate) fn session_set_option(
        &self,
        session_id: &str,
        option_id: &str,
        value: String,
    ) -> Result<(), String> {
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::SetOption {
            option_id: option_id.trim().to_owned(),
            value,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP option update".to_owned())?
    }

    pub(crate) fn session_resume_queue(&self, session_id: &str) -> Result<bool, String> {
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.get(session_id.trim()).cloned()
        };
        let Some(handle) = handle else {
            return Ok(false);
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::ResumeQueue { reply: reply_tx })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP queue resume".to_owned())?
    }

    /// Returns all discovered built-in and persisted custom ACP agents (both installed and missing).
    pub fn discover_local_agents_live(&self) -> Vec<AcpAgentInfoDto> {
        let home = current_home_dir();
        let dirs = standard_search_dirs(&home);
        let persisted = self.load_persisted_state();
        discover_agents_in_dirs(&dirs, &persisted.acp_agents)
    }

    /// Lists, adds, or removes persisted custom ACP agents in `shell-state.json`.
    pub fn manage_custom_agents(
        &self,
        action: &str,
        id: Option<String>,
        name: Option<String>,
        command: Option<String>,
        args: Option<Vec<String>>,
    ) -> Result<AcpAgentsManageDto, String> {
        let home = current_home_dir();
        let dirs = standard_search_dirs(&home);
        self.manage_custom_agents_in_dirs(&dirs, action, id, name, command, args)
    }

    pub(super) fn manage_custom_agents_in_dirs(
        &self,
        dirs: &[PathBuf],
        action: &str,
        id: Option<String>,
        name: Option<String>,
        command: Option<String>,
        args: Option<Vec<String>>,
    ) -> Result<AcpAgentsManageDto, String> {
        let mut persisted = self.load_persisted_state();
        let message = match action.trim() {
            "list" => None,
            "add" => {
                let agent_id = validate_custom_agent_id(id.as_deref().unwrap_or(""))?;
                if persisted.acp_agents.iter().any(|a| a.id == agent_id) {
                    return Err(format!("Custom ACP agent '{agent_id}' already exists"));
                }
                let raw_cmd = command.unwrap_or_default();
                let trimmed_cmd = raw_cmd.trim();
                if trimmed_cmd.is_empty() {
                    return Err("Custom ACP command must not be empty".to_owned());
                }
                let parts = split_acp_command(trimmed_cmd)?;
                if parts.is_empty() {
                    return Err("Custom ACP command must not be empty".to_owned());
                }
                let clean_args: Vec<String> = args.unwrap_or_default();
                if clean_args.iter().any(|a| a.contains('\0')) {
                    return Err("Custom ACP argument contains NUL byte".to_owned());
                }
                let display_name = name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&agent_id)
                    .to_owned();
                if display_name.contains('\0') {
                    return Err("Custom ACP agent name contains NUL byte".to_owned());
                }
                persisted.acp_agents.push(PersistedAcpAgentConfig {
                    id: agent_id,
                    name: display_name.clone(),
                    command: trimmed_cmd.to_owned(),
                    args: clean_args,
                });
                self.save_persisted_state(&persisted)?;
                Some(format!("Added custom ACP agent '{display_name}'"))
            }
            "remove" => {
                let agent_id = id.as_deref().map(str::trim).unwrap_or("");
                if agent_id.is_empty() {
                    return Err("Custom ACP agent id must not be empty".to_owned());
                }
                if BUILTIN_AGENTS.iter().any(|spec| spec.id == agent_id) {
                    return Err(format!("Cannot remove built-in ACP agent '{agent_id}'"));
                }
                let before = persisted.acp_agents.len();
                persisted.acp_agents.retain(|a| a.id != agent_id);
                if persisted.acp_agents.len() == before {
                    return Err(format!("Custom ACP agent '{agent_id}' not found"));
                }
                self.save_persisted_state(&persisted)?;
                Some(format!("Removed custom ACP agent '{agent_id}'"))
            }
            other => {
                return Err(format!(
                    "Unsupported acp_agents_manage action '{other}' (expected 'list', 'add', or 'remove')"
                ));
            }
        };

        let agents = discover_agents_in_dirs(dirs, &persisted.acp_agents);
        let custom_agents = persisted
            .acp_agents
            .iter()
            .map(|a| PersistedAcpAgentDto {
                id: a.id.clone(),
                name: a.name.clone(),
                command: a.command.clone(),
                args: a.args.clone(),
            })
            .collect();
        Ok(AcpAgentsManageDto {
            agents,
            custom_agents,
            message,
        })
    }

    /// Stops and removes a live ACP session, killing its child process / remote stream and
    /// discarding any ephemeral Secret Drops owned by that session.
    pub fn stop_session_sync(&self, session_id: &str) -> Result<bool, String> {
        let sid = session_id.trim().to_owned();
        let handle = {
            let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.remove(&sid)
        };
        let existed = handle.is_some();
        if let Some(handle) = handle {
            let (reply_tx, reply_rx) = mpsc::channel();
            if handle
                .send_msg(SessionMsg::Stop { reply: reply_tx })
                .is_ok()
            {
                let _ = reply_rx.recv_timeout(Duration::from_secs(3));
            }
            handle.kill_child();
            bump_chat_live_revision();
        }
        // Always discard any ephemeral Secret Drops owned by this session.
        {
            let mut drops = self.secret_drops.lock();
            let now = drops.mono_now_ms();
            let _ = drops.discard_owner_at(&sid, now);
        }
        Ok(existed)
    }

    /// Nothing more is said in this session: the answer being written ends as it stands, and the
    /// messages still waiting in line join the conversation.
    pub(crate) fn end_conversation(&self, session_id: &str) {
        let snapshot = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .map(|handle| Arc::clone(&handle.snapshot))
        };
        if let Some(snapshot) = snapshot {
            let mut guard = snapshot.lock().unwrap_or_else(|e| e.into_inner());
            guard.conversation_ended = true;
            guard.end_unfinished_answer();
            guard.keep_waiting_prompts();
        }
    }

    /// The app quits and its agents end with it: what they were still writing, and what still
    /// waits for them, goes into the threads now.
    pub(crate) fn keep_conversations_on_exit<R: Runtime>(&self, app: &AppHandle<R>) {
        let session_ids: Vec<String> = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.keys().cloned().collect()
        };
        for session_id in &session_ids {
            self.end_conversation(session_id);
        }
        crate::remote_threads::write_owed_on_exit(app);
    }

    /// Inserts a deterministic in-memory live ACP session for unit tests.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_test_session(
        &self,
        session_id: &str,
        status: &str,
        acp_session_id: &str,
        messages: Vec<AcpMessageDto>,
        queued_prompts: Vec<String>,
        error: Option<String>,
    ) {
        let (tx, _rx) = mpsc::channel();
        let snap = Arc::new(Mutex::new(AcpSessionSnapshot {
            session_id: session_id.to_owned(),
            agent_id: "test-agent".to_owned(),
            agent_name: "Test Agent".to_owned(),
            working_dir: String::new(),
            project: String::new(),
            branch: String::new(),
            status: status.to_owned(),
            notes_access: true,
            acp_session_id: acp_session_id.to_owned(),
            capabilities: AcpCapabilitiesDto::default(),
            messages,
            pending_approvals: Vec::new(),
            events: Vec::new(),
            session_info: None,
            activity: None,
            last_stderr: None,
            error,
            ended_at_ms: None,
            queued_prompts: VecDeque::from(queued_prompts),
            queue_held: false,
            conversation_ended: false,
            kept_prompts: Vec::new(),
        }));
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                session_id.to_owned(),
                Arc::new(AcpSessionHandle {
                    snapshot: snap,
                    tx: Mutex::new(tx),
                    child: Arc::new(Mutex::new(None)),
                    #[cfg(test)]
                    stdin_writer: Arc::new(Mutex::new(None)),
                    is_remote: false,
                }),
            );
    }

    /// Applies a session config option (model, mode, effort, boolean flag) and returns the latest
    /// `AcpSessionInfoDto` snapshot.
    pub fn session_set_option_sync(
        &self,
        session_id: &str,
        option_id: String,
        value: String,
    ) -> Result<Option<AcpSessionInfoDto>, String> {
        let trimmed_id = session_id.trim();
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(trimmed_id)
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::SetOption {
            option_id: option_id.trim().to_owned(),
            value,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP option update".to_owned())??;
        let info = handle
            .snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session_info
            .clone();
        Ok(info)
    }

    /// Queues or steers a prompt in an active ACP session and returns the updated queue state.
    pub fn session_queue_sync(
        &self,
        session_id: &str,
        prompt: String,
        steer: bool,
    ) -> Result<AcpQueueResultDto, String> {
        let trimmed_prompt = prompt.trim();
        if trimmed_prompt.is_empty() {
            return Err("Prompt must not be empty".to_owned());
        }
        let trimmed_id = session_id.trim();
        let handle = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(trimmed_id)
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        let msg = if steer {
            SessionMsg::SteerPrompt {
                prompt: trimmed_prompt.to_owned(),
                pictures: Vec::new(),
                ticket: None,
                reply: reply_tx,
            }
        } else {
            SessionMsg::QueuePrompt {
                prompt: trimmed_prompt.to_owned(),
                pictures: Vec::new(),
                ticket: None,
                reply: reply_tx,
            }
        };
        handle.send_msg(msg)?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out waiting for ACP queue update".to_owned())??;
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Ok(AcpQueueResultDto {
            ok: true,
            queued_prompts: guard.queued_prompts.iter().cloned().collect(),
            queue_held: guard.queue_held,
            status: guard.status.clone(),
        })
    }

    /// Releases a held prompt queue and starts the next queued prompt if idle.
    pub fn session_resume_queue_sync(&self, session_id: &str) -> Result<bool, String> {
        self.session_resume_queue(session_id)
    }

    /// Returns the live snapshot for a single ACP session by ID.
    pub(crate) fn session_live_by_id(&self, session_id: &str) -> Option<AcpLiveSessionSnapshot> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let handle = sessions.get(session_id.trim())?;
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Some(guard.to_live_snapshot())
    }

    /// Returns the poll DTO (including `notes_access`, `acp_session_id`, `queued_prompts`,
    /// `queue_held`, and `session_info`) for a single ACP session by ID.
    pub fn session_poll_by_id(&self, session_id: &str) -> Option<AcpSessionPollDto> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let handle = sessions.get(session_id.trim())?;
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Some(guard.to_poll_dto())
    }

    /// Returns whether a live ACP session has vault notes MCP access enabled.
    pub fn session_notes_access(&self, session_id: &str) -> Option<bool> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let handle = sessions.get(session_id.trim())?;
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Some(guard.notes_access)
    }

    /// Returns the underlying agent ACP session ID if established.
    pub fn session_acp_session_id(&self, session_id: &str) -> Option<String> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let handle = sessions.get(session_id.trim())?;
        let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        (!guard.acp_session_id.is_empty()).then(|| guard.acp_session_id.clone())
    }

    /// Spawns a local ACP subprocess OR opens a paired remote ACP HTTPS stream configured by
    /// `spec`, performs the handshake, and returns the started session descriptor.
    pub fn start_session_for_thread<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        spec: LocalAcpSessionStartSpec,
    ) -> Result<AcpSessionStartDto, String> {
        let persisted = self.load_persisted_state();
        let trimmed_agent = spec.agent_id.trim();
        let trimmed_target = spec
            .target_device_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let (
            resolved_cwd,
            agent_name,
            mcp_servers,
            session_meta,
            effective_notes_access,
            child_arc,
            stdin_writer,
            remote,
            target_dev_id,
            target_dev_name,
            tx,
            rx,
        ) = if let Some(dev_id) = trimmed_target {
            let device = persisted
                .acp_devices
                .iter()
                .find(|d| d.id == dev_id)
                .ok_or_else(|| format!("Paired remote ACP device '{dev_id}' not found"))?;
            let remote_agent_id = if trimmed_agent.is_empty() {
                device
                    .agents
                    .first()
                    .map(String::as_str)
                    .unwrap_or("claude")
            } else {
                trimmed_agent
            };
            let label = format!("{remote_agent_id} @ {}", device.name);

            if !remote::normalize_remote_base(&device.url).is_valid() {
                return Err(format!("Invalid remote ACP host URL: {}", device.url));
            }
            // (Empty: the computer's notebook, named once its agent runs.)
            let cwd = spec.working_dir.trim().to_owned();
            let remote_meta = build_remote_session_meta(
                &spec.project,
                &spec.working_dir,
                &spec.branch,
                spec.notes_access,
            );
            let (tx, rx) = mpsc::channel::<SessionMsg>();
            (
                cwd,
                label,
                Vec::new(),
                remote_meta,
                spec.notes_access,
                Arc::new(Mutex::new(None)),
                Arc::new(Mutex::new(None)),
                Some(RemoteAgentTarget {
                    base_url: device.url.clone(),
                    token: device.token.clone(),
                    agent_id: remote_agent_id.to_owned(),
                    device_name: device.name.clone(),
                    unsent_limit_ms: self.unsent_limit_ms,
                }),
                Some(device.id.clone()),
                Some(device.name.clone()),
                tx,
                rx,
            )
        } else {
            let home = current_home_dir();
            let dirs = standard_search_dirs(&home);
            let discovered = discover_agents_in_dirs(&dirs, &persisted.acp_agents);

            let (program, args, agent_name) = if let Some(cmd) = spec
                .custom_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let mut parts = split_acp_command(cmd)?;
                if parts.is_empty() {
                    return Err("Custom ACP command must not be empty".to_owned());
                }
                let prog_token = parts.remove(0);
                let resolved = find_executable_in_dirs(&prog_token, &dirs).ok_or_else(|| {
                    format!("Custom ACP command '{prog_token}' was not found or is not executable")
                })?;
                if let Some(extra) = spec.custom_args.clone() {
                    parts.extend(extra);
                }
                let label = if trimmed_agent.is_empty() {
                    prog_token
                } else {
                    trimmed_agent.to_owned()
                };
                (resolved, parts, label)
            } else {
                let info = discovered
                    .iter()
                    .find(|a| a.id == trimmed_agent)
                    .ok_or_else(|| format!("Unknown ACP agent '{trimmed_agent}'"))?;
                let resolved = info.resolved_path.clone().ok_or_else(|| {
                    if let Some(note) = &info.note {
                        format!("ACP agent '{}' is not ready: {note}", info.name)
                    } else {
                        format!(
                            "ACP agent '{}' ({}) is not installed on PATH",
                            info.name, info.command
                        )
                    }
                })?;
                let effective_args = spec
                    .custom_args
                    .clone()
                    .unwrap_or_else(|| info.args.clone());
                (resolved, effective_args, info.name.clone())
            };

            let active_vault = read_active_vault_path(app);
            let resolved_cwd = {
                if spec.working_dir.contains('\0') {
                    return Err("Working directory contains NUL byte".to_owned());
                }
                let trimmed = spec.working_dir.trim();
                if trimmed.is_empty() {
                    active_vault
                        .clone()
                        .or_else(|| {
                            env::current_dir()
                                .ok()
                                .map(|p| p.to_string_lossy().into_owned())
                        })
                        .unwrap_or_else(|| ".".to_owned())
                } else {
                    trimmed.to_owned()
                }
            };
            if !Path::new(&resolved_cwd).is_dir() {
                return Err(format!("Working directory does not exist: {resolved_cwd}"));
            }
            let local_mcp_servers = build_local_mcp_servers_with_profile(
                find_brulion_cli().as_deref(),
                active_vault.as_deref(),
                spec.notes_access,
                spec.preset_id.as_deref(),
                &spec.switched_tools,
            );
            let notes_attached = !local_mcp_servers.is_empty();

            let mut child = Command::new(&program)
                .args(&args)
                .current_dir(&resolved_cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("Failed to spawn ACP agent '{program}': {e}"))?;

            let child_stdin = child.stdin.take();
            let child_stdout = child
                .stdout
                .take()
                .ok_or_else(|| "Failed to capture ACP agent stdout".to_owned())?;
            let child_stderr = child.stderr.take();

            let (tx, rx) = mpsc::channel::<SessionMsg>();
            let tx_stdout = tx.clone();
            thread::spawn(move || {
                let mut reader = child_stdout;
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            let _ = tx_stdout.send(SessionMsg::StdoutEof(
                                "ACP agent closed its standard output".to_owned(),
                            ));
                            break;
                        }
                        Ok(n) => {
                            if tx_stdout
                                .send(SessionMsg::StdoutBytes(buf[..n].to_vec()))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(e) => {
                            let _ = tx_stdout
                                .send(SessionMsg::StdoutEof(format!("ACP stdout read error: {e}")));
                            break;
                        }
                    }
                }
            });

            if let Some(stderr) = child_stderr {
                let tx_stderr = tx.clone();
                thread::spawn(move || {
                    drain_stderr_lines(stderr, |line| {
                        tx_stderr.send(SessionMsg::StderrLine(line)).is_ok()
                    });
                });
            }

            (
                resolved_cwd,
                agent_name,
                local_mcp_servers,
                QtObject::new(),
                notes_attached,
                Arc::new(Mutex::new(Some(child))),
                Arc::new(Mutex::new(child_stdin)),
                None,
                None,
                None,
                tx,
                rx,
            )
        };

        let session_id = next_id("acp");
        let resolved_project = if !spec.project.trim().is_empty() {
            spec.project.trim().to_owned()
        } else {
            app.try_state::<crate::code_mode::CodeModeRuntime>()
                .map(|cm| {
                    cm.host_projects()
                        .into_iter()
                        .find(|p| {
                            resolved_cwd == p.path
                                || resolved_cwd
                                    .starts_with(&format!("{}/", p.path.trim_end_matches('/')))
                        })
                        .map(|p| p.id)
                        .unwrap_or_default()
                })
                .unwrap_or_default()
        };
        let resolved_agent_id = if trimmed_agent.is_empty() {
            "custom".to_owned()
        } else {
            trimmed_agent.to_owned()
        };
        let snapshot = Arc::new(Mutex::new(AcpSessionSnapshot {
            session_id: session_id.clone(),
            agent_id: resolved_agent_id.clone(),
            agent_name: agent_name.clone(),
            working_dir: resolved_cwd.clone(),
            project: resolved_project,
            branch: spec.branch.trim().to_owned(),
            status: "starting".to_owned(),
            notes_access: effective_notes_access,
            acp_session_id: String::new(),
            capabilities: AcpCapabilitiesDto {
                agent_name,
                agent_version: String::new(),
                images: false,
                embedded_context: false,
                resumes: false,
                protocol_version: PROTOCOL_VERSION,
            },
            messages: Vec::new(),
            pending_approvals: Vec::new(),
            events: Vec::new(),
            session_info: None,
            activity: None,
            last_stderr: None,
            error: None,
            ended_at_ms: None,
            queued_prompts: VecDeque::new(),
            queue_held: false,
            conversation_ended: false,
            kept_prompts: Vec::new(),
        }));

        let (startup_tx, startup_rx) = mpsc::channel::<Result<(), String>>();
        let is_remote = remote.is_some();
        let answers_tx = Mutex::new(tx.clone());
        let handle = Arc::new(AcpSessionHandle {
            snapshot: Arc::clone(&snapshot),
            tx: Mutex::new(tx),
            child: Arc::clone(&child_arc),
            #[cfg(test)]
            stdin_writer: Arc::clone(&stdin_writer),
            is_remote,
        });
        {
            let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.insert(session_id.clone(), Arc::clone(&handle));
        }

        let ctx = SessionThreadCtx {
            app: app.clone(),
            sessions: Arc::clone(&self.sessions),
            session_id: session_id.clone(),
            agent_id: resolved_agent_id,
            working_dir: resolved_cwd,
            mcp_servers,
            session_meta,
            thread_id: spec
                .thread_id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            preset_id: spec
                .preset_id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            notes_access: effective_notes_access,
            resume_acp_session_id: spec
                .resume_acp_session_id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            first_prompt_context: spec
                .first_prompt_context
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            initial_config: spec.initial_config,
            initial_bool_config: spec.initial_bool_config,
            session_resumed: false,
            snapshot: Arc::clone(&snapshot),
            rx,
            stdin_writer,
            child: child_arc,
            remote,
            http_answers: Arc::new(move |answer| {
                let tx = answers_tx.lock().unwrap_or_else(|e| e.into_inner());
                // (The session is over: nobody waits for it.)
                let _ = tx.send(SessionMsg::Http(answer));
            }),
            unsent_prompt: None,
            stopped_unsent: Vec::new(),
            startup_tx: Some(startup_tx),
            queued_pictures: HashMap::new(),
            queued_tickets: HashMap::new(),
        };
        thread::spawn(move || run_session_thread(ctx));

        match startup_rx.recv_timeout(STARTUP_HANDSHAKE_TIMEOUT) {
            Ok(Ok(())) | Err(mpsc::RecvTimeoutError::Timeout) => {
                bump_chat_live_revision();
            }
            Ok(Err(err_msg)) => {
                handle.kill_child();
                let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
                sessions.remove(&session_id);
                return Err(if is_remote {
                    err_msg
                } else {
                    format!("ACP handshake failed: {err_msg}")
                });
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                handle.kill_child();
                let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
                sessions.remove(&session_id);
                return Err("ACP session worker exited during handshake".to_owned());
            }
        }

        let guard = snapshot.lock().unwrap_or_else(|e| e.into_inner());
        Ok(AcpSessionStartDto {
            session_id: guard.session_id.clone(),
            agent_id: guard.agent_id.clone(),
            working_dir: guard.working_dir.clone(),
            capabilities: guard.capabilities.clone(),
            status: guard.status.clone(),
            notes_access: guard.notes_access,
            target_device_id: target_dev_id,
            target_device_name: target_dev_name,
        })
    }

    pub(crate) fn start_local_session_for_remote<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        agent_id: &str,
        working_dir: String,
        project: String,
        branch: String,
        notes_access: bool,
    ) -> Result<String, String> {
        let trimmed_agent = agent_id.trim();
        let chosen_id = if trimmed_agent.is_empty() {
            let discovered = self.discover_local_agents_live();
            discovered
                .into_iter()
                .find(|a| a.installed)
                .map(|a| a.id)
                .ok_or_else(|| "No installed ACP agent available on this computer".to_owned())?
        } else {
            trimmed_agent.to_owned()
        };
        let started = self.start_session_for_thread(
            app,
            LocalAcpSessionStartSpec {
                agent_id: chosen_id,
                working_dir,
                project,
                branch,
                notes_access,
                ..LocalAcpSessionStartSpec::default()
            },
        )?;
        Ok(started.session_id)
    }

    pub(super) fn active_session_summary(&self) -> Option<AcpActiveSessionSummaryDto> {
        // (One whose turn failed is still there, with what waits for it: its own thread ends it.)
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        for handle in sessions.values() {
            let guard = handle.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if guard.status != "stopped" && guard.status != "error" {
                return Some(guard.to_summary_dto());
            }
        }
        None
    }
}
