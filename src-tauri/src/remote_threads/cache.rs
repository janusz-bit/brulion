//! Persistent device-local offline cache (`remote-threads-cache.json`).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use brulion_acp::isotime::iso_ms;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use super::dto::*;
use super::paths::current_utc_ms;
use super::{
    REMOTE_CACHE_MAX_CHATS_PER_HOST, REMOTE_CACHE_MAX_HOSTS, REMOTE_CACHE_MAX_TRANSCRIPT_BYTES,
    REMOTE_CACHE_VERSION,
};
use crate::acp_agents::AcpAgentsRuntime;

// ---------------------------------------------------------------------------
// Persistent Device-Local Offline Cache (`<app_data>/remote-threads-cache.json`)
// ---------------------------------------------------------------------------

pub(super) static REMOTE_CACHE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
pub(super) static REMOTE_CACHE_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RemoteThreadsCacheFile {
    pub(super) version: u32,
    #[serde(default)]
    pub(super) hosts: BTreeMap<String, CachedRemoteHostEntry>,
}

impl Default for RemoteThreadsCacheFile {
    fn default() -> Self {
        Self {
            version: REMOTE_CACHE_VERSION,
            hosts: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CachedRemoteHostEntry {
    pub(super) device_id: String,
    pub(super) name: String,
    #[serde(default)]
    pub(super) host: String,
    #[serde(default)]
    pub(super) url: String,
    #[serde(default)]
    pub(super) features: Vec<String>,
    #[serde(default)]
    pub(super) revision: i64,
    #[serde(default)]
    pub(super) chats: Vec<RemoteThreadSummaryDto>,
    #[serde(default)]
    pub(super) agents: Vec<RemoteChatPartnerDto>,
    #[serde(default)]
    pub(super) projects: Vec<RemoteProjectDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) via_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) via_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) last_seen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) can_steer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) can_start: Option<bool>,
    pub(super) last_synced_at: String,
    #[serde(default)]
    pub(super) last_synced_ms: i64,
    #[serde(default)]
    pub(super) transcripts: BTreeMap<String, CachedRemoteTranscript>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CachedRemoteTranscript {
    pub(super) path: String,
    pub(super) revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) chat: Option<RemoteThreadSummaryDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) detail: Option<RemoteThreadDetailDto>,
    #[serde(default)]
    pub(super) messages: Vec<RemoteThreadMessageDto>,
    pub(super) last_synced_at: String,
    #[serde(default)]
    pub(super) last_synced_ms: i64,
}

pub(super) fn load_remote_cache_locked(path: &Path) -> RemoteThreadsCacheFile {
    let Ok(bytes) = fs::read(path) else {
        return RemoteThreadsCacheFile::default();
    };
    let Ok(mut parsed) = serde_json::from_slice::<RemoteThreadsCacheFile>(&bytes) else {
        return RemoteThreadsCacheFile::default();
    };
    if parsed.version != REMOTE_CACHE_VERSION {
        parsed.version = REMOTE_CACHE_VERSION;
    }
    parsed
}

pub(super) fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

pub(super) fn enforce_transcript_budget(t: &mut CachedRemoteTranscript) {
    // Fast bulk trim if total raw message bytes clearly exceed the serialized budget.
    let mut approx_bytes: usize = t
        .messages
        .iter()
        .map(|m| m.text.len() + m.id.len() + m.timestamp.len() + 64)
        .sum();
    if approx_bytes > REMOTE_CACHE_MAX_TRANSCRIPT_BYTES && t.messages.len() > 1 {
        let mut drop_count = 0usize;
        while drop_count + 1 < t.messages.len() && approx_bytes > REMOTE_CACHE_MAX_TRANSCRIPT_BYTES
        {
            let m = &t.messages[drop_count];
            approx_bytes =
                approx_bytes.saturating_sub(m.text.len() + m.id.len() + m.timestamp.len() + 64);
            drop_count += 1;
        }
        if drop_count > 0 {
            t.messages.drain(0..drop_count);
        }
    }

    // Exact serialized JSON size enforcement (<= REMOTE_CACHE_MAX_TRANSCRIPT_BYTES).
    loop {
        let cur_len = serde_json::to_vec(t).map(|b| b.len()).unwrap_or(0);
        if cur_len <= REMOTE_CACHE_MAX_TRANSCRIPT_BYTES {
            break;
        }
        if t.messages.len() > 1 {
            t.messages.remove(0);
            continue;
        }
        if let Some(last) = t.messages.first_mut()
            && !last.text.is_empty()
        {
            let excess = cur_len.saturating_sub(REMOTE_CACHE_MAX_TRANSCRIPT_BYTES);
            let target = last.text.len().saturating_sub(excess.max(128) + 64);
            last.text = truncate_utf8_bytes(&last.text, target);
            if target == 0 && !last.pictures.is_empty() {
                last.pictures.clear();
            }
            continue;
        }
        if t.detail.is_some() {
            t.detail = None;
            continue;
        }
        if t.chat.is_some() {
            t.chat = None;
            continue;
        }
        t.messages.clear();
        break;
    }
}

pub(super) fn enforce_remote_cache_bounds(cache: &mut RemoteThreadsCacheFile) {
    cache.version = REMOTE_CACHE_VERSION;
    for host in cache.hosts.values_mut() {
        host.chats.truncate(REMOTE_CACHE_MAX_CHATS_PER_HOST);
        for tr in host.transcripts.values_mut() {
            enforce_transcript_budget(tr);
        }
        while host.transcripts.len() > REMOTE_CACHE_MAX_CHATS_PER_HOST {
            let oldest_key = host
                .transcripts
                .iter()
                .min_by_key(|(k, v)| (v.last_synced_ms, (*k).clone()))
                .map(|(k, _)| k.clone());
            let Some(key) = oldest_key else {
                break;
            };
            host.transcripts.remove(&key);
        }
    }
    while cache.hosts.len() > REMOTE_CACHE_MAX_HOSTS {
        let oldest_host = cache
            .hosts
            .iter()
            .min_by_key(|(k, v)| (v.last_synced_ms, (*k).clone()))
            .map(|(k, _)| k.clone());
        let Some(key) = oldest_host else {
            break;
        };
        cache.hosts.remove(&key);
    }
}

pub(super) fn save_remote_cache_locked(
    path: &Path,
    cache: &mut RemoteThreadsCacheFile,
) -> Result<(), String> {
    enforce_remote_cache_bounds(cache);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create remote cache directory: {e}"))?;
    }
    let payload = serde_json::to_vec(cache)
        .map_err(|e| format!("Failed to serialize remote threads cache: {e}"))?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    let seq = REMOTE_CACHE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".remote-threads-cache.tmp-{pid}-{seq}"));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&tmp_path)
        .map_err(|e| format!("Failed to create remote cache temp file: {e}"))?;
    if let Err(err) = file
        .write_all(&payload)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("Failed to write remote cache temp file: {e}"))
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    drop(file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to persist remote threads cache: {e}"));
    }
    Ok(())
}

pub(super) fn app_remote_threads_cache_path<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.try_state::<AcpAgentsRuntime>()
        .and_then(|rt| rt.remote_threads_cache_path())
}

pub(super) fn cache_apply_overview(
    cache_path: Option<&Path>,
    states: &mut Vec<RemoteHostStateDto>,
    paired_host_ids: &[String],
) {
    let Some(path) = cache_path else {
        return;
    };
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = load_remote_cache_locked(path);
    let now_ms = current_utc_ms();
    let now_iso = iso_ms(now_ms);
    let mut dirty = false;
    let mut seen_ids: HashSet<String> = HashSet::with_capacity(states.len());

    for state in states.iter_mut() {
        seen_ids.insert(state.device_id.clone());
        if state.online && state.app_available {
            state.cached = false;
            state.last_synced_at = Some(now_iso.clone());
            let existing_transcripts = cache
                .hosts
                .get(&state.device_id)
                .map(|e| e.transcripts.clone())
                .unwrap_or_default();
            let mut chats = state.chats.clone();
            chats.truncate(REMOTE_CACHE_MAX_CHATS_PER_HOST);
            cache.hosts.insert(
                state.device_id.clone(),
                CachedRemoteHostEntry {
                    device_id: state.device_id.clone(),
                    name: state.name.clone(),
                    host: state.host.clone(),
                    url: state.url.clone(),
                    features: state.features.clone(),
                    revision: state.revision,
                    chats,
                    agents: state.agents.clone(),
                    projects: state.projects.clone(),
                    via_device_id: state.via_device_id.clone(),
                    via_name: state.via_name.clone(),
                    kind: state.kind.clone(),
                    last_seen: state.last_seen.clone(),
                    can_steer: state.can_steer,
                    can_start: state.can_start,
                    last_synced_at: now_iso.clone(),
                    last_synced_ms: now_ms,
                    transcripts: existing_transcripts,
                },
            );
            dirty = true;
        } else if let Some(cached) = cache.hosts.get(&state.device_id) {
            let should_hydrate =
                !state.online || (!state.app_available && !cached.chats.is_empty());
            if should_hydrate {
                state.online = false;
                state.cached = true;
                state.last_synced_at = Some(cached.last_synced_at.clone());
                state.revision = cached.revision;
                state.chats = cached.chats.clone();
                if state.projects.is_empty() {
                    state.projects = cached.projects.clone();
                }
                if state.agents.is_empty() {
                    state.agents = cached.agents.clone();
                }
                if state.features.is_empty() {
                    state.features = cached.features.clone();
                }
                if state.kind.is_none() {
                    state.kind = cached.kind.clone();
                }
                if state.can_steer.is_none() {
                    state.can_steer = cached.can_steer;
                }
                if state.can_start.is_none() {
                    state.can_start = cached.can_start;
                }
            }
        }
    }

    // Hydrate cached published devices (e.g. a phone published through an offline paired host)
    // so their previously synced chats remain browsable offline.
    let paired_set: HashSet<&str> = paired_host_ids.iter().map(String::as_str).collect();
    for entry in cache.hosts.values() {
        if seen_ids.contains(&entry.device_id) {
            continue;
        }
        let Some(ref via_id) = entry.via_device_id else {
            continue;
        };
        if !paired_set.contains(via_id.as_str()) {
            continue;
        }
        if entry.chats.is_empty() {
            continue;
        }
        states.push(RemoteHostStateDto {
            device_id: entry.device_id.clone(),
            name: entry.name.clone(),
            host: entry.host.clone(),
            url: entry.url.clone(),
            online: false,
            app_available: false,
            features: entry.features.clone(),
            revision: entry.revision,
            chats: entry.chats.clone(),
            detail: None,
            agents: entry.agents.clone(),
            projects: entry.projects.clone(),
            error: None,
            via_device_id: entry.via_device_id.clone(),
            via_name: entry.via_name.clone(),
            kind: entry.kind.clone(),
            connection: Some("offline".to_owned()),
            last_seen: entry.last_seen.clone(),
            can_steer: entry.can_steer,
            can_start: entry.can_start,
            cached: true,
            last_synced_at: Some(entry.last_synced_at.clone()),
        });
    }

    if dirty {
        let _ = save_remote_cache_locked(path, &mut cache);
    }
}

pub(super) fn cache_record_transcript(
    cache_path: Option<&Path>,
    snap: &mut RemoteThreadSnapshotDto,
) {
    let now_ms = current_utc_ms();
    let now_iso = iso_ms(now_ms);
    snap.cached = false;
    snap.last_synced_at = Some(now_iso.clone());
    if !snap.page_loaded {
        return;
    }
    let Some(path) = cache_path else {
        return;
    };
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = load_remote_cache_locked(path);
    let host_entry = cache
        .hosts
        .entry(snap.device_id.clone())
        .or_insert_with(|| CachedRemoteHostEntry {
            device_id: snap.device_id.clone(),
            name: snap.device_id.clone(),
            host: String::new(),
            url: String::new(),
            features: Vec::new(),
            revision: snap.revision,
            chats: Vec::new(),
            agents: Vec::new(),
            projects: Vec::new(),
            via_device_id: None,
            via_name: None,
            kind: None,
            last_seen: None,
            can_steer: None,
            can_start: None,
            last_synced_at: now_iso.clone(),
            last_synced_ms: now_ms,
            transcripts: BTreeMap::new(),
        });
    host_entry.last_synced_at = now_iso.clone();
    host_entry.last_synced_ms = now_ms;
    if let Some(ref chat) = snap.chat {
        if let Some(existing) = host_entry
            .chats
            .iter_mut()
            .find(|c| c.path.eq_ignore_ascii_case(&chat.path))
        {
            *existing = chat.clone();
        } else {
            host_entry.chats.insert(0, chat.clone());
        }
    }
    let key = snap.path.to_ascii_lowercase();
    host_entry.transcripts.insert(
        key,
        CachedRemoteTranscript {
            path: snap.path.clone(),
            revision: snap.revision,
            chat: snap.chat.clone(),
            detail: snap.detail.clone(),
            messages: snap.messages.clone(),
            last_synced_at: now_iso,
            last_synced_ms: now_ms,
        },
    );
    let _ = save_remote_cache_locked(path, &mut cache);
}

pub(super) fn cache_load_transcript(
    cache_path: Option<&Path>,
    device_id: &str,
    chat_path: &str,
) -> Option<RemoteThreadSnapshotDto> {
    let path = cache_path?;
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cache = load_remote_cache_locked(path);
    let host = cache.hosts.get(device_id)?;
    let key = chat_path.to_ascii_lowercase();
    let tr = host.transcripts.get(&key).or_else(|| {
        host.transcripts
            .values()
            .find(|v| v.path.eq_ignore_ascii_case(chat_path))
    })?;
    Some(RemoteThreadSnapshotDto {
        device_id: device_id.to_owned(),
        path: tr.path.clone(),
        revision: tr.revision,
        chat: tr.chat.clone(),
        detail: tr.detail.clone(),
        messages: tr.messages.clone(),
        page_loaded: true,
        error: None,
        cached: true,
        last_synced_at: Some(tr.last_synced_at.clone()),
    })
}

/// What the last overview called a device.
pub(super) fn cache_device_name(cache_path: &Path, device_id: &str) -> Option<String> {
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cache = load_remote_cache_locked(cache_path);
    let name = cache.hosts.get(device_id)?.name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

pub(super) fn cache_remove_thread(cache_path: Option<&Path>, device_id: &str, chat_path: &str) {
    let Some(path) = cache_path else {
        return;
    };
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = load_remote_cache_locked(path);
    let Some(host) = cache.hosts.get_mut(device_id) else {
        return;
    };
    let before_chats = host.chats.len();
    host.chats
        .retain(|c| !c.path.eq_ignore_ascii_case(chat_path));
    let before_tr = host.transcripts.len();
    host.transcripts
        .retain(|_, v| !v.path.eq_ignore_ascii_case(chat_path));
    if host.chats.len() != before_chats || host.transcripts.len() != before_tr {
        let _ = save_remote_cache_locked(path, &mut cache);
    }
}

pub(super) fn cache_rename_thread(
    cache_path: Option<&Path>,
    device_id: &str,
    chat_path: &str,
    title: &str,
) {
    let Some(path) = cache_path else {
        return;
    };
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = load_remote_cache_locked(path);
    let Some(host) = cache.hosts.get_mut(device_id) else {
        return;
    };
    let mut changed = false;
    for chat in &mut host.chats {
        if chat.path.eq_ignore_ascii_case(chat_path) {
            chat.name = title.to_owned();
            changed = true;
        }
    }
    for tr in host.transcripts.values_mut() {
        if tr.path.eq_ignore_ascii_case(chat_path)
            && let Some(ref mut chat) = tr.chat
        {
            chat.name = title.to_owned();
            changed = true;
        }
    }
    if changed {
        let _ = save_remote_cache_locked(path, &mut cache);
    }
}

/// Purges all cached remote-thread overview and transcript entries for `device_id` (and any
/// published devices relayed through it) when the device is unpaired/removed.
pub(crate) fn purge_remote_threads_cache_for_device(cache_path: Option<&Path>, device_id: &str) {
    let trimmed = device_id.trim();
    if trimmed.is_empty() {
        return;
    }
    let Some(path) = cache_path else {
        return;
    };
    if !path.exists() {
        return;
    }
    let _guard = REMOTE_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = load_remote_cache_locked(path);
    let prefix = format!("{trimmed}{RELAYED_ID_SEPARATOR}");
    let before = cache.hosts.len();
    cache.hosts.retain(|k, entry| {
        k != trimmed && !k.starts_with(&prefix) && entry.via_device_id.as_deref() != Some(trimmed)
    });
    if cache.hosts.len() != before {
        let _ = save_remote_cache_locked(path, &mut cache);
    }
}
