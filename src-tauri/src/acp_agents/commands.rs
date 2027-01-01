//! Registered Tauri IPC commands for ACP agent discovery, session control, usage/limits,
//! ephemeral secret drops, and remote device pairing.

use std::collections::BTreeMap;
use std::env;
use std::sync::mpsc;
use std::time::Duration;

use brulion_acp::{devices, hostoffer, remote};
use brulion_tailscale::Status as TailscaleStatus;
use jiff::tz::TimeZone;
use tauri::{AppHandle, Manager, Runtime};

use super::discovery::{
    current_env_map, current_home_dir, discover_agents_in_dirs, standard_search_dirs,
};
use super::dto::{
    AcpAgentsManageDto, AcpDevicesManageDto, AcpDiscoverResultDto, AcpOkDto, AcpPairedDeviceDto,
    AcpQueueResultDto, AcpSessionOptionResultDto, AcpSessionPollDto, AcpSessionSendDto,
    AcpSessionStartDto, AgentLimitsStatusDto, AgentUsageSummaryDto, LocalAcpSessionStartSpec,
    SecretDropInfoDto, SecretDropListDto, TailscaleStatusDto,
};
use super::runtime::AcpAgentsRuntime;
use super::session::{SessionMsg, build_no_redirect_http_client};
use super::share::refresh_shared_agents;
use super::tailscale::{
    TailscaleProbeContext, inspect_offer_input, is_host_tailscale_probe_disabled,
    probe_tailscale_status, probe_tailscale_status_with, read_active_vault_path,
    read_notebook_host_offers,
};
use super::usage_limits::{inspect_limits_live_for_home, scan_usage_for_home};
use super::{DEFAULT_USAGE_DAYS, current_utc_ms, format_utc_iso, next_id, truncate_str};
use crate::acp_delivery::AcpDeliveryDto;
use crate::paths::PersistedAcpDevice;

/// 1. Probes PATH and standard install locations for local ACP coding agents (`antigravity`,
/// `claude`, `codex`, `gemini`, `opencode`, plus saved custom binaries) and returns active session
/// summary if any.
#[tauri::command]
pub async fn acp_discover_agents<R: Runtime>(
    app: AppHandle<R>,
) -> Result<AcpDiscoverResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let persisted = runtime.load_persisted_state();
        let home = current_home_dir();
        let dirs = standard_search_dirs(&home);
        let agents = discover_agents_in_dirs(&dirs, &persisted.acp_agents);
        let active_session = runtime.active_session_summary();
        // An agent may have been installed since the share wrote them.
        refresh_shared_agents(&app_for_work);
        Ok::<_, String>(AcpDiscoverResultDto {
            agents,
            active_session,
        })
    })
    .await
    .map_err(|e| format!("ACP discovery task failed: {e}"))?
}

/// 2. Spawns a local ACP coding agent subprocess over stdio OR opens a remote ACP HTTPS stream on a
/// paired linked device (`target_device_id`), performs the ACP `initialize` + `session/new` (or
/// `session/resume` / `session/load` when `resume_session_id` is supplied) handshake, emits live
/// `"brulion://acp-event"` events, and returns the session descriptor.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn acp_session_start<R: Runtime>(
    app: AppHandle<R>,
    agent_id: String,
    working_dir: String,
    custom_command: Option<String>,
    custom_args: Option<Vec<String>>,
    target_device_id: Option<String>,
    notes_access: Option<bool>,
    resume_session_id: Option<String>,
    project: Option<String>,
    branch: Option<String>,
) -> Result<AcpSessionStartDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        runtime.start_session_for_thread(
            &app_for_work,
            LocalAcpSessionStartSpec {
                agent_id,
                working_dir,
                custom_command,
                custom_args,
                target_device_id,
                project: project.unwrap_or_default(),
                branch: branch.unwrap_or_default(),
                notes_access: notes_access.unwrap_or(false),
                resume_acp_session_id: resume_session_id,
                first_prompt_context: None,
                initial_config: BTreeMap::new(),
                initial_bool_config: BTreeMap::new(),
                thread_id: None,
                preset_id: None,
                switched_tools: BTreeMap::new(),
            },
        )
    })
    .await
    .map_err(|e| format!("ACP session start task failed: {e}"))?
}

/// 3. Sends a live prompt turn to an active ACP coding session.
#[tauri::command]
pub async fn acp_session_send<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    prompt: String,
    mode: Option<String>,
) -> Result<AcpSessionSendDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed_prompt = prompt.trim();
        if trimmed_prompt.is_empty() {
            return Err("Prompt must not be empty".to_owned());
        }
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let handle = {
            let sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let turn_id = next_id("turn");
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::Prompt {
            turn_id: turn_id.clone(),
            prompt: trimmed_prompt.to_owned(),
            pictures: Vec::new(),
            mode,
            ticket: None,
            reply: reply_tx,
        })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out dispatching ACP prompt".to_owned())??;
        Ok::<_, String>(AcpSessionSendDto { ok: true, turn_id })
    })
    .await
    .map_err(|e| format!("ACP send task failed: {e}"))?
}

/// 4. Answers a pending ACP tool-approval request (`allow` / `reject`).
#[tauri::command]
pub async fn acp_session_respond_permission<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    request_id: String,
    approved: bool,
    option_id: Option<String>,
) -> Result<AcpOkDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let handle = {
            let sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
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
            .map_err(|_| "Timed out answering ACP permission request".to_owned())??;
        Ok::<_, String>(AcpOkDto { ok: true })
    })
    .await
    .map_err(|e| format!("ACP permission task failed: {e}"))?
}

/// 5a. Gracefully cancels the active turn in an ACP session (`session/cancel`) without killing the
/// underlying agent process.
#[tauri::command]
pub async fn acp_session_cancel<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<AcpOkDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let handle = {
            let sessions = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))?
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        handle.send_msg(SessionMsg::Cancel { reply: reply_tx })?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timed out cancelling ACP turn".to_owned())??;
        Ok::<_, String>(AcpOkDto { ok: true })
    })
    .await
    .map_err(|e| format!("ACP cancel task failed: {e}"))?
}

/// 5. Cancels and terminates an active ACP child process and discards any secret drops owned by
/// that session.
#[tauri::command]
pub async fn acp_session_stop<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<AcpOkDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        // The answer it was writing stays in the thread, as far as it got, and so does what waited
        // for its end.
        let _ = runtime.session_cancel(&session_id);
        crate::remote_threads::keep_ended_acp_session(&app_for_work, &session_id);
        let _ = runtime.stop_session_sync(&session_id)?;
        Ok::<_, String>(AcpOkDto { ok: true })
    })
    .await
    .map_err(|e| format!("ACP stop task failed: {e}"))?
}

/// 6. Polls buffered events, messages, pending tool-approval requests, and state for an ACP
/// session.
#[tauri::command]
pub async fn acp_session_poll<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<AcpSessionPollDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        runtime
            .session_poll_by_id(&session_id)
            .ok_or_else(|| format!("Unknown ACP session '{session_id}'"))
    })
    .await
    .map_err(|e| format!("ACP poll task failed: {e}"))?
}

/// 6a. Lists, adds, or removes custom ACP agent definitions persisted in `shell-state.json`.
#[tauri::command]
pub async fn acp_agents_manage<R: Runtime>(
    app: AppHandle<R>,
    action: String,
    id: Option<String>,
    name: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
) -> Result<AcpAgentsManageDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let managed = runtime.manage_custom_agents(&action, id, name, command, args)?;
        refresh_shared_agents(&app_for_work);
        Ok::<_, String>(managed)
    })
    .await
    .map_err(|e| format!("ACP agents manage task failed: {e}"))?
}

/// 6b. Sets an ACP session config option (model, mode, effort, boolean flag) and returns the
/// updated session info snapshot.
#[tauri::command]
pub async fn acp_session_set_option<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    option_id: String,
    value: String,
) -> Result<AcpSessionOptionResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let session_info = runtime.session_set_option_sync(&session_id, option_id, value)?;
        Ok::<_, String>(AcpSessionOptionResultDto {
            ok: true,
            session_info,
        })
    })
    .await
    .map_err(|e| format!("ACP set option task failed: {e}"))?
}

/// 6c. Queues or steers a prompt in an active ACP coding session.
#[tauri::command]
pub async fn acp_session_queue<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    prompt: String,
    steer: Option<bool>,
) -> Result<AcpQueueResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        runtime.session_queue_sync(&session_id, prompt, steer.unwrap_or(false))
    })
    .await
    .map_err(|e| format!("ACP queue task failed: {e}"))?
}

/// 6e. Waits until it is known what became of a message sent to an agent of a paired computer
/// (`deliveryId` of `acp_thread_send` and `acp_thread_delegate`): the computer has it, or it is
/// given back, and the window puts it into its field again.
#[tauri::command]
pub async fn acp_message_delivery<R: Runtime>(
    app: AppHandle<R>,
    delivery_id: String,
) -> Result<AcpDeliveryDto, String> {
    let runtime = app.state::<AcpAgentsRuntime>();
    Ok(runtime.deliveries.outcome(&delivery_id).await)
}

/// 6f. The window takes a message that was given back into its field: it leaves its thread. False:
/// the thread keeps it (the window came too late, or the thread's notebook is not open).
#[tauri::command]
pub async fn acp_message_take_back<R: Runtime>(
    app: AppHandle<R>,
    delivery_id: String,
) -> Result<bool, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let Some(offer) = runtime.deliveries.take_back(&delivery_id) else {
            return false;
        };
        let is_taken = crate::remote_threads::take_message_out(&app_for_work, &offer);
        if is_taken {
            runtime.forget_message(&offer.session_id, &offer.message_id);
        } else {
            crate::remote_threads::tell_why_unsent(&app_for_work, &offer);
        }
        is_taken
    })
    .await
    .map_err(|e| format!("Taking the message back failed: {e}"))
}

/// 6d. Resumes a held prompt queue for an active ACP coding session.
#[tauri::command]
pub async fn acp_session_resume_queue<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<AcpQueueResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let ok = crate::remote_threads::resume_acp_queue(&app_for_work, &session_id)?;
        let snapshot = runtime.session_poll_by_id(&session_id);
        let (queued_prompts, queue_held, status) = snapshot
            .map(|s| (s.queued_prompts, s.queue_held, s.status))
            .unwrap_or_else(|| (Vec::new(), false, "stopped".to_owned()));
        Ok::<_, String>(AcpQueueResultDto {
            ok,
            queued_prompts,
            queue_held,
            status,
        })
    })
    .await
    .map_err(|e| format!("ACP resume queue task failed: {e}"))?
}

/// 7. Scans local Claude Code and Codex session logs via `brulion-agentusage` and returns token
/// totals, per-model breakdown, and API-equivalent USD cost.
#[tauri::command]
pub async fn agent_usage_summary<R: Runtime>(
    app: AppHandle<R>,
    days: Option<u32>,
) -> Result<AgentUsageSummaryDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let cache_dir = runtime
            .cache_dir
            .as_deref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let home = current_home_dir();
        let env_map = current_env_map();
        let tz = TimeZone::system();
        let now_ms = current_utc_ms();
        Ok::<_, String>(scan_usage_for_home(
            &home,
            &env_map,
            &cache_dir,
            days.unwrap_or(DEFAULT_USAGE_DAYS),
            now_ms,
            tz,
        ))
    })
    .await
    .map_err(|e| format!("Agent usage scan task failed: {e}"))?
}

/// 8. Inspects local Claude Code and Codex sign-in files and fetches subscription rate-limit
/// quota windows via `brulion-agentlimits` (gracefully returning empty windows when signed out).
#[tauri::command]
pub async fn agent_limits_status() -> Result<AgentLimitsStatusDto, String> {
    let home = current_home_dir();
    let env_map = current_env_map();
    let now_ms = current_utc_ms();
    Ok(inspect_limits_live_for_home(&home, &env_map, now_ms).await)
}

/// 9. Creates an owner-only (`0o600` on Unix) ephemeral Secret Drop file backed by
/// `brulion_secretdrop::SecretDrop` with bounded lifetime (`<= MAX_LIFETIME_MS`), deleted when
/// that is up by a thread of its own and at the latest when the app ends. Never returns or
/// persists the secret value.
#[tauri::command]
pub async fn secret_drop_create<R: Runtime>(
    app: AppHandle<R>,
    owner: String,
    label: String,
    secret_value: String,
    lifetime_seconds: Option<u64>,
) -> Result<SecretDropInfoDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        runtime
            .secret_drops
            .create(&owner, &label, &secret_value, lifetime_seconds)
    })
    .await
    .map_err(|e| format!("Secret drop create task failed: {e}"))?
}

/// 10. Sweeps expired ephemeral secret drops via `SecretDrop::tick`, lists active drops
/// (metadata only), or discards drops for `owner` or all active drops immediately.
#[tauri::command]
pub async fn secret_drop_list_or_discard<R: Runtime>(
    app: AppHandle<R>,
    action: String,
    owner: Option<String>,
) -> Result<SecretDropListDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let mut drops = runtime.secret_drops.lock();
        let mono_now = drops.mono_now_ms();
        match action.trim() {
            "list" => Ok(drops.list_at(owner.as_deref(), mono_now)),
            "discard" => {
                let target = owner
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "Owner is required for secret_drop discard".to_owned())?;
                Ok(drops.discard_owner_at(target, mono_now))
            }
            "discardAll" => Ok(drops.discard_all_at(mono_now)),
            other => Err(format!(
                "Unsupported secret_drop action '{other}' (expected list, discard, or discardAll)"
            )),
        }
    })
    .await
    .map_err(|e| format!("Secret drop management task failed: {e}"))?
}

#[allow(clippy::too_many_arguments)]
pub(super) fn execute_acp_devices_manage<F>(
    runtime: &AcpAgentsRuntime,
    vault_root: Option<&str>,
    action: &str,
    offer_or_url: Option<&str>,
    device_id: Option<&str>,
    name: Option<&str>,
    env_disabled: bool,
    probe_ts: F,
) -> Result<AcpDevicesManageDto, String>
where
    F: FnOnce() -> (Option<TailscaleStatus>, TailscaleStatusDto),
{
    let notebook_offers = read_notebook_host_offers(vault_root);
    let mut persisted = runtime.load_persisted_state();
    let has_share_activity = runtime.has_share_activity();
    let action_str = action.trim();

    match action_str {
        "status" => {
            let probe_ctx = TailscaleProbeContext {
                env_disabled,
                has_paired_devices: !persisted.acp_devices.is_empty(),
                has_notebook_offers: !notebook_offers.is_empty(),
                has_share_activity,
                session_opted_in: runtime.is_tailscale_probe_opted_in(),
                explicit_request: false,
            };
            let (_ts_raw, ts_dto) = probe_tailscale_status_with(probe_ctx, probe_ts);
            let devices_out = persisted
                .acp_devices
                .iter()
                .map(AcpPairedDeviceDto::from)
                .collect();
            Ok(AcpDevicesManageDto {
                ok: true,
                action: "status".to_owned(),
                tailscale: ts_dto,
                devices: devices_out,
                notebook_offers,
                inspected_offer: None,
                message: None,
            })
        }
        "inspectOffer" => {
            if !env_disabled {
                runtime.set_tailscale_probe_opted_in(true);
            }
            let probe_ctx = TailscaleProbeContext {
                env_disabled,
                has_paired_devices: !persisted.acp_devices.is_empty(),
                has_notebook_offers: !notebook_offers.is_empty(),
                has_share_activity,
                session_opted_in: runtime.is_tailscale_probe_opted_in(),
                explicit_request: true,
            };
            let (ts_raw, ts_dto) = probe_tailscale_status_with(probe_ctx, probe_ts);
            let raw = offer_or_url.unwrap_or_default();
            let parsed = inspect_offer_input(raw, name, ts_raw.as_ref());
            let ok = parsed.dto.valid;
            let msg = parsed.dto.error.clone();
            let devices_out = persisted
                .acp_devices
                .iter()
                .map(AcpPairedDeviceDto::from)
                .collect();
            Ok(AcpDevicesManageDto {
                ok,
                action: "inspectOffer".to_owned(),
                tailscale: ts_dto,
                devices: devices_out,
                notebook_offers,
                inspected_offer: Some(parsed.dto),
                message: msg,
            })
        }
        "pair" => {
            if !env_disabled {
                runtime.set_tailscale_probe_opted_in(true);
            }
            let probe_ctx = TailscaleProbeContext {
                env_disabled,
                has_paired_devices: !persisted.acp_devices.is_empty(),
                has_notebook_offers: !notebook_offers.is_empty(),
                has_share_activity,
                session_opted_in: runtime.is_tailscale_probe_opted_in(),
                explicit_request: true,
            };
            let (ts_raw, ts_dto) = probe_tailscale_status_with(probe_ctx, probe_ts);
            let raw = offer_or_url.unwrap_or_default();
            let parsed = inspect_offer_input(raw, name, ts_raw.as_ref());
            if !parsed.dto.valid {
                return Err(parsed
                    .dto
                    .error
                    .unwrap_or_else(|| "Invalid remote ACP offer or URL".to_owned()));
            }
            let paired_at = format_utc_iso(current_utc_ms()).unwrap_or_else(|| "now".to_owned());
            let new_id = device_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| next_id("dev"));

            let existing_idx = persisted
                .acp_devices
                .iter()
                .position(|d| hostoffer::same_host(&d.url, &parsed.dto.url) || d.id == new_id);

            let local_dev_name = env::var("HOSTNAME")
                .or_else(|_| env::var("COMPUTERNAME"))
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Brulion Desktop".to_owned());

            let (effective_token, remote_device_id) = if !parsed.token.is_empty() {
                (parsed.token, None)
            } else if parsed.pairing_code.is_empty()
                && existing_idx.is_some_and(|idx| !persisted.acp_devices[idx].token.is_empty())
            {
                let idx = existing_idx.expect("checked");
                (persisted.acp_devices[idx].token.clone(), None)
            } else {
                let exchanged = exchange_remote_pairing_code(
                    &parsed.dto.url,
                    &parsed.pairing_code,
                    &local_dev_name,
                )?;
                (exchanged.token, exchanged.device_id)
            };

            let entry_id = device_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or(remote_device_id)
                .or_else(|| existing_idx.map(|idx| persisted.acp_devices[idx].id.clone()))
                .unwrap_or(new_id);

            let mut entry = PersistedAcpDevice {
                id: entry_id,
                name: parsed.dto.display_name.clone(),
                host: parsed.dto.host.clone(),
                url: parsed.dto.url.clone(),
                token: effective_token,
                tailnet_trusted: parsed.dto.trusted,
                trust_reason: parsed.dto.trust_reason.clone(),
                device_kind: devices::device_kind_name(devices::DeviceKind::Computer).to_owned(),
                agents: parsed.dto.agents.clone(),
                paired_at,
            };
            entry.normalize();

            if let Some(idx) = existing_idx {
                persisted.acp_devices[idx] = entry;
            } else {
                persisted.acp_devices.push(entry);
            }
            runtime.save_persisted_state(&persisted)?;

            let message = if parsed.pairing_code.is_empty() {
                format!("Paired remote ACP host '{}'", parsed.dto.display_name)
            } else {
                format!(
                    "Paired remote ACP host '{}' with pairing code",
                    parsed.dto.display_name
                )
            };
            let devices_out = persisted
                .acp_devices
                .iter()
                .map(AcpPairedDeviceDto::from)
                .collect();
            Ok(AcpDevicesManageDto {
                ok: true,
                action: "pair".to_owned(),
                tailscale: ts_dto,
                devices: devices_out,
                notebook_offers,
                inspected_offer: Some(parsed.dto),
                message: Some(message),
            })
        }
        "remove" => {
            let target_id = device_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "deviceId is required for action 'remove'".to_owned())?;
            let before = persisted.acp_devices.len();
            persisted.acp_devices.retain(|d| d.id != target_id);
            let removed = persisted.acp_devices.len() < before;
            if removed {
                runtime.save_persisted_state(&persisted)?;
                crate::remote_threads::purge_remote_threads_cache_for_device(
                    runtime.remote_threads_cache_path().as_deref(),
                    target_id,
                );
            }
            if persisted.acp_devices.is_empty() && notebook_offers.is_empty() && !has_share_activity
            {
                runtime.set_tailscale_probe_opted_in(false);
            }
            let probe_ctx = TailscaleProbeContext {
                env_disabled,
                has_paired_devices: !persisted.acp_devices.is_empty(),
                has_notebook_offers: !notebook_offers.is_empty(),
                has_share_activity,
                session_opted_in: runtime.is_tailscale_probe_opted_in(),
                explicit_request: false,
            };
            let (_ts_raw, ts_dto) = probe_tailscale_status_with(probe_ctx, probe_ts);
            let devices_out = persisted
                .acp_devices
                .iter()
                .map(AcpPairedDeviceDto::from)
                .collect();
            Ok(AcpDevicesManageDto {
                ok: removed,
                action: "remove".to_owned(),
                tailscale: ts_dto,
                devices: devices_out,
                notebook_offers,
                inspected_offer: None,
                message: Some(if removed {
                    format!("Removed remote device '{target_id}'")
                } else {
                    format!("Remote device '{target_id}' was not found")
                }),
            })
        }
        other => Err(format!(
            "Unsupported acp_devices_manage action '{other}' (expected status, pair, remove, or inspectOffer)"
        )),
    }
}

/// 11. Inspects local Tailscale status (`brulion-tailscale`), parses & evaluates trust plans for
/// remote Brulion ACP host offers (`brulion-acp::{devices, hostoffer}`), and persists or removes
/// paired remote devices in `shell-state.json` (`0o600` on Unix).
#[tauri::command]
pub async fn acp_devices_manage<R: Runtime>(
    app: AppHandle<R>,
    action: String,
    offer_or_url: Option<String>,
    device_id: Option<String>,
    name: Option<String>,
) -> Result<AcpDevicesManageDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_for_work.state::<AcpAgentsRuntime>();
        let vault_root = read_active_vault_path(&app_for_work);
        execute_acp_devices_manage(
            &runtime,
            vault_root.as_deref(),
            &action,
            offer_or_url.as_deref(),
            device_id.as_deref(),
            name.as_deref(),
            is_host_tailscale_probe_disabled(),
            probe_tailscale_status,
        )
    })
    .await
    .map_err(|e| format!("ACP devices management task failed: {e}"))?
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RemotePairResponse {
    pub(super) token: String,
    pub(super) device_id: Option<String>,
}

/// Exchanges a pairing code (or trusted tailnet peer identity) against `POST /acp/v1/pair` and
/// returns the issued bearer token. Disables cross-host redirects to avoid leaking credentials.
pub(super) fn exchange_remote_pairing_code(
    base_url_str: &str,
    pairing_code: &str,
    device_name: &str,
) -> Result<RemotePairResponse, String> {
    let base = remote::normalize_remote_base(base_url_str);
    if !base.is_valid() {
        return Err(format!("Invalid remote ACP host URL: {base_url_str}"));
    }
    let pair_url = remote::remote_url(&base, "pair").to_encoded();
    let normalized_code = remote::normalize_pairing_code(pairing_code);
    let body = serde_json::json!({
        "code": normalized_code,
        "device": device_name.trim(),
    });
    let client = build_no_redirect_http_client(10, 15)?;
    tauri::async_runtime::block_on(async move {
        let resp = client
            .post(&pair_url)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| format!("Cannot reach remote ACP host for pairing ({pair_url}): {e}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let api_msg = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| {
                    v.get("error")
                        .and_then(|e| e.get("message"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| truncate_str(text.trim(), 200));
            return Err(format!(
                "Remote ACP pairing failed (HTTP {}): {api_msg}",
                status.as_u16()
            ));
        }
        let val: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| format!("Invalid JSON response from remote ACP pairing: {e}"))?;
        let token = val
            .get("token")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_owned();
        if token.is_empty() {
            return Err("Remote ACP host did not return a pairing bearer token".to_owned());
        }
        let device_id = val
            .get("device")
            .and_then(|d| d.get("id"))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        Ok(RemotePairResponse { token, device_id })
    })
}
