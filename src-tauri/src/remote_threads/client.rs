//! Client-side remote thread and project Tauri commands (`acp_remote_*`).

use std::path::Path;

use brulion_acp::appchats::{
    is_chat_picture_path, is_message_id, is_remote_chat_path, pictures_json, remote_picture_mime,
    remote_pictures_from_json,
};
use brulion_qt::{base64, percent_encoded};
use brulion_qtjson::{Value as QtValue, parse as parse_qt_json};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};

use super::cache::*;
use super::client_http::*;
use super::dto::*;
use super::paths::*;
use super::{
    BAD_PICTURES, DEFAULT_ACTION_TIMEOUT_SECS, MAX_LONG_POLL_SECS, PICTURES_ACTION_TIMEOUT_SECS,
};
use crate::acp_agents::{AcpAgentsRuntime, build_no_redirect_http_client};
use crate::send_failure::{Asked, SendFailure, host_words, no_target_text};

// ---------------------------------------------------------------------------
// Public Tauri Commands (Phone / Client Side)
// ---------------------------------------------------------------------------

/// Queries every paired remote computer in parallel for its online status, live & recent threads,
/// available partners, and Code mode projects. Hydrates offline/unreachable hosts (and hosts whose
/// desktop app is closed) from the persistent device-local cache so threads stay browsable offline.
#[tauri::command]
pub async fn acp_remote_overview<R: Runtime>(
    app: AppHandle<R>,
    watch_device_id: Option<String>,
    watch_path: Option<String>,
) -> Result<RemoteOverviewDto, String> {
    let (devices, own_host, cache_path) = {
        let acp = app.state::<AcpAgentsRuntime>();
        (
            acp.paired_devices_raw(),
            acp.own_share_host()
                .map(|(url, token)| own_host_device(url, token)),
            acp.remote_threads_cache_path(),
        )
    };
    let mut paired_host_ids: Vec<String> = devices.iter().map(|d| d.id.clone()).collect();
    if own_host.is_some() {
        paired_host_ids.push(OWN_HOST_ID.to_owned());
    }
    let watch = RemoteWatch::new(watch_device_id.as_deref(), watch_path.as_deref());
    let mut handles = Vec::with_capacity(devices.len() + 1);
    for dev in devices {
        handles.push(tauri::async_runtime::spawn(fetch_host_with_published(
            dev,
            watch.clone(),
        )));
    }
    // What publishes through this app's own `acp serve` (a phone paired with this computer).
    if let Some(own) = own_host {
        handles.push(tauri::async_runtime::spawn(async move {
            let followed = watch.as_ref().and_then(|w| w.published_on(&own.id));
            fetch_published_devices(&own, followed).await
        }));
    }
    let mut out = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Ok(items) = handle.await {
            out.extend(items);
        }
    }
    cache_apply_overview(cache_path.as_deref(), &mut out, &paired_host_ids);
    Ok(RemoteOverviewDto { devices: out })
}

/// Reads a remote thread's live status/detail (optionally long-polling for `since`/`wait_secs`)
/// and optionally fetches its full conversation transcript (`GET /acp/v1/chats/page`).
/// Falls back to the persistent device-local offline cache when the remote host is unreachable.
#[tauri::command]
pub async fn acp_remote_thread_read<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    since: Option<i64>,
    wait_secs: Option<u32>,
    include_page: Option<bool>,
) -> Result<RemoteThreadSnapshotDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let cache_path = app_remote_threads_cache_path(&app);
    match read_remote_thread(&target, trimmed_path, since, wait_secs, include_page).await {
        Ok(mut snap) => {
            if snap.page_loaded {
                cache_record_transcript(cache_path.as_deref(), &mut snap);
            } else if include_page.unwrap_or(true)
                && let Some(cached) =
                    cache_load_transcript(cache_path.as_deref(), &snap.device_id, trimmed_path)
            {
                snap.messages = cached.messages;
                snap.page_loaded = true;
                snap.cached = true;
                snap.last_synced_at = cached.last_synced_at;
            }
            Ok(snap)
        }
        Err(err) => {
            if let Some(cached) =
                cache_load_transcript(cache_path.as_deref(), &target.device_id(), trimmed_path)
            {
                Ok(cached)
            } else {
                Err(err)
            }
        }
    }
}

/// What `acp_remote_thread_read` answers, for a host's own thread or for one of a device that
/// publishes through it (both fetch transcripts over Tailscale/ACP `GET /acp/v1/chats/page`).
pub(super) async fn read_remote_thread(
    target: &RemoteTarget,
    trimmed_path: &str,
    since: Option<i64>,
    wait_secs: Option<u32>,
    include_page: Option<bool>,
) -> Result<RemoteThreadSnapshotDto, String> {
    let dev = &target.host;
    let wait = wait_secs.unwrap_or(0).min(MAX_LONG_POLL_SECS);
    let since_val = since.unwrap_or(-1);
    let total_timeout = u64::from(wait) + 10;
    let client = build_no_redirect_http_client(5, total_timeout)?;

    let chats_ep = target.chats_endpoint(format!(
        "chats?since={since_val}&wait={wait}&path={}",
        percent_encoded(trimmed_path)
    ));
    let chats_url = endpoint_url(&dev.url, &chats_ep);
    let (status, body) = http_get_bounded(&client, &chats_url, &dev.token, total_timeout).await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &body);
        return Err(msg);
    }
    let rc = parse_remote_chats_bytes(&body)?;
    let chat = rc
        .chats
        .into_iter()
        .find(|c| c.path.eq_ignore_ascii_case(trimmed_path))
        .map(RemoteThreadSummaryDto::from);
    let detail = rc.detail.map(RemoteThreadDetailDto::from);

    let mut messages = Vec::new();
    let mut page_loaded = false;
    if include_page.unwrap_or(true) {
        let page_ep =
            target.chats_endpoint(format!("chats/page?path={}", percent_encoded(trimmed_path)));
        let page_url = endpoint_url(&dev.url, &page_ep);
        if let Ok((200, page_body)) =
            http_get_bounded(&client, &page_url, &dev.token, DEFAULT_ACTION_TIMEOUT_SECS).await
            && let Ok(parsed) = serde_json::from_slice::<Value>(&page_body)
            && let Some(text) = parsed.get("text").and_then(Value::as_str)
        {
            messages = parse_markdown_messages(text);
            page_loaded = true;
        }
    }

    Ok(RemoteThreadSnapshotDto {
        device_id: target.device_id(),
        path: trimmed_path.to_owned(),
        revision: rc.revision,
        chat,
        detail,
        messages,
        page_loaded,
        error: None,
        cached: false,
        last_synced_at: None,
    })
}

/// A message, or a new thread's first one, as the window gives it.
pub(super) struct RemoteMessage<'a> {
    pub(super) text: &'a str,
    /// The window's own id for it: the same one when it is sent again.
    pub(super) id: Option<&'a str>,
}

impl RemoteMessage<'_> {
    fn name_in(&self, body: &mut serde_json::Map<String, Value>) -> Result<(), SendFailure> {
        match self.id {
            None => Ok(()),
            Some(id) if is_message_id(id) => {
                body.insert("id".to_owned(), Value::String(id.to_owned()));
                Ok(())
            }
            Some(_) => Err(SendFailure::Invalid("Invalid message id".to_owned())),
        }
    }
}

/// `chats/send`'s body for a remote thread: `Err` for a message of neither text nor pictures,
/// for pictures the host would refuse (said as it says it: [`BAD_PICTURES`]) and for pictures to
/// a device that publishes through a host (its inbox takes none).
pub(super) fn remote_send_body(
    target: &RemoteTarget,
    path: &str,
    message: &RemoteMessage<'_>,
    mode: Option<&str>,
    pictures: &[RemotePictureInput],
) -> Result<serde_json::Map<String, Value>, SendFailure> {
    let refused = |why: &str| SendFailure::Pictures(format!("{BAD_PICTURES}: {why}"));
    if message.text.trim().is_empty() && pictures.is_empty() {
        return Err(SendFailure::Invalid(
            "Message text cannot be empty".to_owned(),
        ));
    }
    let mut body = serde_json::Map::new();
    body.insert("path".to_owned(), Value::String(path.to_owned()));
    body.insert("text".to_owned(), Value::String(message.text.to_owned()));
    message.name_in(&mut body)?;
    if let Some(m) = mode
        .map(str::trim)
        .filter(|m| matches!(*m, "queue" | "steer"))
    {
        body.insert("mode".to_owned(), Value::String(m.to_owned()));
    }
    if !pictures.is_empty() {
        if target.relay.is_some() {
            return Err(refused(
                "A device that publishes its conversations takes no pictures",
            ));
        }
        let list = serde_json::to_vec(pictures).map_err(|e| refused(&e.to_string()))?;
        let checked = parse_qt_json(&list)
            .map_err(|_| "pictures is a list".to_owned())
            .and_then(|value| remote_pictures_from_json(&value))
            .map_err(|why| refused(&why))?;
        let sent = QtValue::Array(pictures_json(&checked));
        body.insert("pictures".to_owned(), qt_to_serde(&sent));
    }
    target.name_in(&mut body);
    Ok(body)
}

/// POSTs `body` to `endpoint` of the target's host and gives what it answered. `asked` and `text`
/// (the message, which no error repeats) are for the words of a failure.
pub(super) async fn ask_remote_host(
    target: &RemoteTarget,
    endpoint: &str,
    asked: Asked,
    text: &str,
    body: serde_json::Map<String, Value>,
    timeout_secs: u64,
) -> Result<Vec<u8>, SendFailure> {
    let dev = &target.host;
    let client = build_no_redirect_http_client(5, timeout_secs).map_err(SendFailure::Invalid)?;
    let url = endpoint_url(&dev.url, endpoint);
    let refused = |status: u16, code: String, words: &str| SendFailure::Refused {
        asked,
        status,
        code,
        words: host_words(status, words, &[&dev.token, &dev.url, text]),
    };
    match post_json(
        &client,
        &url,
        &dev.token,
        &Value::Object(body),
        timeout_secs,
    )
    .await
    {
        Ok((200 | 201, answer)) => Ok(answer),
        Ok((status, answer)) => {
            let (code, words) = extract_api_error_message(status, &answer);
            Err(refused(status, code, &words))
        }
        Err(PostFailure::NotReached(_)) => Err(SendFailure::NotReached),
        Err(PostFailure::Lost(_)) => Err(SendFailure::Lost),
        Err(PostFailure::BadAnswer(_)) => Err(SendFailure::Unreadable),
    }
}

/// `acp_remote_thread_send` for a target: the message, with its pictures, to its host.
pub(super) async fn send_remote_message(
    target: &RemoteTarget,
    path: &str,
    message: RemoteMessage<'_>,
    mode: Option<&str>,
    pictures: &[RemotePictureInput],
) -> Result<RemoteActionResultDto, SendFailure> {
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err(SendFailure::Invalid(
            "Invalid remote thread path".to_owned(),
        ));
    }
    let body = remote_send_body(target, trimmed_path, &message, mode, pictures)?;
    let timeout = if pictures.is_empty() {
        DEFAULT_ACTION_TIMEOUT_SECS
    } else {
        PICTURES_ACTION_TIMEOUT_SECS
    };
    ask_remote_host(
        target,
        "chats/send",
        Asked::Message,
        message.text,
        body,
        timeout,
    )
    .await
    .map_err(|failure| match failure {
        // (413: more than the host reads of a message at all — its pictures.)
        SendFailure::Refused {
            status,
            code,
            words,
            ..
        } if code == BAD_PICTURES || (status == 413 && !pictures.is_empty()) => {
            SendFailure::Pictures(format!("{BAD_PICTURES}: {words}"))
        }
        other => other,
    })?;
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: None,
        message: None,
    })
}

/// The words for a message or a new thread `target` did not take ([`SendFailure::text`]): its
/// computer by the name it was paired under, a device that publishes through one by the name the
/// last overview gave it.
pub(super) fn send_failure_text<R: Runtime>(
    app: &AppHandle<R>,
    target: &RemoteTarget,
    failure: &SendFailure,
) -> String {
    let host = target.host.name.trim();
    let device = target.relay.as_deref().map(|id| {
        app_remote_threads_cache_path(app)
            .and_then(|path| cache_device_name(&path, &target.device_id()))
            .unwrap_or_else(|| id.to_owned())
    });
    let device = device.as_deref().unwrap_or(host);
    failure.text(if host.is_empty() { device } else { host }, device)
}

/// Sends, queues, or steers a message in a remote thread (`POST /acp/v1/chats/send`), with the
/// pictures attached to it (`pictures`: `[{name, data}]`, base64 — PNG, JPEG, WebP or GIF within
/// the host's limits; refused ones fail with an error that starts with `bad_pictures:`). Any
/// other error is for the user, in their language. `id`: the message's own; sent again under the
/// same one it arrives once.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn acp_remote_thread_send<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    text: String,
    mode: Option<String>,
    pictures: Option<Vec<RemotePictureInput>>,
    id: Option<String>,
) -> Result<RemoteActionResultDto, String> {
    let target = find_send_target(&app, &device_id)?;
    send_remote_message(
        &target,
        &path,
        RemoteMessage {
            text: &text,
            id: id.as_deref(),
        },
        mode.as_deref(),
        pictures.as_deref().unwrap_or_default(),
    )
    .await
    .map_err(|failure| send_failure_text(&app, &target, &failure))
}

/// [`find_remote_target`] for a message: `Err` in the user's language.
pub(super) fn find_send_target<R: Runtime>(
    app: &AppHandle<R>,
    device_id: &str,
) -> Result<RemoteTarget, String> {
    find_remote_target(app, device_id).map_err(|_| {
        let own = split_remote_device_id(device_id).is_ok_and(|(host, _)| host == OWN_HOST_ID);
        no_target_text(own)
    })
}

/// `acp_remote_thread_picture` for a target: `GET chats/picture?name=` of its host, taken only
/// when its bytes are a picture's.
pub(super) async fn fetch_remote_picture(
    target: &RemoteTarget,
    picture_path: &str,
) -> Result<RemotePictureDto, String> {
    let name = picture_path.trim();
    if !is_chat_picture_path(name) {
        return Err("No picture of a conversation".to_owned());
    }
    if target.relay.is_some() {
        return Err("A device's pictures come with the notebook's sync".to_owned());
    }
    let dev = &target.host;
    let client = build_no_redirect_http_client(5, PICTURES_ACTION_TIMEOUT_SECS)?;
    let endpoint = format!("chats/picture?name={}", percent_encoded(name));
    let url = endpoint_url(&dev.url, &endpoint);
    let (status, body) =
        http_get_bounded(&client, &url, &dev.token, PICTURES_ACTION_TIMEOUT_SECS).await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &body);
        return Err(msg);
    }
    let Some(mime_type) = remote_picture_mime(&body) else {
        return Err("The host's answer is no picture".to_owned());
    };
    Ok(RemotePictureDto {
        path: name.to_owned(),
        mime_type: mime_type.to_owned(),
        data: base64::encode(&body),
    })
}

/// Reads a picture sent with a message of a remote thread (`GET /acp/v1/chats/picture`): its
/// bytes in base64 and their type, for the transcript to show.
#[tauri::command]
pub async fn acp_remote_thread_picture<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    picture_path: String,
) -> Result<RemotePictureDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    fetch_remote_picture(&target, &picture_path).await
}

/// A new thread asked of another computer.
pub(super) struct RemoteStart<'a> {
    pub(super) message: RemoteMessage<'a>,
    pub(super) project: Option<&'a str>,
    pub(super) partner: Option<&'a str>,
    pub(super) worktree: Option<&'a str>,
    /// The thread's branch, or the one a new worktree starts from.
    pub(super) branch: Option<&'a str>,
    pub(super) create_worktree: bool,
}

/// `acp_remote_thread_start` for a target. The worktree is asked for under the message's id too:
/// a start sent again works in the one made for the first.
pub(super) async fn start_remote_thread(
    target: &RemoteTarget,
    start: RemoteStart<'_>,
) -> Result<RemoteStartResultDto, SendFailure> {
    const TIMEOUT_SECS: u64 = 60;
    let text = start.message.text;
    if text.trim().is_empty() {
        return Err(SendFailure::Invalid(
            "First message text cannot be empty".to_owned(),
        ));
    }
    let given = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let project = given(start.project);
    let mut worktree = given(start.worktree);
    let mut branch = given(start.branch);

    if start.create_worktree
        && let Some(project) = &project
    {
        let mut body = serde_json::Map::new();
        body.insert(
            "title".to_owned(),
            Value::String(first_line_trimmed(text, 120)),
        );
        start.message.name_in(&mut body)?;
        if let Some(base) = &branch {
            body.insert("base".to_owned(), Value::String(base.clone()));
        }
        let endpoint = format!("projects/{project}/worktrees");
        let answer =
            ask_remote_host(target, &endpoint, Asked::Worktree, text, body, TIMEOUT_SECS).await?;
        let made: Value = serde_json::from_slice(&answer).map_err(|_| SendFailure::Unreadable)?;
        // (Without its folder the thread would work in the project's own.)
        let Some(folder) = made.get("folder").and_then(Value::as_str) else {
            return Err(SendFailure::Unreadable);
        };
        worktree = Some(folder.to_owned());
        if let Some(made_on) = made.get("branch").and_then(Value::as_str) {
            branch = Some(made_on.to_owned());
        }
    }

    let mut body = serde_json::Map::new();
    body.insert("text".to_owned(), Value::String(text.to_owned()));
    start.message.name_in(&mut body)?;
    for (key, value) in [
        ("project", &project),
        ("partner", &given(start.partner)),
        ("worktree", &worktree),
        ("branch", &branch),
    ] {
        if let Some(value) = value {
            body.insert(key.to_owned(), Value::String(value.clone()));
        }
    }
    target.name_in(&mut body);
    let answer = ask_remote_host(
        target,
        "chats/start",
        Asked::Thread,
        text,
        body,
        TIMEOUT_SECS,
    )
    .await?;
    let path = serde_json::from_slice::<Value>(&answer)
        .ok()
        .and_then(|v| v.get("path").and_then(Value::as_str).map(str::to_owned))
        .filter(|path| is_remote_chat_path(path))
        .ok_or(SendFailure::Unreadable)?;
    Ok(RemoteStartResultDto {
        ok: true,
        path,
        worktree,
        branch,
        message: None,
    })
}

/// Starts a new thread on a paired remote computer (`POST /acp/v1/chats/start`), optionally
/// creating a fresh git worktree first (`POST /acp/v1/projects/<id>/worktrees`). `id` and the
/// errors: as [`acp_remote_thread_send`]'s.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn acp_remote_thread_start<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    text: String,
    project: Option<String>,
    partner: Option<String>,
    worktree: Option<String>,
    branch: Option<String>,
    create_worktree: Option<bool>,
    id: Option<String>,
) -> Result<RemoteStartResultDto, String> {
    let target = find_send_target(&app, &device_id)?;
    let start = RemoteStart {
        message: RemoteMessage {
            text: &text,
            id: id.as_deref(),
        },
        project: project.as_deref(),
        partner: partner.as_deref(),
        worktree: worktree.as_deref(),
        branch: branch.as_deref(),
        create_worktree: create_worktree.unwrap_or(false),
    };
    start_remote_thread(&target, start)
        .await
        .map_err(|failure| send_failure_text(&app, &target, &failure))
}

/// Stops a running turn on a paired remote computer (`POST /acp/v1/chats/stop`).
#[tauri::command]
pub async fn acp_remote_thread_stop<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
) -> Result<RemoteActionResultDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let dev = &target.host;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/stop");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &target.named(json!({ "path": trimmed_path })),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    let stopped = serde_json::from_slice::<Value>(&resp_body)
        .ok()
        .and_then(|v| v.get("stopped").and_then(Value::as_bool));
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: stopped,
        message: None,
    })
}

/// Answers a pending approval or question on a remote thread (`POST /acp/v1/chats/answer`).
#[tauri::command]
pub async fn acp_remote_thread_answer<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    option: String,
) -> Result<RemoteActionResultDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let dev = &target.host;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let trimmed_opt = option.trim();
    if trimmed_opt.is_empty() {
        return Err("Option is required".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/answer");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &target.named(json!({ "path": trimmed_path, "option": trimmed_opt })),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: Some(true),
        message: None,
    })
}

/// Sets a live agent option (model, mode, reasoning effort, …) on a remote thread
/// (`POST /acp/v1/chats/option`).
#[tauri::command]
pub async fn acp_remote_thread_option<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    option: String,
    value: String,
) -> Result<RemoteActionResultDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let dev = &target.host;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/option");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &target.named(json!({ "path": trimmed_path, "option": option.trim(), "value": value })),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: None,
        message: None,
    })
}

/// Resumes held queued messages on a remote thread (`POST /acp/v1/chats/resume`).
#[tauri::command]
pub async fn acp_remote_thread_resume<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
) -> Result<RemoteActionResultDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let dev = &target.host;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/resume");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &target.named(json!({ "path": trimmed_path })),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    let resumed = serde_json::from_slice::<Value>(&resp_body)
        .ok()
        .and_then(|v| v.get("resumed").and_then(Value::as_bool));
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: resumed,
        message: None,
    })
}

pub(super) async fn delete_remote_thread(
    target: &RemoteTarget,
    path: &str,
    cache_path: Option<&Path>,
) -> Result<RemoteActionResultDto, String> {
    let dev = &target.host;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/delete");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &target.named(json!({ "path": trimmed_path })),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    let deleted = serde_json::from_slice::<Value>(&resp_body)
        .ok()
        .and_then(|v| v.get("deleted").and_then(Value::as_bool))
        .unwrap_or(true);
    cache_remove_thread(cache_path, &target.device_id(), trimmed_path);
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: Some(deleted),
        message: None,
    })
}

/// Deletes a conversation on a paired remote computer or published device
/// (`POST /acp/v1/chats/delete`) and removes it from the device-local offline cache.
#[tauri::command]
pub async fn acp_remote_thread_delete<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
) -> Result<RemoteActionResultDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let cache_path = app_remote_threads_cache_path(&app);
    delete_remote_thread(&target, &path, cache_path.as_deref()).await
}

pub(super) async fn rename_remote_thread(
    target: &RemoteTarget,
    path: &str,
    title: &str,
    cache_path: Option<&Path>,
) -> Result<RemoteActionResultDto, String> {
    let dev = &target.host;
    let trimmed_path = path.trim();
    if !is_remote_chat_path(trimmed_path) {
        return Err("Invalid remote thread path".to_owned());
    }
    let trimmed_title = title.trim();
    if trimmed_title.is_empty() {
        return Err("Thread title cannot be empty".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, "chats/rename");
    let (status, resp_body) = http_post_json_bounded(
        &client,
        &url,
        &dev.token,
        &target.named(json!({ "path": trimmed_path, "title": trimmed_title })),
        DEFAULT_ACTION_TIMEOUT_SECS,
    )
    .await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &resp_body);
        return Err(msg);
    }
    let final_title = serde_json::from_slice::<Value>(&resp_body)
        .ok()
        .and_then(|v| v.get("title").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| trimmed_title.to_owned());
    cache_rename_thread(cache_path, &target.device_id(), trimmed_path, &final_title);
    Ok(RemoteActionResultDto {
        ok: true,
        path: trimmed_path.to_owned(),
        flag: None,
        message: Some(final_title),
    })
}

/// Renames a conversation on a paired remote computer or published device
/// (`POST /acp/v1/chats/rename`) and updates the device-local offline cache.
#[tauri::command]
pub async fn acp_remote_thread_rename<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    path: String,
    title: String,
) -> Result<RemoteActionResultDto, String> {
    let target = find_remote_target(&app, &device_id)?;
    let cache_path = app_remote_threads_cache_path(&app);
    rename_remote_thread(&target, &path, &title, cache_path.as_deref()).await
}

/// Lists git branches of a project on a paired remote computer (`GET /acp/v1/projects/<id>/branches`).
#[tauri::command]
pub async fn acp_remote_project_branches<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    project: String,
) -> Result<RemoteBranchesResultDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    let proj = project.trim();
    if proj.is_empty() {
        return Err("project is required".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let url = endpoint_url(&dev.url, &format!("projects/{proj}/branches"));
    let (status, body) =
        http_get_bounded(&client, &url, &dev.token, DEFAULT_ACTION_TIMEOUT_SECS).await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &body);
        return Ok(RemoteBranchesResultDto {
            ok: false,
            branches: Vec::new(),
            error: Some(msg),
        });
    }
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let branches = parsed
        .get("branches")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|b| {
                    let name = b.get("name").and_then(Value::as_str)?.trim();
                    if name.is_empty() {
                        return None;
                    }
                    Some(RemoteBranchDto {
                        name: name.to_owned(),
                        remote: b.get("remote").and_then(Value::as_bool).unwrap_or(false),
                        current: b.get("current").and_then(Value::as_bool).unwrap_or(false),
                        is_default: b.get("isDefault").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(RemoteBranchesResultDto {
        ok: true,
        branches,
        error: None,
    })
}

/// Lists uncommitted git changes of a project (or worktree) on a paired remote computer
/// (`GET /acp/v1/projects/<id>/changes`).
#[tauri::command]
pub async fn acp_remote_project_changes<R: Runtime>(
    app: AppHandle<R>,
    device_id: String,
    project: String,
    worktree: Option<String>,
) -> Result<RemoteProjectChangesDto, String> {
    let dev = find_paired_device(&app, &device_id)?;
    let proj = project.trim();
    if proj.is_empty() {
        return Err("project is required".to_owned());
    }
    let client = build_no_redirect_http_client(5, DEFAULT_ACTION_TIMEOUT_SECS)?;
    let mut ep = format!("projects/{proj}/changes");
    if let Some(wt) = worktree.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        ep.push_str("?worktree=");
        ep.push_str(&percent_encoded(wt));
    }
    let url = endpoint_url(&dev.url, &ep);
    let (status, body) =
        http_get_bounded(&client, &url, &dev.token, DEFAULT_ACTION_TIMEOUT_SECS).await?;
    if status != 200 {
        let (_code, msg) = extract_api_error_message(status, &body);
        return Ok(RemoteProjectChangesDto {
            ok: false,
            changes: Vec::new(),
            truncated: false,
            error: Some(msg),
        });
    }
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let truncated = parsed
        .get("truncated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let changes = parsed
        .get("changes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let path = c.get("path").and_then(Value::as_str)?.trim();
                    if path.is_empty() {
                        return None;
                    }
                    Some(RemoteFileChangeDto {
                        path: path.to_owned(),
                        old_path: c.get("oldPath").and_then(Value::as_str).map(str::to_owned),
                        change: c
                            .get("change")
                            .and_then(Value::as_str)
                            .unwrap_or("modified")
                            .to_owned(),
                        additions: c.get("additions").and_then(Value::as_i64).unwrap_or(0) as i32,
                        deletions: c.get("deletions").and_then(Value::as_i64).unwrap_or(0) as i32,
                        binary: c.get("binary").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(RemoteProjectChangesDto {
        ok: true,
        changes,
        truncated,
        error: None,
    })
}
