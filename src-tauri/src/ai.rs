//! Real AI provider integration (Anthropic Messages API and OpenAI-compatible chat APIs such as
//! OpenAI, OpenRouter, and local Ollama/vLLM servers) backed by [`brulion_ai`] and
//! [`tauri_plugin_http::reqwest`].
//!
//! Request construction and response parsing stay in pure-Rust [`brulion_ai`] (`http_request` and
//! `read_reply`); this module persists redacted provider settings in `shell-state.json`, extracts
//! bounded active-note context from [`AppBackend`] before releasing its lock, and executes async
//! HTTPS/HTTP calls via `reqwest` (`rustls-tls`, no redirects, bounded timeout and body size).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use brulion_app_shell::{
    AgentDrawingPreview, AgentProposedChange, AgentQuestionCard, AgentQuestionOption,
    EffectiveToolsetEntryDto, PluginTranscriptEventDto, ResolvedPluginProfileDto,
};
use brulion_markdown::Value as Variant;
use brulion_qtjson::{Object as QtObject, Value as QtJson};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_http::reqwest;

use crate::backend::AppBackend;
use crate::local_ai::{
    LocalLlamaRuntime, ModelKind, app_bin_dir, models_dir_for, resolve_local_model,
    resolve_local_model_paths,
};
use crate::paths::{AiProviderKind, PersistedAiConfig};

/// Live SSE streaming & tool-calling event emitted by `ai_send_message_stream`.
pub const AI_STREAM_EVENT: &str = "brulion://ai-stream";

/// Maximum multi-turn vault tool-calling iterations per user prompt.
const MAX_TOOL_ROUNDS: usize = 8;

/// Monotonic sequence counter for stream & tool artifact identifiers.
static AI_STREAM_SEQ: AtomicU64 = AtomicU64::new(1);

/// Generates a unique stream identifier for built-in AI streaming turns.
pub fn next_stream_id() -> String {
    format!("stream-{}", AI_STREAM_SEQ.fetch_add(1, Ordering::Relaxed))
}

/// One live tool call executed during a built-in AI stream.
#[derive(Debug, Clone, Default)]
pub struct LiveAiToolSnapshot {
    pub title: String,
    pub status: String,
    pub kind: String,
}

/// Snapshot of one currently-streaming built-in AI chat turn for remote `chatLive` mirroring.
#[derive(Debug, Clone, Default)]
pub struct LiveAiStreamSnapshot {
    pub stream_id: String,
    pub thread_id: String,
    pub model: String,
    pub status: String,
    pub partial_text: String,
    pub thoughts: String,
    pub tools: Vec<LiveAiToolSnapshot>,
}

/// Per-thread queued follow-up messages for built-in AI threads (mirroring ACP queue/hold).
#[derive(Debug, Clone, Default)]
pub struct AiThreadQueueState {
    pub queued: VecDeque<String>,
    pub held: bool,
}

/// Managed state tracking active SSE AI streams for cancellation and live remote mirroring.
#[derive(Default)]
pub struct AiStreamRuntime {
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    live: Mutex<HashMap<String, LiveAiStreamSnapshot>>,
    queues: Mutex<HashMap<String, AiThreadQueueState>>,
}

impl AiStreamRuntime {
    pub fn register(&self, stream_id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        let mut guard = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(stream_id.to_owned(), Arc::clone(&flag));
        flag
    }

    pub fn set_live_meta(&self, stream_id: &str, thread_id: &str, model: &str) {
        let mut guard = self.live.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard
            .entry(stream_id.to_owned())
            .or_insert_with(|| LiveAiStreamSnapshot {
                stream_id: stream_id.to_owned(),
                status: "Working…".to_owned(),
                ..LiveAiStreamSnapshot::default()
            });
        if !thread_id.is_empty() {
            entry.thread_id = thread_id.to_owned();
        }
        if !model.is_empty() {
            entry.model = model.to_owned();
        }
        crate::acp_agents::bump_chat_live_revision();
    }

    pub fn append_live_delta(&self, stream_id: &str, text_delta: &str, thinking_delta: &str) {
        let mut guard = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(stream_id) {
            if !text_delta.is_empty() {
                entry.partial_text.push_str(text_delta);
            }
            if !thinking_delta.is_empty() {
                entry.thoughts.push_str(thinking_delta);
            }
            crate::acp_agents::bump_chat_live_revision();
        }
    }

    pub fn set_live_status(&self, stream_id: &str, status: &str) {
        let mut guard = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(stream_id) {
            entry.status = status.to_owned();
            crate::acp_agents::bump_chat_live_revision();
        }
    }

    pub fn push_live_tool(&self, stream_id: &str, title: &str, kind: &str) {
        let mut guard = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(stream_id) {
            entry.status = title.to_owned();
            if entry.tools.len() < 100 {
                entry.tools.push(LiveAiToolSnapshot {
                    title: title.to_owned(),
                    status: "in_progress".to_owned(),
                    kind: kind.to_owned(),
                });
            }
            crate::acp_agents::bump_chat_live_revision();
        }
    }

    pub fn finish_last_live_tool(&self, stream_id: &str, failed: bool) {
        let mut guard = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(stream_id) {
            if let Some(last) = entry.tools.last_mut() {
                last.status = if failed {
                    "failed".to_owned()
                } else {
                    "completed".to_owned()
                };
            }
            entry.status = "Working…".to_owned();
            crate::acp_agents::bump_chat_live_revision();
        }
    }

    pub fn live_snapshots(&self) -> Vec<LiveAiStreamSnapshot> {
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect()
    }

    pub fn is_thread_running(&self, thread_id: &str) -> bool {
        let trimmed = thread_id.trim();
        if trimmed.is_empty() {
            return false;
        }
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .any(|s| s.thread_id == trimmed)
    }

    pub fn enqueue_thread_prompt(&self, thread_id: &str, prompt: String) -> Result<(), String> {
        let mut guard = self.queues.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry(thread_id.to_owned()).or_default();
        if entry.queued.len() >= 20 {
            return Err("Too many queued messages".to_owned());
        }
        entry.queued.push_back(prompt);
        drop(guard);
        crate::acp_agents::bump_chat_live_revision();
        Ok(())
    }

    pub fn hold_thread_queue(&self, thread_id: &str) {
        let mut guard = self.queues.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get_mut(thread_id)
            && !entry.queued.is_empty()
        {
            entry.held = true;
            drop(guard);
            crate::acp_agents::bump_chat_live_revision();
        }
    }

    pub fn pop_next_queued(&self, thread_id: &str, force_unhold: bool) -> Option<String> {
        let mut guard = self.queues.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.get_mut(thread_id)?;
        if force_unhold {
            entry.held = false;
        }
        if entry.held {
            return None;
        }
        let next = entry.queued.pop_front();
        if entry.queued.is_empty() {
            guard.remove(thread_id);
        }
        drop(guard);
        if next.is_some() || force_unhold {
            crate::acp_agents::bump_chat_live_revision();
        }
        next
    }

    /// Peeks the next queued prompt without removing it from the queue so a crash or failure
    /// before the turn is persisted never loses the message.
    pub fn peek_next_queued(&self, thread_id: &str, force_unhold: bool) -> Option<String> {
        let mut guard = self.queues.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.get_mut(thread_id)?;
        if force_unhold {
            entry.held = false;
        }
        if entry.held {
            return None;
        }
        let next = entry.queued.front().cloned();
        drop(guard);
        if force_unhold {
            crate::acp_agents::bump_chat_live_revision();
        }
        next
    }

    /// Removes the front queued prompt only if it still matches `expected` (called after the
    /// follow-up user message has been durably recorded in the thread).
    pub fn consume_front_queued(&self, thread_id: &str, expected: &str) -> bool {
        let mut guard = self.queues.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = guard.get_mut(thread_id) else {
            return false;
        };
        if entry.queued.front().map(String::as_str) != Some(expected) {
            return false;
        }
        entry.queued.pop_front();
        if entry.queued.is_empty() {
            guard.remove(thread_id);
        }
        drop(guard);
        crate::acp_agents::bump_chat_live_revision();
        true
    }

    pub fn thread_queue_snapshot(&self, thread_id: &str) -> (Vec<String>, bool) {
        let guard = self.queues.lock().unwrap_or_else(|e| e.into_inner());
        match guard.get(thread_id) {
            Some(entry) => (entry.queued.iter().cloned().collect(), entry.held),
            None => (Vec::new(), false),
        }
    }

    pub fn cancel(&self, stream_id: &str) -> bool {
        let guard = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(flag) = guard.get(stream_id) {
            flag.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    pub fn cancel_by_thread(&self, thread_id: &str) -> bool {
        let stream_ids: Vec<String> = self
            .live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|s| !s.thread_id.is_empty() && s.thread_id == thread_id)
            .map(|s| s.stream_id.clone())
            .collect();
        let mut stopped = false;
        for sid in stream_ids {
            if self.cancel(&sid) {
                stopped = true;
            }
        }
        if stopped {
            self.hold_thread_queue(thread_id);
            crate::acp_agents::bump_chat_live_revision();
        }
        stopped
    }

    pub fn finish(&self, stream_id: &str) {
        {
            let mut guard = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(stream_id);
        }
        let removed_live = {
            let mut guard = self.live.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(stream_id).is_some()
        };
        if removed_live {
            crate::acp_agents::bump_chat_live_revision();
        }
    }

    #[cfg(test)]
    pub fn contains(&self, stream_id: &str) -> bool {
        let guard = self.cancels.lock().unwrap_or_else(|e| e.into_inner());
        guard.contains_key(stream_id)
    }
}

/// RAII guard ensuring an active stream's cancel token is always removed from
/// [`AiStreamRuntime::cancels`], even on early returns, `spawn_blocking` errors, or panics.
struct StreamCancelGuard<'a> {
    runtime: &'a AiStreamRuntime,
    stream_id: String,
}

impl<'a> StreamCancelGuard<'a> {
    fn register(runtime: &'a AiStreamRuntime, stream_id: &str) -> (Self, Arc<AtomicBool>) {
        let cancel = runtime.register(stream_id);
        (
            Self {
                runtime,
                stream_id: stream_id.to_owned(),
            },
            cancel,
        )
    }
}

impl Drop for StreamCancelGuard<'_> {
    fn drop(&mut self) {
        self.runtime.finish(&self.stream_id);
    }
}

/// Connection test request timeout in milliseconds.
const TEST_CONNECTION_TIMEOUT_MS: u64 = 20_000;

/// Maximum number of Unicode scalar values taken from the active notebook page as context.
pub const MAX_PAGE_CONTEXT_CHARS: usize = 8_000;

/// Maximum response body size accepted from an AI provider (8 MiB).
const MAX_AI_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

/// Public AI configuration returned to the webview (never contains the plaintext API key).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfigDto {
    pub provider: AiProviderKind,
    pub base_url: String,
    pub model: String,
    pub has_api_key: bool,
    pub system_prompt: String,
    pub effective_model: String,
    #[serde(default)]
    pub local_model_id: String,
    #[serde(default)]
    pub local_projector_path: String,
    #[serde(default)]
    pub local_context_tokens: u32,
    #[serde(default)]
    pub local_threads: u32,
    #[serde(default)]
    pub local_runtime_path: String,
}

impl From<&PersistedAiConfig> for AiConfigDto {
    fn from(cfg: &PersistedAiConfig) -> Self {
        Self {
            provider: cfg.provider,
            base_url: cfg.base_url.clone(),
            model: cfg.model.clone(),
            has_api_key: !cfg.api_key.is_empty(),
            system_prompt: cfg.system_prompt.clone(),
            effective_model: effective_model_for(cfg),
            local_model_id: cfg.local_model_id.clone(),
            local_projector_path: cfg.local_projector_path.clone(),
            local_context_tokens: cfg.local_context_tokens,
            local_threads: cfg.local_threads,
            local_runtime_path: cfg.local_runtime_path.clone(),
        }
    }
}

/// Payload accepted by `ai_save_config` and optional draft override for `ai_test_connection`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveAiConfigArgs {
    #[serde(default)]
    pub provider: AiProviderKind,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_api_key: bool,
    #[serde(default)]
    pub system_prompt: String,
    #[serde(default)]
    pub local_model_id: Option<String>,
    #[serde(default)]
    pub local_projector_path: Option<String>,
    #[serde(default)]
    pub local_context_tokens: Option<u32>,
    #[serde(default)]
    pub local_threads: Option<u32>,
    #[serde(default)]
    pub local_runtime_path: Option<String>,
}

impl fmt::Debug for SaveAiConfigArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SaveAiConfigArgs")
            .field("provider", &self.provider)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field(
                "has_api_key_input",
                &self
                    .api_key
                    .as_deref()
                    .is_some_and(|key| !key.trim().is_empty()),
            )
            .field("clear_api_key", &self.clear_api_key)
            .field("system_prompt", &self.system_prompt)
            .finish()
    }
}

/// Result of `ai_test_connection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiTestResultDto {
    pub ok: bool,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// One conversation message sent from the React Agents view to `ai_send_message`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiChatMessageInput {
    pub role: String,
    pub text: String,
}

/// Payload accepted by `ai_send_message`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSendArgs {
    #[serde(default)]
    pub messages: Vec<AiChatMessageInput>,
    #[serde(default)]
    pub active_page_id: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default, alias = "model")]
    pub model_override: Option<String>,
}

/// Result of `ai_send_message`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSendResultDto {
    pub ok: bool,
    pub text: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Bounded active-note context read from [`AppBackend`] prior to sending an AI request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivePageContext {
    pub page_id: String,
    pub title: String,
    pub content: String,
}

// ---------------------------------------------------------------------------
// Config merging, validation, and request construction
// ---------------------------------------------------------------------------

/// Computes the effective model name that will be sent to the provider for `cfg`.
pub fn effective_model_for(cfg: &PersistedAiConfig) -> String {
    if cfg.provider == AiProviderKind::None {
        return String::new();
    }
    if cfg.provider == AiProviderKind::Local {
        let trimmed = cfg.local_model_id.trim();
        return if trimmed.is_empty() {
            brulion_ai::default_model("local")
        } else {
            trimmed.to_owned()
        };
    }
    let trimmed = cfg.model.trim();
    if trimmed.is_empty() {
        brulion_ai::default_model(cfg.provider.as_str())
    } else {
        trimmed.to_owned()
    }
}

/// Applies an optional per-thread `model_override` onto a cloned [`PersistedAiConfig`].
pub fn apply_model_override(
    cfg: &PersistedAiConfig,
    model_override: Option<&str>,
) -> PersistedAiConfig {
    let mut out = cfg.clone();
    if let Some(m) = model_override.map(str::trim).filter(|s| !s.is_empty()) {
        if out.provider == AiProviderKind::Local {
            out.local_model_id = m.to_owned();
        } else {
            out.model = m.to_owned();
        }
    }
    out
}

/// Where the requests of `provider`, and so its API key, go: the origin (scheme, host, port) of
/// `base_url`, or of the provider's own address when it is empty.
fn api_key_destination(provider: AiProviderKind, base_url: &str) -> String {
    let base = match (base_url.trim(), provider) {
        ("", AiProviderKind::Anthropic) => "https://api.anthropic.com",
        ("", AiProviderKind::Openai) => "https://api.openai.com",
        (base, _) => base,
    };
    reqwest::Url::parse(base).map_or_else(
        |_| base.to_owned(),
        |url| url.origin().ascii_serialization(),
    )
}

/// Merges a UI update into `existing`, keeping the stored API key when `args.api_key` is omitted
/// or blank unless `args.clear_api_key` is explicitly set. A key is never carried over to another
/// provider or server: changing either without a new key drops the stored one.
pub fn merge_ai_config(existing: &PersistedAiConfig, args: SaveAiConfigArgs) -> PersistedAiConfig {
    let same_destination = args.provider == existing.provider
        && api_key_destination(args.provider, &args.base_url)
            == api_key_destination(existing.provider, &existing.base_url);
    let api_key = if args.clear_api_key {
        String::new()
    } else {
        match args.api_key {
            Some(key) if !key.trim().is_empty() => key.trim().to_owned(),
            _ if same_destination => existing.api_key.clone(),
            _ => String::new(),
        }
    };
    let mut merged = PersistedAiConfig {
        provider: args.provider,
        base_url: args.base_url,
        model: args.model,
        api_key,
        system_prompt: args.system_prompt,
        local_model_id: args
            .local_model_id
            .unwrap_or_else(|| existing.local_model_id.clone()),
        local_projector_path: args
            .local_projector_path
            .unwrap_or_else(|| existing.local_projector_path.clone()),
        local_context_tokens: args
            .local_context_tokens
            .unwrap_or(existing.local_context_tokens),
        local_threads: args.local_threads.unwrap_or(existing.local_threads),
        local_runtime_path: args
            .local_runtime_path
            .unwrap_or_else(|| existing.local_runtime_path.clone()),
    };
    merged.normalize();
    merged
}

/// Validates an optional custom AI provider `base_url`.
///
/// Empty values are permitted (meaning the provider's default endpoint). Non-empty values must be
/// valid `https://` or `http://` URLs with a non-empty host name; `file://`, `ftp://`,
/// `javascript:`, and other schemes are rejected.
pub fn validate_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|e| format!("Invalid base URL ({e})"))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(format!(
            "Unsupported URL scheme '{}': only https:// and http:// are allowed",
            parsed.scheme()
        ));
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err("Base URL must include a host name".to_owned());
    }
    Ok(trimmed.trim_end_matches('/').to_owned())
}

/// Converts [`PersistedAiConfig`] into validated [`brulion_ai::Settings`].
pub fn build_ai_settings(cfg: &PersistedAiConfig) -> Result<brulion_ai::Settings, String> {
    if cfg.provider == AiProviderKind::None {
        return Err("AI provider is disabled (Settings → AI)".to_owned());
    }
    let base_url = validate_base_url(&cfg.base_url)?;
    let settings = brulion_ai::Settings {
        provider: cfg.provider.as_str().to_owned(),
        api_key: cfg.api_key.trim().to_owned(),
        model: cfg.model.trim().to_owned(),
        base_url,
        browser: false,
    };
    settings.check()?;
    Ok(settings)
}

/// Truncates `text` to at most `max_chars` Unicode scalar values, appending a marker when cut.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}\n…[truncated]")
    } else {
        prefix
    }
}

/// Builds the effective system prompt from the user's configured prompt, optional agent mode, and
/// optional bounded active-page snippet.
pub fn build_system_prompt(
    base_system_prompt: &str,
    mode: Option<&str>,
    active_page: Option<&ActivePageContext>,
) -> String {
    let mut sections: Vec<String> = Vec::new();

    let trimmed_base = base_system_prompt.trim();
    if trimmed_base.is_empty() {
        sections.push(
            "You are Brulion's notebook assistant. Answer concisely and helpfully based on the user's notes and conversation."
                .to_owned(),
        );
    } else {
        sections.push(trimmed_base.to_owned());
    }

    if let Some(hint) =
        mode.and_then(
            |raw_mode| match raw_mode.trim().to_ascii_lowercase().as_str() {
                "plan" => {
                    Some("Mode: planning. Provide clear, structured steps before suggesting edits.")
                }
                "build" => Some("Mode: implementation. Provide concrete, actionable solutions."),
                "notes" => Some(
                    "Mode: notes. Focus on summarizing, linking, and refining notebook content.",
                ),
                _ => None,
            },
        )
    {
        sections.push(hint.to_owned());
    }

    if let Some(page) = active_page {
        let content = page.content.trim();
        if !content.is_empty() {
            let title = if page.title.trim().is_empty() {
                page.page_id.as_str()
            } else {
                page.title.trim()
            };
            let bounded = truncate_chars(content, MAX_PAGE_CONTEXT_CHARS);
            sections.push(format!(
                "Active notebook page context:\nTitle: {title}\nPath: {}\n---\n{bounded}\n---",
                page.page_id
            ));
        }
    }

    sections.join("\n\n")
}

/// Builds a [`brulion_ai::Request`] from persisted config, incoming conversation messages, and
/// optional active-note context while respecting [`brulion_ai::MAX_REQUEST_CHARS`].
pub fn build_chat_request(
    cfg: &PersistedAiConfig,
    args: &AiSendArgs,
    active_page: Option<&ActivePageContext>,
) -> Result<brulion_ai::Request, String> {
    let mut normalized: Vec<brulion_ai::Message> = Vec::new();
    for entry in &args.messages {
        let role = entry.role.trim();
        let text = entry.text.trim();
        if text.is_empty() || (role != "user" && role != "assistant") {
            continue;
        }
        // Anthropic requires conversations to start with a user turn; skip leading assistant msgs.
        if normalized.is_empty() && role != "user" {
            continue;
        }
        if let Some(last) = normalized.last_mut()
            && last.role == role
        {
            last.content.push_str("\n\n");
            last.content.push_str(text);
        } else {
            normalized.push(brulion_ai::text_message(role, text));
        }
    }

    if normalized.last().is_none_or(|msg| msg.role != "user") {
        return Err("At least one user message is required".to_owned());
    }

    let system = truncate_chars(
        &build_system_prompt(&cfg.system_prompt, args.mode.as_deref(), active_page),
        brulion_ai::MAX_REQUEST_CHARS / 2,
    );
    let system_chars = system.chars().count();
    let msg_budget = brulion_ai::MAX_REQUEST_CHARS.saturating_sub(system_chars);

    let mut total_msg_chars: usize = normalized.iter().map(|m| m.content.chars().count()).sum();
    while total_msg_chars > msg_budget && normalized.len() > 1 {
        let removed = normalized.remove(0);
        total_msg_chars = total_msg_chars.saturating_sub(removed.content.chars().count());
        // Keep the conversation starting with a user turn when trimming old history.
        if normalized.first().is_some_and(|m| m.role != "user") && normalized.len() > 1 {
            let extra = normalized.remove(0);
            total_msg_chars = total_msg_chars.saturating_sub(extra.content.chars().count());
        }
    }
    if total_msg_chars > msg_budget
        && let Some(only) = normalized.first_mut()
    {
        only.content = truncate_chars(&only.content, msg_budget.max(1));
    }

    Ok(brulion_ai::Request {
        system,
        messages: normalized,
        ..brulion_ai::Request::default()
    })
}

/// Converts a [`brulion_ai::Reply`] into the IPC [`AiSendResultDto`].
pub fn reply_to_send_result(reply: &brulion_ai::Reply, fallback_model: &str) -> AiSendResultDto {
    let model = if reply.model.trim().is_empty() {
        fallback_model.to_owned()
    } else {
        reply.model.clone()
    };
    let input_tokens = u64::try_from(reply.input_tokens).unwrap_or(0);
    let output_tokens = u64::try_from(reply.output_tokens).unwrap_or(0);
    if reply.ok {
        AiSendResultDto {
            ok: true,
            text: reply.text.clone(),
            model,
            input_tokens,
            output_tokens,
            error: None,
        }
    } else {
        let err_msg = if reply.error.trim().is_empty() {
            "Provider returned no answer".to_owned()
        } else {
            reply.error.clone()
        };
        AiSendResultDto {
            ok: false,
            text: String::new(),
            model,
            input_tokens,
            output_tokens,
            error: Some(err_msg),
        }
    }
}

// ---------------------------------------------------------------------------
// Async reqwest transport
// ---------------------------------------------------------------------------

/// `idle_timeout` bounds each wait for the server (the headers, then every next piece of the
/// body), not the request as a whole.
fn build_ai_http_client(idle_timeout: Option<Duration>) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("Brulion/{}", env!("CARGO_PKG_VERSION")));
    if let Some(timeout) = idle_timeout {
        builder = builder.read_timeout(timeout);
    }
    builder
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))
}

pub(crate) async fn execute_ai_http_call(
    call: &brulion_ai::HttpCall,
    timeout_ms: u64,
) -> brulion_ai::Response {
    let client = match build_ai_http_client(None) {
        Ok(c) => c,
        Err(network_error) => {
            return brulion_ai::Response {
                network_error,
                ..brulion_ai::Response::default()
            };
        }
    };

    let method = match reqwest::Method::from_bytes(call.method.as_bytes()) {
        Ok(m) => m,
        Err(e) => {
            return brulion_ai::Response {
                network_error: format!("Invalid HTTP method {}: {e}", call.method),
                ..brulion_ai::Response::default()
            };
        }
    };

    let mut builder = client.request(method, &call.url);
    for (name, value) in &call.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    if !call.body.is_empty() {
        builder = builder.body(call.body.clone());
    }
    if timeout_ms > 0 {
        builder = builder.timeout(Duration::from_millis(timeout_ms));
    }

    let mut resp = match builder.send().await {
        Ok(resp) => resp,
        Err(err) => {
            if err.is_timeout() {
                return brulion_ai::Response {
                    timed_out: true,
                    network_error: "timeout".to_owned(),
                    ..brulion_ai::Response::default()
                };
            }
            return brulion_ai::Response {
                network_error: err.without_url().to_string(),
                ..brulion_ai::Response::default()
            };
        }
    };

    let status = resp.status().as_u16();
    let max_bytes_u64 = u64::try_from(MAX_AI_RESPONSE_BYTES).unwrap_or(u64::MAX);
    if let Some(len) = resp.content_length()
        && len > max_bytes_u64
    {
        return brulion_ai::Response {
            network_error: "Provider response exceeded maximum size limit".to_owned(),
            ..brulion_ai::Response::default()
        };
    }

    let mut body = Vec::new();
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if body.len().saturating_add(chunk.len()) > MAX_AI_RESPONSE_BYTES {
                    return brulion_ai::Response {
                        network_error: "Provider response exceeded maximum size limit".to_owned(),
                        ..brulion_ai::Response::default()
                    };
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(err) => {
                if err.is_timeout() {
                    return brulion_ai::Response {
                        timed_out: true,
                        network_error: "timeout".to_owned(),
                        ..brulion_ai::Response::default()
                    };
                }
                return brulion_ai::Response {
                    network_error: err.without_url().to_string(),
                    ..brulion_ai::Response::default()
                };
            }
        }
    }

    brulion_ai::Response {
        status,
        body,
        network_error: String::new(),
        timed_out: false,
    }
}

fn read_page_record(backend: &mut AppBackend, page_id: &str) -> Option<ActivePageContext> {
    let trimmed = page_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let val = backend
        .dispatch("page.read", json!({ "pageId": trimmed }))
        .ok()?;
    let title = val
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let content = val
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Some(ActivePageContext {
        page_id: trimmed.to_owned(),
        title,
        content,
    })
}

fn read_active_page_context(backend: &mut AppBackend, page_id: &str) -> Option<ActivePageContext> {
    let page = read_page_record(backend, page_id)?;
    if page.content.trim().is_empty() {
        return None;
    }
    Some(page)
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

/// Returns the persisted AI configuration (with API key redacted to `hasApiKey`).
#[tauri::command]
pub async fn ai_get_config<R: Runtime>(app: AppHandle<R>) -> Result<AiConfigDto, String> {
    crate::startup::wait_ready(&app).await?;
    let state = app
        .try_state::<Mutex<AppBackend>>()
        .ok_or_else(|| "Backend state is not initialized".to_owned())?;
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    Ok(AiConfigDto::from(&backend.ai_config()))
}

/// Validates and persists the AI configuration to `shell-state.json` (0600 on Unix).
#[tauri::command]
pub async fn ai_save_config<R: Runtime>(
    app: AppHandle<R>,
    config: SaveAiConfigArgs,
) -> Result<AiConfigDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let merged = merge_ai_config(&backend.ai_config(), config);
        validate_base_url(&merged.base_url)?;
        let dto = AiConfigDto::from(&merged);
        backend.set_ai_config_persisted(merged);
        Ok::<_, String>(dto)
    })
    .await
    .map_err(|e| format!("AI config task failed: {e}"))?
}

/// Tests connectivity to the configured (or draft) Anthropic or OpenAI-compatible endpoint with a
/// minimal ping request (`max_tokens: 16`, `"Reply with OK."`).
#[tauri::command]
pub async fn ai_test_connection<R: Runtime>(
    app: AppHandle<R>,
    config: Option<SaveAiConfigArgs>,
) -> Result<AiTestResultDto, String> {
    let effective = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let existing = backend.ai_config();
        match config {
            Some(args) => merge_ai_config(&existing, args),
            None => existing,
        }
    };

    if effective.provider == AiProviderKind::None {
        return Ok(AiTestResultDto {
            ok: true,
            message: "AI provider is disabled — local assistant mode active".to_owned(),
            model: None,
        });
    }

    let settings = match resolve_provider_settings(&app, &effective).await {
        Ok(s) => s,
        Err(message) => {
            return Ok(AiTestResultDto {
                ok: false,
                message,
                model: None,
            });
        }
    };

    let ping = brulion_ai::Request {
        messages: vec![brulion_ai::text_message("user", "Reply with OK.")],
        max_tokens: 16,
        ..brulion_ai::Request::default()
    };

    let call = match brulion_ai::http_request(&settings, &ping, false) {
        Ok(c) => c,
        Err(message) => {
            return Ok(AiTestResultDto {
                ok: false,
                message,
                model: None,
            });
        }
    };

    let response = execute_ai_http_call(&call, TEST_CONNECTION_TIMEOUT_MS).await;
    let reply = brulion_ai::read_reply(&settings, &response);
    let fallback_model = effective_model_for(&effective);
    let resolved_model = if reply.model.trim().is_empty() {
        fallback_model
    } else {
        reply.model
    };

    if reply.ok {
        let preview = reply.text.trim();
        let message = if preview.is_empty() {
            format!("Connected ({resolved_model})")
        } else {
            format!(
                "Connected ({resolved_model}): {}",
                truncate_chars(preview, 80)
            )
        };
        let model = if resolved_model.is_empty() {
            None
        } else {
            Some(resolved_model)
        };
        Ok(AiTestResultDto {
            ok: true,
            message,
            model,
        })
    } else {
        let model = if resolved_model.is_empty() {
            None
        } else {
            Some(resolved_model)
        };
        Ok(AiTestResultDto {
            ok: false,
            message: if reply.error.trim().is_empty() {
                "Connection test failed".to_owned()
            } else {
                reply.error
            },
            model,
        })
    }
}

/// Sends a conversation turn (plus optional bounded active-note context) to the configured
/// Anthropic or OpenAI-compatible provider via [`brulion_ai`] and `reqwest`.
#[tauri::command]
pub async fn ai_send_message<R: Runtime>(
    app: AppHandle<R>,
    args: AiSendArgs,
    model_override: Option<String>,
) -> Result<AiSendResultDto, String> {
    let app_for_local = app.clone();
    let active_page_id = args.active_page_id.clone();
    let (cfg, page_ctx) = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = backend.ai_config();
        let page_ctx = active_page_id
            .as_deref()
            .and_then(|id| read_active_page_context(&mut backend, id));
        (cfg, page_ctx)
    })
    .await
    .map_err(|e| format!("AI context task failed: {e}"))?;

    let effective_override = model_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            args.model_override
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let cfg = apply_model_override(&cfg, effective_override);

    let fallback_model = effective_model_for(&cfg);
    let settings = match resolve_provider_settings(&app_for_local, &cfg).await {
        Ok(s) => s,
        Err(error) => {
            return Ok(AiSendResultDto {
                ok: false,
                text: String::new(),
                model: fallback_model,
                input_tokens: 0,
                output_tokens: 0,
                error: Some(error),
            });
        }
    };

    let request = match build_chat_request(&cfg, &args, page_ctx.as_ref()) {
        Ok(req) => req,
        Err(error) => {
            return Ok(AiSendResultDto {
                ok: false,
                text: String::new(),
                model: fallback_model,
                input_tokens: 0,
                output_tokens: 0,
                error: Some(error),
            });
        }
    };

    let call = match brulion_ai::http_request(&settings, &request, false) {
        Ok(c) => c,
        Err(error) => {
            return Ok(AiSendResultDto {
                ok: false,
                text: String::new(),
                model: fallback_model,
                input_tokens: 0,
                output_tokens: 0,
                error: Some(error),
            });
        }
    };

    let timeout_ms = u64::from(call.timeout_ms).min(u64::from(brulion_ai::TIMEOUT_MS));
    let response = execute_ai_http_call(&call, timeout_ms).await;
    let reply = brulion_ai::read_reply(&settings, &response);
    Ok(reply_to_send_result(&reply, &fallback_model))
}

/// Executes a prebuilt [`brulion_ai::Request`] against the configured AI provider (`brulion-ai` +
/// `reqwest`, resolving managed on-device `llama-server` when `Local` is configured).
pub(crate) async fn execute_raw_ai_request<R: Runtime>(
    app: &AppHandle<R>,
    cfg: &PersistedAiConfig,
    request: &brulion_ai::Request,
) -> AiSendResultDto {
    let fallback_model = effective_model_for(cfg);
    let settings = match resolve_provider_settings(app, cfg).await {
        Ok(s) => s,
        Err(error) => {
            return AiSendResultDto {
                ok: false,
                text: String::new(),
                model: fallback_model,
                input_tokens: 0,
                output_tokens: 0,
                error: Some(error),
            };
        }
    };

    let call = match brulion_ai::http_request(&settings, request, false) {
        Ok(c) => c,
        Err(error) => {
            return AiSendResultDto {
                ok: false,
                text: String::new(),
                model: fallback_model,
                input_tokens: 0,
                output_tokens: 0,
                error: Some(error),
            };
        }
    };

    let timeout_ms = u64::from(call.timeout_ms).min(u64::from(brulion_ai::TIMEOUT_MS));
    let response = execute_ai_http_call(&call, timeout_ms).await;
    let reply = brulion_ai::read_reply(&settings, &response);
    reply_to_send_result(&reply, &fallback_model)
}

/// Executes a single-turn user prompt against the configured real AI provider (`brulion-ai` +
/// `reqwest`, resolving managed on-device `llama-server` when `Local` is configured). Shared by
/// scheduled AI conversations, webhooks, and reactive vault rules.
pub(crate) async fn run_prompt_with_config<R: Runtime>(
    app: &AppHandle<R>,
    cfg: &PersistedAiConfig,
    prompt: &str,
    mode: Option<&str>,
) -> AiSendResultDto {
    let fallback_model = effective_model_for(cfg);
    let args = AiSendArgs {
        messages: vec![AiChatMessageInput {
            role: "user".to_owned(),
            text: prompt.to_owned(),
        }],
        active_page_id: None,
        mode: mode.map(str::to_owned),
        model_override: None,
    };
    let request = match build_chat_request(cfg, &args, None) {
        Ok(req) => req,
        Err(error) => {
            return AiSendResultDto {
                ok: false,
                text: String::new(),
                model: fallback_model,
                input_tokens: 0,
                output_tokens: 0,
                error: Some(error),
            };
        }
    };
    execute_raw_ai_request(app, cfg, &request).await
}

// ---------------------------------------------------------------------------
// In-Editor AI Writing Assistant (`brulion-writing` + `brulion-ai`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiWritingArgs {
    /// `"rewrite"` | `"continue"` | `"summarize"`
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub preset: String,
    #[serde(default)]
    pub instruction: String,
    /// The language a `"translate"` preset translates into (`"German"`).
    #[serde(default)]
    pub target_language: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub inline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiWritingDiffChunkDto {
    /// `"same"` | `"removed"` | `"added"`
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiWritingResultDto {
    pub ok: bool,
    pub configured: bool,
    pub result: String,
    pub diff: Vec<AiWritingDiffChunkDto>,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What "Replace" writes in place of the text (`brulion_writing::replacement`).
    #[serde(default)]
    pub replacement: String,
    /// The model stopped at its length limit (`max_tokens`, `length`): the text may be incomplete.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut_off: bool,
}

/// Did the provider stop the answer at its length limit (`stop_reason` of `brulion_ai::Reply`:
/// Anthropic's `max_tokens`, an OpenAI-compatible `length`)?
fn writing_cut_off(stop_reason: &str) -> bool {
    matches!(stop_reason.trim(), "max_tokens" | "length")
}

/// What the model is told to do with the text: for a rewrite the preset, its target language and
/// the user's own words all go in (`brulion_writing::instruction_for`, the one place that builds
/// it); Continue and Summarize take the user's words alone.
fn writing_instruction(args: &AiWritingArgs) -> String {
    brulion_writing::instruction_for(
        brulion_writing::action_from(&args.action),
        &args.preset,
        &args.target_language,
        &args.instruction,
    )
}

/// Runs the in-editor AI writing assistant (`brulion-writing`) against the configured provider
/// (`brulion-ai`), cleans the output, and computes the word-by-word diff.
#[tauri::command]
pub async fn ai_writing_run<R: Runtime>(
    app: AppHandle<R>,
    args: AiWritingArgs,
) -> Result<AiWritingResultDto, String> {
    let action = brulion_writing::action_from(&args.action);
    let instruction = writing_instruction(&args);

    let input = brulion_writing::Input {
        action,
        instruction,
        text: args.text,
        before: args.before,
        after: args.after,
        page: args.page,
        inline: args.inline,
    };

    let validation_problem = brulion_writing::problem(&input);
    if !validation_problem.is_empty() {
        return Ok(AiWritingResultDto {
            cut_off: false,
            replacement: String::new(),
            ok: false,
            configured: true,
            result: String::new(),
            diff: Vec::new(),
            model: String::new(),
            error: Some(validation_problem),
        });
    }

    let app_for_writing = app.clone();
    let cfg = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.ai_config()
    })
    .await
    .map_err(|e| format!("AI config task failed: {e}"))?;
    let fallback_model = effective_model_for(&cfg);
    if cfg.provider == AiProviderKind::None {
        return Ok(AiWritingResultDto {
            cut_off: false,
            replacement: String::new(),
            ok: false,
            configured: false,
            result: String::new(),
            diff: Vec::new(),
            model: fallback_model,
            error: Some("AI provider is not configured.".to_owned()),
        });
    }

    let settings = match resolve_provider_settings(&app_for_writing, &cfg).await {
        Ok(s) => s,
        Err(error) => {
            return Ok(AiWritingResultDto {
                cut_off: false,
                replacement: String::new(),
                ok: false,
                configured: false,
                result: String::new(),
                diff: Vec::new(),
                model: fallback_model,
                error: Some(error),
            });
        }
    };

    let request = brulion_writing::request(&input);
    let call = match brulion_ai::http_request(&settings, &request, false) {
        Ok(c) => c,
        Err(error) => {
            return Ok(AiWritingResultDto {
                cut_off: false,
                replacement: String::new(),
                ok: false,
                configured: true,
                result: String::new(),
                diff: Vec::new(),
                model: fallback_model,
                error: Some(error),
            });
        }
    };

    let timeout_ms = u64::from(call.timeout_ms).min(u64::from(brulion_ai::TIMEOUT_MS));
    let response = execute_ai_http_call(&call, timeout_ms).await;
    let reply = brulion_ai::read_reply(&settings, &response);
    let send_res = reply_to_send_result(&reply, &fallback_model);
    if !send_res.ok {
        return Ok(AiWritingResultDto {
            cut_off: false,
            replacement: String::new(),
            ok: false,
            configured: true,
            result: String::new(),
            diff: Vec::new(),
            model: send_res.model,
            error: send_res.error,
        });
    }

    let cleaned = brulion_writing::clean(&send_res.text, &input, false);
    let diff = brulion_writing::diff(&input.text, &cleaned)
        .into_iter()
        .map(|ch| AiWritingDiffChunkDto {
            kind: match ch.kind {
                brulion_writing::ChangeKind::Same => "same",
                brulion_writing::ChangeKind::Removed => "removed",
                brulion_writing::ChangeKind::Added => "added",
            }
            .to_owned(),
            text: ch.text,
        })
        .collect();

    Ok(AiWritingResultDto {
        ok: true,
        configured: true,
        replacement: brulion_writing::replacement(&input.text, &cleaned, input.action),
        result: cleaned,
        diff,
        model: send_res.model,
        error: None,
        cut_off: writing_cut_off(&reply.stop_reason),
    })
}

// ---------------------------------------------------------------------------
// Local Provider Resolution, Real SSE Streaming & Vault Tool-Calling Loop
// ---------------------------------------------------------------------------

/// Resolves [`PersistedAiConfig`] to live HTTP [`brulion_ai::Settings`], starting/reusing the
/// managed on-device `llama-server` when `provider == AiProviderKind::Local`.
pub async fn resolve_provider_settings<R: Runtime>(
    app: &AppHandle<R>,
    cfg: &PersistedAiConfig,
) -> Result<brulion_ai::Settings, String> {
    if cfg.provider == AiProviderKind::Local {
        let dir = models_dir_for(app, ModelKind::Llm)?;
        let model_id = effective_model_for(cfg);
        let model = resolve_local_model(&dir, &model_id)
            .ok_or_else(|| format!("Local GGUF model '{model_id}' not found (Settings → AI)"))?;
        let (main_path, adapter_path, projector_path) =
            resolve_local_model_paths(&dir, &model, &cfg.local_projector_path);
        let runtime = app.state::<LocalLlamaRuntime>();
        let app_bin = app_bin_dir(app);
        let explicit_rt =
            (!cfg.local_runtime_path.is_empty()).then_some(cfg.local_runtime_path.as_str());
        let endpoint = runtime
            .ensure_chat_server(
                &model.id,
                &main_path,
                adapter_path.as_deref(),
                projector_path.as_deref(),
                cfg.local_context_tokens,
                cfg.local_threads,
                explicit_rt,
                app_bin.as_deref(),
            )
            .await?;
        return Ok(brulion_ai::Settings {
            provider: "openai".to_owned(),
            api_key: endpoint.api_key,
            model: endpoint.model_id,
            base_url: endpoint.base_url,
            browser: false,
        });
    }
    build_ai_settings(cfg)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamSendArgs {
    #[serde(default)]
    pub stream_id: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub messages: Vec<AiChatMessageInput>,
    #[serde(default)]
    pub active_page_id: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub enable_tools: bool,
    #[serde(default, alias = "model")]
    pub model_override: Option<String>,
    #[serde(default)]
    pub preset_id: Option<String>,
    #[serde(default)]
    pub switched_tools: BTreeMap<String, bool>,
    #[serde(default)]
    pub notes_access: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamEventDto {
    pub stream_id: String,
    /// `"delta" | "thinking" | "tool_call" | "tool_result" | "proposal" | "question" | "drawing" | "plugin_audit" | "done" | "error"`
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal: Option<AgentProposedChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<AgentQuestionCard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing: Option<AgentDrawingPreview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_event: Option<PluginTranscriptEventDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamFinalResultDto {
    pub ok: bool,
    pub stream_id: String,
    pub text: String,
    pub thinking: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub work_log: String,
    pub proposed_changes: Vec<AgentProposedChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<AgentQuestionCard>,
    pub drawings: Vec<AgentDrawingPreview>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_events: Vec<PluginTranscriptEventDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Resolved binding from a model-facing plugin tool name (`brulion_plugin_<p>_<t>`) to its
/// owning plugin, toolset, declared tool name, and mutability flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPluginToolRef {
    pub wire_name: String,
    pub plugin_id: String,
    pub toolset_id: String,
    pub toolset_key: String,
    pub tool_name: String,
    pub mutates: bool,
}

fn sanitize_tool_ident_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "tool".to_owned()
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// Builds the canonical model-facing tool name for a plugin tool (`brulion_plugin_<plugin>_<tool>`).
pub fn plugin_tool_wire_name(plugin_id: &str, tool_name: &str) -> String {
    format!(
        "brulion_plugin_{}_{}",
        sanitize_tool_ident_segment(plugin_id),
        sanitize_tool_ident_segment(tool_name)
    )
}

/// Appends untrusted-fenced plugin `prompt-sections` (already capped at `<= 8 KiB` per plugin and
/// `<= 32 KiB` total) and `agent/pre-step` `extra_contexts` to a system prompt.
pub fn build_system_prompt_with_plugin_sections(
    base_system_prompt: &str,
    mode: Option<&str>,
    active_page: Option<&ActivePageContext>,
    fenced_plugin_sections: &[String],
) -> String {
    let mut out = build_system_prompt(base_system_prompt, mode, active_page);
    for block in fenced_plugin_sections {
        let trimmed = block.trim();
        if !trimmed.is_empty() {
            out.push_str("\n\n");
            out.push_str(trimmed);
        }
    }
    out
}

/// Builds the built-in notebook tool catalog plus any enabled, approved plugin `switchedTools`
/// allowed by `notes_access` and `read_only`.
///
/// Security invariants:
/// - When `notes_access == false`, zero plugin tools are exposed.
/// - When `read_only == true`, `mutates == true` plugin tools are excluded.
/// - Plugin tools can never overwrite or shadow built-in tool names.
pub fn vault_tools_with_plugins(
    effective_toolsets: &[EffectiveToolsetEntryDto],
    notes_access: bool,
    read_only: bool,
) -> (
    Vec<brulion_ai::Tool>,
    HashMap<String, ResolvedPluginToolRef>,
) {
    let mut tools = vault_tools();
    let mut plugin_map: HashMap<String, ResolvedPluginToolRef> = HashMap::new();
    if !notes_access {
        return (tools, plugin_map);
    }
    let builtin_names: std::collections::HashSet<String> =
        tools.iter().map(|t| t.name.clone()).collect();
    for ts in effective_toolsets {
        if !ts.enabled {
            continue;
        }
        for t in &ts.tools {
            if read_only && t.mutates {
                continue;
            }
            let wire_name = plugin_tool_wire_name(&ts.plugin_id, &t.name);
            if builtin_names.contains(&wire_name) || plugin_map.contains_key(&wire_name) {
                continue;
            }
            let schema_val = if t.input_schema.is_object() {
                t.input_schema.clone()
            } else {
                json!({ "type": "object", "properties": {} })
            };
            let description = if t.description.trim().is_empty() {
                format!("Plugin tool `{}` from `{}`.", t.name, ts.key)
            } else {
                format!("{} (plugin `{}`)", t.description.trim(), ts.key)
            };
            tools.push(brulion_ai::Tool {
                name: wire_name.clone(),
                description,
                schema: qt_schema(schema_val),
            });
            plugin_map.insert(
                wire_name.clone(),
                ResolvedPluginToolRef {
                    wire_name,
                    plugin_id: ts.plugin_id.clone(),
                    toolset_id: ts.toolset_id.clone(),
                    toolset_key: ts.key.clone(),
                    tool_name: t.name.clone(),
                    mutates: t.mutates,
                },
            );
        }
    }
    (tools, plugin_map)
}

fn qt_schema(val: Value) -> QtObject {
    let raw = serde_json::to_vec(&val).unwrap_or_default();
    match brulion_qtjson::parse(&raw) {
        Ok(QtJson::Object(obj)) => obj,
        _ => QtObject::new(),
    }
}

/// Built-in notebook tools exposed to the AI assistant for read-only vault retrieval,
/// diff-backed proposed edits, multi-choice clarifying questions, and inline SVG drawings.
pub fn vault_tools() -> Vec<brulion_ai::Tool> {
    vec![
        brulion_ai::Tool {
            name: "search_notes".into(),
            description: "Full-text search across notes in the user's Brulion notebook. Returns matching page IDs, titles, and snippets.".into(),
            schema: qt_schema(json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query string" },
                    "limit": { "type": "integer", "description": "Maximum results (default 8, max 20)" }
                },
                "required": ["query"]
            })),
        },
        brulion_ai::Tool {
            name: "read_note".into(),
            description: "Read the Markdown content and title of a note by its pageId (vault-relative path such as 'notes/plan.md'). A long note comes in parts: while 'truncated' is true, call again with offset set to 'nextOffset'.".into(),
            schema: qt_schema(json!({
                "type": "object",
                "properties": {
                    "pageId": { "type": "string", "description": "Vault-relative page path" },
                    "offset": { "type": "integer", "description": "Character to start reading at (default 0)" }
                },
                "required": ["pageId"]
            })),
        },
        brulion_ai::Tool {
            name: "list_notes".into(),
            description: "List folders and note titles/paths in the user's notebook.".into(),
            schema: qt_schema(json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "description": "Maximum pages to list (default 40)" }
                }
            })),
        },
        brulion_ai::Tool {
            name: "propose_note_edit".into(),
            description: format!("Propose creating or editing a note. Does NOT modify the vault until the user clicks Apply in the diff review card. Send either 'content' (the whole note) or 'oldText' and 'newText' (replace one exact passage). A note longer than {MAX_PAGE_CONTEXT_CHARS} characters can only be edited with 'oldText' and 'newText'."),
            schema: qt_schema(json!({
                "type": "object",
                "properties": {
                    "pageId": { "type": "string", "description": "Existing page path for edits, or target path/title for new notes" },
                    "title": { "type": "string", "description": "Human-readable page title" },
                    "action": { "type": "string", "enum": ["edit", "create"], "description": "Whether to update an existing note or create a new one" },
                    "content": { "type": "string", "description": "Complete proposed Markdown content (new and short notes)" },
                    "oldText": { "type": "string", "description": "Exact passage of the existing note to replace; must occur once" },
                    "newText": { "type": "string", "description": "Replacement for oldText (empty deletes it)" },
                    "summary": { "type": "string", "description": "Short summary of what changed" }
                },
                "required": ["pageId"]
            })),
        },
        brulion_ai::Tool {
            name: "ask_user_question".into(),
            description: "Present a concise multi-choice question card to the user in the chat UI so they can pick an option with one click.".into(),
            schema: qt_schema(json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "Question text" },
                    "options": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string" },
                                "label": { "type": "string" },
                                "description": { "type": "string" }
                            },
                            "required": ["label"]
                        }
                    },
                    "allowCustom": { "type": "boolean", "description": "Allow typing a custom answer" }
                },
                "required": ["prompt", "options"]
            })),
        },
        brulion_ai::Tool {
            name: "create_drawing_preview".into(),
            description: "Render a clean inline SVG diagram or sketch card directly inside the chat message.".into(),
            schema: qt_schema(json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Diagram title" },
                    "svg": { "type": "string", "description": "Self-contained <svg>...</svg> markup without scripts" },
                    "caption": { "type": "string", "description": "Optional caption below the diagram" }
                },
                "required": ["title", "svg"]
            })),
        },
    ]
}

fn variant_str(map: &brulion_ai::VariantMap, key: &str) -> String {
    match map.get(key) {
        Some(Variant::String(s)) => s.clone(),
        Some(Variant::Int(n)) => n.to_string(),
        Some(Variant::Double(n)) => n.to_string(),
        Some(Variant::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn variant_int(map: &brulion_ai::VariantMap, key: &str, default: usize) -> usize {
    match map.get(key) {
        Some(Variant::Int(n)) if *n > 0 => *n as usize,
        Some(Variant::Double(n)) if *n > 0.0 => *n as usize,
        _ => default,
    }
}

fn variant_bool(map: &brulion_ai::VariantMap, key: &str, default: bool) -> bool {
    match map.get(key) {
        Some(Variant::Bool(b)) => *b,
        _ => default,
    }
}

/// Counts line-level additions and removals between `before` and `after` using a simple multiset
/// LCS-free delta suitable for compact diff badges (`+N / -M`).
pub fn count_line_diff(before: &str, after: &str) -> (usize, usize) {
    let old_lines: Vec<&str> = if before.is_empty() {
        Vec::new()
    } else {
        before.lines().collect()
    };
    let new_lines: Vec<&str> = if after.is_empty() {
        Vec::new()
    } else {
        after.lines().collect()
    };
    let mut old_counts: HashMap<&str, usize> = HashMap::new();
    for line in &old_lines {
        *old_counts.entry(*line).or_insert(0) += 1;
    }
    let mut added = 0usize;
    for line in &new_lines {
        if let Some(c) = old_counts.get_mut(*line)
            && *c > 0
        {
            *c -= 1;
        } else {
            added += 1;
        }
    }
    let removed: usize = old_counts.values().sum();
    (added, removed)
}

/// Decodes basic HTML/XML character references (`&#...;`, `&#x...;`, `&colon;`, etc.) so
/// obfuscated URI schemes or event-handler values cannot bypass sanitization.
fn decode_xml_entities_for_check(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(rel_semi) = raw[i + 1..].find(';')
        {
            let entity = &raw[i + 1..i + 1 + rel_semi];
            let decoded_char = if let Some(hex) = entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
            {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else if let Some(dec) = entity.strip_prefix('#') {
                dec.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                match entity.to_ascii_lowercase().as_str() {
                    "colon" => Some(':'),
                    "tab" => Some('\t'),
                    "newline" => Some('\n'),
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => None,
                }
            };
            if let Some(ch) = decoded_char {
                out.push(ch);
                i += rel_semi + 2;
                continue;
            }
        }
        let ch = raw[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn contains_dangerous_uri_or_css(raw_value: &str) -> bool {
    let decoded = decode_xml_entities_for_check(raw_value);
    // Strip ASCII whitespace and control chars when checking URI schemes/CSS functions.
    let compact: String = decoded
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && !c.is_control())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    compact.contains("javascript:")
        || compact.contains("vbscript:")
        || compact.contains("data:")
        || compact.contains("expression(")
        || compact.contains("@import")
        || compact.contains("behavior:")
        || compact.contains("-moz-binding")
}

fn is_allowed_svg_tag(lower_tag: &str) -> bool {
    matches!(
        lower_tag,
        "svg"
            | "g"
            | "defs"
            | "symbol"
            | "title"
            | "desc"
            | "path"
            | "rect"
            | "circle"
            | "ellipse"
            | "line"
            | "polyline"
            | "polygon"
            | "text"
            | "tspan"
            | "lineargradient"
            | "radialgradient"
            | "stop"
            | "clippath"
            | "mask"
            | "pattern"
            | "marker"
            | "style"
    )
}

fn is_href_attribute(lower_name: &str) -> bool {
    lower_name == "href" || lower_name == "xlink:href" || lower_name.ends_with(":href")
}

/// Strict XML/SVG tag & attribute sanitizer for inline `<svg>...</svg>` diagrams produced by an
/// AI tool call.
///
/// Only permits an allowlist of safe SVG geometry, text, group, gradient, and style tags.
/// Rejects `<script>`, `<foreignObject>`, `<animate*>`, `<set>`, `<iframe>`, `<object>`,
/// `<embed>`, XML declarations/DOCTYPE/CDATA, ALL `on*` event handler attributes regardless of
/// whitespace or casing, and any `javascript:` / `vbscript:` / `data:` or external URI in
/// `href`/`xlink:href`/`src`/`style`.
pub fn sanitize_drawing_svg(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let start = lower.find("<svg")?;
    let end = lower.rfind("</svg>")?;
    if end <= start {
        return None;
    }
    let slice = &trimmed[start..end + "</svg>".len()];
    if slice.len() > 200_000 || slice.contains('\0') {
        return None;
    }

    let bytes = slice.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut in_style = false;
    let mut saw_root_svg = false;

    while i < len {
        if bytes[i] == b'<' {
            // Reject comments, processing instructions, DOCTYPE, CDATA, ENTITY.
            if slice[i..].starts_with("<!--")
                || slice[i..].starts_with("<!")
                || slice[i..].starts_with("<?")
            {
                return None;
            }
            i += 1;
            let is_closing = if i < len && bytes[i] == b'/' {
                i += 1;
                true
            } else {
                false
            };

            let name_start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'-'
                    || bytes[i] == b'_'
                    || bytes[i] == b':')
            {
                i += 1;
            }
            if i == name_start {
                return None;
            }
            let tag_raw = &slice[name_start..i];
            let tag_lower = tag_raw.to_ascii_lowercase();
            // Strip optional `svg:` prefix if present, reject arbitrary foreign namespaces.
            let canonical_tag = tag_lower.strip_prefix("svg:").unwrap_or(&tag_lower);
            if !is_allowed_svg_tag(canonical_tag) {
                return None;
            }
            if canonical_tag == "svg" && !is_closing {
                saw_root_svg = true;
            }

            if is_closing {
                while i < len && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i >= len || bytes[i] != b'>' {
                    return None;
                }
                if canonical_tag == "style" {
                    in_style = false;
                }
                i += 1;
                continue;
            }

            let mut self_closing = false;
            // Parse attributes strictly until `>` or `/>`.
            loop {
                while i < len && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i >= len {
                    return None;
                }
                if bytes[i] == b'>' {
                    i += 1;
                    break;
                }
                if bytes[i] == b'/' {
                    i += 1;
                    if i >= len || bytes[i] != b'>' {
                        return None;
                    }
                    self_closing = true;
                    i += 1;
                    break;
                }

                let attr_start = i;
                while i < len
                    && !bytes[i].is_ascii_whitespace()
                    && bytes[i] != b'='
                    && bytes[i] != b'>'
                    && bytes[i] != b'/'
                    && bytes[i] != b'<'
                {
                    i += 1;
                }
                if i == attr_start {
                    return None;
                }
                let attr_name = slice[attr_start..i].to_ascii_lowercase();

                // Reject ALL event handlers (`on*`) and dangerous link/script attributes.
                if attr_name.starts_with("on")
                    || attr_name == "src"
                    || attr_name == "srcdoc"
                    || attr_name == "action"
                    || attr_name == "formaction"
                    || attr_name == "attributename"
                {
                    return None;
                }

                while i < len && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                let attr_val = if i < len && bytes[i] == b'=' {
                    i += 1;
                    while i < len && bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    if i >= len {
                        return None;
                    }
                    if bytes[i] == b'"' || bytes[i] == b'\'' {
                        let quote = bytes[i];
                        i += 1;
                        let val_start = i;
                        while i < len && bytes[i] != quote {
                            i += 1;
                        }
                        if i >= len {
                            return None;
                        }
                        let val = &slice[val_start..i];
                        i += 1;
                        val
                    } else {
                        let val_start = i;
                        while i < len
                            && !bytes[i].is_ascii_whitespace()
                            && bytes[i] != b'>'
                            && bytes[i] != b'/'
                        {
                            i += 1;
                        }
                        &slice[val_start..i]
                    }
                } else {
                    ""
                };

                if contains_dangerous_uri_or_css(attr_val) {
                    return None;
                }
                if is_href_attribute(&attr_name) {
                    let decoded_href = decode_xml_entities_for_check(attr_val);
                    let trimmed_href = decoded_href.trim();
                    // Only allow local fragment `#id` references (e.g. gradients/clipPaths).
                    if !trimmed_href.starts_with('#') {
                        return None;
                    }
                }
                if attr_name == "style" {
                    let decoded_style =
                        decode_xml_entities_for_check(attr_val).to_ascii_lowercase();
                    // Reject external `url(http...)` / `url(data...)` inside inline styles while
                    // allowing local `url(#grad)` fragment references.
                    if has_unsafe_css_url(&decoded_style) {
                        return None;
                    }
                }
            }

            if canonical_tag == "style" && !self_closing {
                in_style = true;
            }
        } else {
            let text_start = i;
            while i < len && bytes[i] != b'<' {
                i += 1;
            }
            if in_style {
                let css_text = &slice[text_start..i];
                if contains_dangerous_uri_or_css(css_text)
                    || has_unsafe_css_url(
                        &decode_xml_entities_for_check(css_text).to_ascii_lowercase(),
                    )
                {
                    return None;
                }
            }
        }
    }

    if !saw_root_svg || in_style {
        return None;
    }
    Some(slice.to_owned())
}

fn has_unsafe_css_url(lower_css: &str) -> bool {
    let mut rest = lower_css;
    while let Some(pos) = rest.find("url(") {
        let after = &rest[pos + 4..];
        let trimmed = after
            .trim_start()
            .trim_start_matches(['"', '\''])
            .trim_start();
        if !trimmed.starts_with('#') {
            return true;
        }
        rest = after;
    }
    false
}

#[derive(Default)]
struct ToolArtifacts {
    work_entries: Vec<String>,
    proposed_changes: Vec<AgentProposedChange>,
    question: Option<AgentQuestionCard>,
    drawings: Vec<AgentDrawingPreview>,
    plugin_events: Vec<PluginTranscriptEventDto>,
}

fn current_utc_ms_ai() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Converts a raw [`brulion_wasm_plugins::MiddlewareAuditEvent`] into a redacted
/// [`PluginTranscriptEventDto`] (`brulion_log::secrets().scrub(...)` applied) and appends both
/// the structured record and a one-line `work_log` entry to `artifacts`.
pub fn record_plugin_audit_event(
    work_entries: &mut Vec<String>,
    plugin_events: &mut Vec<PluginTranscriptEventDto>,
    ev: &brulion_wasm_plugins::MiddlewareAuditEvent,
    timestamp_ms: i64,
) -> PluginTranscriptEventDto {
    let scrubbed = brulion_log::redact(&ev.summary);
    let summary = brulion_wasm_plugins::sanitize_audit_summary(&scrubbed);
    let dto = PluginTranscriptEventDto {
        plugin_id: ev.plugin_id.clone(),
        generation: ev.generation,
        stage: ev.stage.clone(),
        outcome: ev.outcome.clone(),
        summary: summary.clone(),
        tool_name: ev.tool_name.clone(),
        elapsed_ms: ev.elapsed_ms,
        timestamp_ms,
    };
    work_entries.push(format!(
        "[plugin:{}] {} ({}): {summary}",
        dto.plugin_id, dto.stage, dto.outcome
    ));
    plugin_events.push(dto.clone());
    dto
}

/// Context passed into the Stage 4 middleware-wrapped tool executor in `ai_send_message_stream`.
struct AiTurnPluginContext {
    notebook: Option<crate::extensions_vm::VmNotebook>,
    thread_id: String,
    turn_id: String,
    mode: String,
    notes_access: bool,
    read_only: bool,
    restricted_mode: bool,
    plugin_tools: HashMap<String, ResolvedPluginToolRef>,
}

/// Executes a tool call wrapped in `tools/pre-execute` (**FAIL CLOSED**, never auto-approves
/// `propose_note_edit` or bypasses `notesAccess`/`readOnly`) and `tools/post-execute` (**FAIL
/// OPEN** with warning + unconditional `brulion_log::secrets()` redaction).
#[allow(clippy::too_many_arguments)]
pub fn run_tool_call_through_middleware<FPre, FExec, FPost>(
    call: &brulion_ai::ToolCall,
    thread_id: &str,
    turn_id: &str,
    tool_source: &str,
    toolset_key: Option<&str>,
    mutates: bool,
    notes_access: bool,
    read_only: bool,
    requires_user_confirmation: bool,
    work_entries: &mut Vec<String>,
    plugin_events: &mut Vec<PluginTranscriptEventDto>,
    run_pre: FPre,
    exec_tool: FExec,
    run_post: FPost,
) -> brulion_ai::ToolResult
where
    FPre: FnOnce(
        brulion_wasm_plugins::ToolsPreExecuteInput,
    ) -> Result<brulion_wasm_plugins::ToolsPreExecuteResult, String>,
    FExec: FnOnce(&brulion_ai::ToolCall) -> brulion_ai::ToolResult,
    FPost: FnOnce(
        brulion_wasm_plugins::ToolsPostExecuteInput,
    ) -> Result<brulion_wasm_plugins::ToolsPostExecuteResult, String>,
{
    let args_json = brulion_wasm_plugins::variant_map_to_json(&call.input);
    let pre_input = brulion_wasm_plugins::ToolsPreExecuteInput {
        thread_id: thread_id.to_owned(),
        turn_id: turn_id.to_owned(),
        tool_name: call.name.clone(),
        tool_source: tool_source.to_owned(),
        toolset_key: toolset_key.map(str::to_owned),
        mutates,
        args: args_json,
        notes_access,
        read_only,
        requires_user_confirmation,
    };

    let mut effective_call = call.clone();
    match run_pre(pre_input) {
        Ok(pre) => {
            let now_ms = current_utc_ms_ai();
            for ev in &pre.events {
                record_plugin_audit_event(work_entries, plugin_events, ev, now_ms);
            }
            if !pre.allowed {
                let raw_reason = pre
                    .deny_reason
                    .unwrap_or_else(|| "Denied by plugin middleware".to_owned());
                let scrubbed = brulion_log::redact(&raw_reason);
                return brulion_ai::ToolResult {
                    id: call.id.clone(),
                    content: scrubbed,
                    is_error: true,
                };
            }
            if pre.args.is_object()
                && let Ok(map) = brulion_wasm_plugins::json_to_variant_map(&pre.args)
            {
                effective_call.input = map;
            }
        }
        Err(err) => {
            // Fail closed on infrastructure/worker error as well.
            let scrubbed = brulion_log::redact(&format!("middleware_error: {err}"));
            let ev = brulion_wasm_plugins::MiddlewareAuditEvent {
                plugin_id: "host".to_owned(),
                generation: 0,
                stage: "tools/pre-execute".to_owned(),
                outcome: "error".to_owned(),
                summary: scrubbed.clone(),
                tool_name: Some(call.name.clone()),
                elapsed_ms: 0,
            };
            record_plugin_audit_event(work_entries, plugin_events, &ev, current_utc_ms_ai());
            return brulion_ai::ToolResult {
                id: call.id.clone(),
                content: scrubbed,
                is_error: true,
            };
        }
    }

    let mut result = exec_tool(&effective_call);

    let post_input = brulion_wasm_plugins::ToolsPostExecuteInput {
        thread_id: thread_id.to_owned(),
        turn_id: turn_id.to_owned(),
        tool_name: call.name.clone(),
        ok: !result.is_error,
        output: result.content.clone(),
        truncated: false,
    };
    match run_post(post_input) {
        Ok(post) => {
            let now_ms = current_utc_ms_ai();
            for ev in &post.events {
                record_plugin_audit_event(work_entries, plugin_events, ev, now_ms);
            }
            result.content = brulion_log::redact(&post.output);
        }
        Err(err) => {
            // Fail open on `tools/post-execute`, but still apply host secret scrubbing and log warning.
            let ev = brulion_wasm_plugins::MiddlewareAuditEvent {
                plugin_id: "host".to_owned(),
                generation: 0,
                stage: "tools/post-execute".to_owned(),
                outcome: "warning".to_owned(),
                summary: format!("post-execute middleware failed open: {err}"),
                tool_name: Some(call.name.clone()),
                elapsed_ms: 0,
            };
            record_plugin_audit_event(work_entries, plugin_events, &ev, current_utc_ms_ai());
            result.content = brulion_log::redact(&result.content);
        }
    }
    result
}

/// Builds the `tool_result` stream event emitted when a vault tool invocation completes, so the
/// UI transitions the step from `'running'` to `'done'` or `'failed'`.
pub(crate) fn tool_result_stream_event(
    stream_id: &str,
    tool_name: &str,
    result: &brulion_ai::ToolResult,
    work_entry: Option<&str>,
) -> AiStreamEventDto {
    let summary = work_entry
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(s, 180))
        .unwrap_or_else(|| truncate_chars(result.content.trim(), 160));
    AiStreamEventDto {
        stream_id: stream_id.to_owned(),
        kind: "tool_result".to_owned(),
        ok: Some(!result.is_error),
        tool_name: Some(tool_name.to_owned()),
        tool_summary: (!summary.is_empty()).then_some(summary),
        error: result
            .is_error
            .then(|| truncate_chars(result.content.trim(), 240)),
        ..AiStreamEventDto::default()
    }
}

/// `content` with its one occurrence of `old` replaced by `new`, every other byte untouched. A
/// model writes `\n` line endings, so both are matched to a note that has CRLF ones.
fn patch_note(content: &str, old: &str, new: &str) -> Result<String, &'static str> {
    let crlf = |text: &str| text.replace("\r\n", "\n").replace('\n', "\r\n");
    let mut old = old.to_owned();
    let mut new = new.to_owned();
    if content.contains("\r\n") {
        if !content.contains(&old) {
            old = crlf(&old);
        }
        new = crlf(&new);
    }
    match content.matches(&old).count() {
        0 => Err("oldText is not in the note; read it again and copy the passage exactly"),
        1 => Ok(content.replacen(&old, &new, 1)),
        _ => Err("oldText occurs more than once; include more of the surrounding text"),
    }
}

/// An error result of a vault tool, noted in the work log.
fn tool_refusal(
    call: &brulion_ai::ToolCall,
    artifacts: &mut ToolArtifacts,
    content: String,
) -> brulion_ai::ToolResult {
    artifacts.work_entries.push(format!(
        "{}(\"{}\") refused: {content}",
        call.name,
        variant_str(&call.input, "pageId")
    ));
    brulion_ai::ToolResult {
        id: call.id.clone(),
        content,
        is_error: true,
    }
}

fn execute_vault_tool<R: Runtime>(
    app: &AppHandle<R>,
    stream_id: &str,
    call: &brulion_ai::ToolCall,
    artifacts: &mut ToolArtifacts,
    plugin_ctx: &AiTurnPluginContext,
) -> brulion_ai::ToolResult {
    let name = call.name.as_str();
    let plugin_ref = plugin_ctx.plugin_tools.get(name).cloned();
    let summary = match name {
        "search_notes" => format!("Searching notes: {}", variant_str(&call.input, "query")),
        "read_note" => format!("Reading {}", variant_str(&call.input, "pageId")),
        "list_notes" => "Listing notebook pages".to_owned(),
        "propose_note_edit" => {
            format!("Preparing edit for {}", variant_str(&call.input, "pageId"))
        }
        "ask_user_question" => "Asking clarifying question".to_owned(),
        "create_drawing_preview" => {
            format!("Rendering drawing: {}", variant_str(&call.input, "title"))
        }
        other => format!("Running tool {other}"),
    };
    let tool_kind = match name {
        "search_notes" | "read_note" | "list_notes" => "read",
        "propose_note_edit" => "edit",
        _ => "execute",
    };
    if let Some(rt) = app.try_state::<AiStreamRuntime>() {
        rt.push_live_tool(stream_id, &summary, tool_kind);
    }
    let _ = app.emit(
        AI_STREAM_EVENT,
        &AiStreamEventDto {
            stream_id: stream_id.to_owned(),
            kind: "tool_call".to_owned(),
            tool_name: Some(name.to_owned()),
            tool_summary: Some(summary),
            ..AiStreamEventDto::default()
        },
    );

    let work_before = artifacts.work_entries.len();
    let events_before = artifacts.plugin_events.len();
    let tool_source = if plugin_ref.is_some() {
        "plugin"
    } else {
        "builtin"
    };
    let mutates = plugin_ref
        .as_ref()
        .map(|p| p.mutates)
        .unwrap_or(name == "propose_note_edit");
    let requires_user_confirmation = name == "propose_note_edit";
    let toolset_key = plugin_ref.as_ref().map(|p| p.toolset_key.as_str());

    let vm_opt = app.try_state::<crate::extensions_vm::ExtensionsVmRuntime>();
    let notebook_opt = plugin_ctx.notebook.clone();
    let restricted_mode = plugin_ctx.restricted_mode;

    let result = if let (Some(vm), Some(notebook)) = (vm_opt.as_ref(), notebook_opt.as_ref()) {
        let mut work_entries = std::mem::take(&mut artifacts.work_entries);
        let mut plugin_events = std::mem::take(&mut artifacts.plugin_events);
        let res = run_tool_call_through_middleware(
            call,
            &plugin_ctx.thread_id,
            &plugin_ctx.turn_id,
            tool_source,
            toolset_key,
            mutates,
            plugin_ctx.notes_access,
            plugin_ctx.read_only,
            requires_user_confirmation,
            &mut work_entries,
            &mut plugin_events,
            |pre_input| match vm.run_middleware_blocking(
                notebook,
                None,
                None,
                crate::extensions_vm::MiddlewareRunRequest::ToolsPreExecute(pre_input),
                restricted_mode,
            )? {
                crate::extensions_vm::MiddlewareRunOutcome::ToolsPreExecute(out) => Ok(out),
                _ => Err("unexpected middleware outcome for tools/pre-execute".to_owned()),
            },
            |effective_call| {
                if let Some(ref p_ref) = plugin_ref {
                    let is_locked = app
                        .try_state::<Mutex<AppBackend>>()
                        .is_some_and(|s| s.lock().unwrap_or_else(|e| e.into_inner()).is_locked());
                    if is_locked {
                        return brulion_ai::ToolResult {
                            id: effective_call.id.clone(),
                            content: "App is locked; plugin tool execution refused".to_owned(),
                            is_error: true,
                        };
                    }
                    let tool_input = brulion_wasm_plugins::ToolCallInput {
                        args: brulion_wasm_plugins::variant_map_to_json(&effective_call.input),
                        scope: brulion_wasm_plugins::ToolCallScope {
                            thread_id: plugin_ctx.thread_id.clone(),
                            project: String::new(),
                            mode: plugin_ctx.mode.clone(),
                            notes_access: plugin_ctx.notes_access,
                            read_only: plugin_ctx.read_only,
                        },
                    };
                    match vm.call_plugin_tool_blocking(
                        notebook,
                        None,
                        None,
                        &p_ref.plugin_id,
                        &p_ref.toolset_id,
                        &p_ref.tool_name,
                        tool_input,
                        restricted_mode,
                    ) {
                        Ok(outcome) => {
                            if !outcome.mutated_paths.is_empty() {
                                crate::extensions_vm::show_extension_writes(
                                    app,
                                    &notebook.root,
                                    &outcome.mutated_paths,
                                );
                            }
                            let ev = brulion_wasm_plugins::MiddlewareAuditEvent {
                                plugin_id: outcome.plugin_id.clone(),
                                generation: outcome.generation,
                                stage: "tool-call".to_owned(),
                                outcome: if outcome.ok { "applied" } else { "error" }.to_owned(),
                                summary: if outcome.ok {
                                    format!("ran plugin tool `{}`", p_ref.tool_name)
                                } else {
                                    outcome
                                        .error
                                        .clone()
                                        .unwrap_or_else(|| "plugin tool failed".to_owned())
                                },
                                tool_name: Some(effective_call.name.clone()),
                                elapsed_ms: outcome.elapsed_ms,
                            };
                            let dto = PluginTranscriptEventDto {
                                plugin_id: ev.plugin_id,
                                generation: ev.generation,
                                stage: ev.stage,
                                outcome: ev.outcome,
                                summary: brulion_wasm_plugins::sanitize_audit_summary(
                                    &brulion_log::redact(&ev.summary),
                                ),
                                tool_name: ev.tool_name,
                                elapsed_ms: ev.elapsed_ms,
                                timestamp_ms: current_utc_ms_ai(),
                            };
                            artifacts.plugin_events.push(dto);
                            if outcome.ok {
                                brulion_ai::ToolResult {
                                    id: effective_call.id.clone(),
                                    content: outcome.output,
                                    is_error: false,
                                }
                            } else {
                                brulion_ai::ToolResult {
                                    id: effective_call.id.clone(),
                                    content: outcome
                                        .error
                                        .unwrap_or_else(|| "Plugin tool failed".to_owned()),
                                    is_error: true,
                                }
                            }
                        }
                        Err(err) => brulion_ai::ToolResult {
                            id: effective_call.id.clone(),
                            content: err,
                            is_error: true,
                        },
                    }
                } else {
                    execute_vault_tool_body(app, stream_id, effective_call, artifacts)
                }
            },
            |post_input| match vm.run_middleware_blocking(
                notebook,
                None,
                None,
                crate::extensions_vm::MiddlewareRunRequest::ToolsPostExecute(post_input),
                restricted_mode,
            )? {
                crate::extensions_vm::MiddlewareRunOutcome::ToolsPostExecute(out) => Ok(out),
                _ => Err("unexpected middleware outcome for tools/post-execute".to_owned()),
            },
        );
        work_entries.append(&mut artifacts.work_entries);
        plugin_events.append(&mut artifacts.plugin_events);
        artifacts.work_entries = work_entries;
        artifacts.plugin_events = plugin_events;
        res
    } else {
        execute_vault_tool_body(app, stream_id, call, artifacts)
    };

    for pe in &artifacts.plugin_events[events_before..] {
        let _ = app.emit(
            AI_STREAM_EVENT,
            &AiStreamEventDto {
                stream_id: stream_id.to_owned(),
                kind: "plugin_audit".to_owned(),
                tool_name: pe.tool_name.clone(),
                tool_summary: Some(pe.summary.clone()),
                plugin_event: Some(pe.clone()),
                ..AiStreamEventDto::default()
            },
        );
    }

    if let Some(rt) = app.try_state::<AiStreamRuntime>() {
        rt.finish_last_live_tool(stream_id, result.is_error);
    }
    let work_entry = if artifacts.work_entries.len() > work_before {
        artifacts.work_entries.last().map(String::as_str)
    } else {
        None
    };
    let _ = app.emit(
        AI_STREAM_EVENT,
        &tool_result_stream_event(stream_id, name, &result, work_entry),
    );
    result
}

fn execute_vault_tool_body<R: Runtime>(
    app: &AppHandle<R>,
    stream_id: &str,
    call: &brulion_ai::ToolCall,
    artifacts: &mut ToolArtifacts,
) -> brulion_ai::ToolResult {
    let next_art_id =
        |prefix: &str| format!("{prefix}-{}", AI_STREAM_SEQ.fetch_add(1, Ordering::Relaxed));
    let name = call.name.as_str();

    match name {
        "search_notes" => {
            let query = variant_str(&call.input, "query");
            let limit = variant_int(&call.input, "limit", 8).min(20);
            let res = {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                backend.dispatch("search.query", json!({ "query": query, "limit": limit }))
            };
            let content = match res {
                Ok(v) => {
                    let hits = v
                        .get("results")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let summary = format!("search_notes(\"{query}\") -> {} hits", hits.len());
                    artifacts.work_entries.push(summary.clone());
                    let compact: Vec<Value> = hits
                        .into_iter()
                        .take(limit)
                        .map(|h| {
                            json!({
                                "pageId": h.get("pageId").and_then(Value::as_str).unwrap_or(""),
                                "title": h.get("pageTitle").and_then(Value::as_str).unwrap_or(""),
                                "snippet": truncate_chars(
                                    h.get("snippet").and_then(Value::as_str).unwrap_or(""),
                                    240
                                ),
                            })
                        })
                        .collect();
                    serde_json::to_string(&compact).unwrap_or_else(|_| "[]".to_owned())
                }
                Err(e) => {
                    artifacts
                        .work_entries
                        .push(format!("search_notes(\"{query}\") failed: {e}"));
                    return brulion_ai::ToolResult {
                        id: call.id.clone(),
                        content: format!("Search error: {e}"),
                        is_error: true,
                    };
                }
            };
            brulion_ai::ToolResult {
                id: call.id.clone(),
                content,
                is_error: false,
            }
        }
        "read_note" => {
            let page_id = variant_str(&call.input, "pageId");
            let ctx = {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                read_page_record(&mut backend, &page_id)
            };
            match ctx {
                Some(page) => {
                    artifacts
                        .work_entries
                        .push(format!("read_note(\"{}\")", page.page_id));
                    let offset = variant_str(&call.input, "offset")
                        .trim()
                        .parse::<usize>()
                        .unwrap_or(0);
                    let total = page.content.chars().count();
                    let part: String = page
                        .content
                        .chars()
                        .skip(offset)
                        .take(MAX_PAGE_CONTEXT_CHARS)
                        .collect();
                    let next = offset.saturating_add(MAX_PAGE_CONTEXT_CHARS);
                    let mut content = json!({
                        "pageId": page.page_id,
                        "title": page.title,
                        "content": part,
                        "truncated": next < total,
                        "totalChars": total,
                    });
                    if next < total {
                        content["nextOffset"] = json!(next);
                    }
                    brulion_ai::ToolResult {
                        id: call.id.clone(),
                        content: content.to_string(),
                        is_error: false,
                    }
                }
                None => {
                    artifacts
                        .work_entries
                        .push(format!("read_note(\"{page_id}\") -> not found"));
                    brulion_ai::ToolResult {
                        id: call.id.clone(),
                        content: format!("Note not found: {page_id}"),
                        is_error: true,
                    }
                }
            }
        }
        "list_notes" => {
            let limit = variant_int(&call.input, "limit", 40).min(100);
            let res = {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                backend.dispatch("tree.list", json!({}))
            };
            match res {
                Ok(v) => {
                    let mut pages: Vec<Value> = Vec::new();
                    if let Some(folders) = v.get("folders").and_then(Value::as_array) {
                        for f in folders {
                            if let Some(items) = f.get("pages").and_then(Value::as_array) {
                                for p in items {
                                    if pages.len() >= limit {
                                        break;
                                    }
                                    pages.push(json!({
                                        "pageId": p.get("id").and_then(Value::as_str).unwrap_or(""),
                                        "title": p.get("title").and_then(Value::as_str).unwrap_or(""),
                                    }));
                                }
                            }
                        }
                    }
                    artifacts
                        .work_entries
                        .push(format!("list_notes() -> {} pages", pages.len()));
                    brulion_ai::ToolResult {
                        id: call.id.clone(),
                        content: serde_json::to_string(&pages).unwrap_or_else(|_| "[]".to_owned()),
                        is_error: false,
                    }
                }
                Err(e) => brulion_ai::ToolResult {
                    id: call.id.clone(),
                    content: format!("Error listing notes: {e}"),
                    is_error: true,
                },
            }
        }
        "propose_note_edit" => {
            let page_id = variant_str(&call.input, "pageId").trim().to_owned();
            let text_input = |key: &str| match call.input.get(key) {
                Some(Variant::String(text)) => Some(text.as_str()),
                _ => None,
            };
            let old_text = text_input("oldText").filter(|text| !text.is_empty());
            let mut action = variant_str(&call.input, "action").to_ascii_lowercase();
            let title_input = variant_str(&call.input, "title").trim().to_owned();
            let summary = variant_str(&call.input, "summary").trim().to_owned();

            let existing = {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                read_page_record(&mut backend, &page_id)
            };
            if old_text.is_some() {
                action = "edit".to_owned();
            } else if action != "edit" && action != "create" {
                action = if existing.is_some() {
                    "edit".to_owned()
                } else {
                    "create".to_owned()
                };
            }
            if action == "edit" && existing.is_none() {
                return tool_refusal(
                    call,
                    artifacts,
                    format!(
                        "Note not found: {page_id}. Use its pageId from search_notes or list_notes, or action 'create'."
                    ),
                );
            }
            let mut before = existing
                .as_ref()
                .map(|p| p.content.clone())
                .unwrap_or_default();
            let after = if let Some(old) = old_text {
                // A second patch of this turn builds on the first, so both apply in order.
                if let Some(earlier) = artifacts
                    .proposed_changes
                    .iter()
                    .rev()
                    .find(|change| change.page_id == page_id)
                {
                    before.clone_from(&earlier.after);
                }
                let Some(new) = text_input("newText") else {
                    return tool_refusal(
                        call,
                        artifacts,
                        "oldText needs newText (empty to delete the passage).".to_owned(),
                    );
                };
                match patch_note(&before, old, new) {
                    Ok(after) => after,
                    Err(reason) => return tool_refusal(call, artifacts, reason.to_owned()),
                }
            } else {
                // The model has seen at most the first part of a long note (read_note, active
                // page): a whole-note replacement from it would delete the rest.
                if before.chars().count() > MAX_PAGE_CONTEXT_CHARS {
                    return tool_refusal(
                        call,
                        artifacts,
                        format!(
                            "This note is longer than {MAX_PAGE_CONTEXT_CHARS} characters, so replacing it with 'content' could delete text you have not seen. Use 'oldText' and 'newText' to change one passage."
                        ),
                    );
                }
                match text_input("content") {
                    Some(content) => content.to_owned(),
                    None => {
                        return tool_refusal(
                            call,
                            artifacts,
                            "Send either 'content' or 'oldText' and 'newText'.".to_owned(),
                        );
                    }
                }
            };
            let title = if !title_input.is_empty() {
                title_input
            } else if let Some(ref p) = existing {
                p.title.clone()
            } else {
                page_id.clone()
            };
            let (added_lines, removed_lines) = count_line_diff(&before, &after);
            let proposal = AgentProposedChange {
                id: next_art_id("chg"),
                page_id: page_id.clone(),
                title: title.clone(),
                action: action.clone(),
                before,
                after,
                added_lines,
                removed_lines,
                summary: if summary.is_empty() {
                    format!("{action} {title}")
                } else {
                    summary
                },
                status: "pending".to_owned(),
            };
            artifacts.work_entries.push(format!(
                "propose_note_edit(\"{page_id}\", +{added_lines}/-{removed_lines})"
            ));
            let _ = app.emit(
                AI_STREAM_EVENT,
                &AiStreamEventDto {
                    stream_id: stream_id.to_owned(),
                    kind: "proposal".to_owned(),
                    tool_name: Some("propose_note_edit".to_owned()),
                    tool_summary: Some(proposal.summary.clone()),
                    proposal: Some(proposal.clone()),
                    ..AiStreamEventDto::default()
                },
            );
            artifacts.proposed_changes.push(proposal);
            brulion_ai::ToolResult {
                id: call.id.clone(),
                content: "Proposed edit queued for user review and approval.".to_owned(),
                is_error: false,
            }
        }
        "ask_user_question" => {
            let prompt = variant_str(&call.input, "prompt").trim().to_owned();
            let allow_custom = variant_bool(&call.input, "allowCustom", true);
            let mut options = Vec::new();
            if let Some(Variant::List(list)) = call.input.get("options") {
                for (idx, item) in list.iter().enumerate() {
                    if let Variant::Map(m) = item {
                        let label = variant_str(m, "label").trim().to_owned();
                        if label.is_empty() {
                            continue;
                        }
                        let opt_id = {
                            let raw = variant_str(m, "id").trim().to_owned();
                            if raw.is_empty() {
                                format!("opt-{}", idx + 1)
                            } else {
                                raw
                            }
                        };
                        let desc = variant_str(m, "description").trim().to_owned();
                        options.push(AgentQuestionOption {
                            id: opt_id,
                            label,
                            description: (!desc.is_empty()).then_some(desc),
                        });
                    }
                }
            }
            if prompt.is_empty() || options.is_empty() {
                return brulion_ai::ToolResult {
                    id: call.id.clone(),
                    content: "Question requires a non-empty prompt and at least one option."
                        .to_owned(),
                    is_error: true,
                };
            }
            let card = AgentQuestionCard {
                id: next_art_id("q"),
                prompt,
                options,
                allow_custom,
                selected_option_id: None,
                custom_answer: None,
            };
            artifacts
                .work_entries
                .push(format!("ask_user_question(\"{}\")", card.prompt));
            let _ = app.emit(
                AI_STREAM_EVENT,
                &AiStreamEventDto {
                    stream_id: stream_id.to_owned(),
                    kind: "question".to_owned(),
                    tool_name: Some("ask_user_question".to_owned()),
                    tool_summary: Some(card.prompt.clone()),
                    question: Some(card.clone()),
                    ..AiStreamEventDto::default()
                },
            );
            artifacts.question = Some(card);
            brulion_ai::ToolResult {
                id: call.id.clone(),
                content: "Question card presented to the user; awaiting their selection."
                    .to_owned(),
                is_error: false,
            }
        }
        "create_drawing_preview" => {
            let title = variant_str(&call.input, "title").trim().to_owned();
            let raw_svg = variant_str(&call.input, "svg");
            let caption = variant_str(&call.input, "caption").trim().to_owned();
            let Some(clean_svg) = sanitize_drawing_svg(&raw_svg) else {
                return brulion_ai::ToolResult {
                    id: call.id.clone(),
                    content: "SVG rejected: must be safe, self-contained <svg>...</svg> markup without scripts or event handlers.".to_owned(),
                    is_error: true,
                };
            };
            let drawing = AgentDrawingPreview {
                id: next_art_id("drw"),
                title: if title.is_empty() {
                    "Sketch".to_owned()
                } else {
                    title
                },
                svg: clean_svg,
                caption: (!caption.is_empty()).then_some(caption),
            };
            artifacts
                .work_entries
                .push(format!("create_drawing_preview(\"{}\")", drawing.title));
            let _ = app.emit(
                AI_STREAM_EVENT,
                &AiStreamEventDto {
                    stream_id: stream_id.to_owned(),
                    kind: "drawing".to_owned(),
                    tool_name: Some("create_drawing_preview".to_owned()),
                    tool_summary: Some(drawing.title.clone()),
                    drawing: Some(drawing.clone()),
                    ..AiStreamEventDto::default()
                },
            );
            artifacts.drawings.push(drawing);
            brulion_ai::ToolResult {
                id: call.id.clone(),
                content: "Inline SVG drawing card rendered in chat.".to_owned(),
                is_error: false,
            }
        }
        other => brulion_ai::ToolResult {
            id: call.id.clone(),
            content: format!("Unknown tool: {other}"),
            is_error: true,
        },
    }
}

async fn execute_ai_http_stream<R: Runtime>(
    app: &AppHandle<R>,
    stream_id: &str,
    settings: &brulion_ai::Settings,
    call: &brulion_ai::HttpCall,
    timeout_ms: u64,
    cancel: &AtomicBool,
) -> brulion_ai::Response {
    // A streamed answer goes on for as long as it keeps coming: only silence ends it.
    let idle_timeout = (timeout_ms > 0).then(|| Duration::from_millis(timeout_ms));
    let client = match build_ai_http_client(idle_timeout) {
        Ok(c) => c,
        Err(network_error) => {
            return brulion_ai::Response {
                network_error,
                ..brulion_ai::Response::default()
            };
        }
    };
    let method = match reqwest::Method::from_bytes(call.method.as_bytes()) {
        Ok(m) => m,
        Err(e) => {
            return brulion_ai::Response {
                network_error: format!("Invalid HTTP method {}: {e}", call.method),
                ..brulion_ai::Response::default()
            };
        }
    };

    let mut builder = client.request(method, &call.url);
    for (name, value) in &call.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    if !call.body.is_empty() {
        builder = builder.body(call.body.clone());
    }

    let mut resp = match builder.send().await {
        Ok(r) => r,
        Err(err) => {
            if err.is_timeout() {
                return brulion_ai::Response {
                    timed_out: true,
                    network_error: "timeout".to_owned(),
                    ..brulion_ai::Response::default()
                };
            }
            return brulion_ai::Response {
                network_error: err.without_url().to_string(),
                ..brulion_ai::Response::default()
            };
        }
    };

    let status = resp.status().as_u16();
    let mut body = Vec::new();
    let mut reader = brulion_ai::StreamReader::new(&settings.provider);
    let mut prev_text_len = 0usize;
    let mut prev_thoughts_len = 0usize;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return brulion_ai::Response {
                status,
                body,
                network_error: "cancelled".to_owned(),
                timed_out: false,
            };
        }
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if body.len().saturating_add(chunk.len()) > MAX_AI_RESPONSE_BYTES {
                    return brulion_ai::Response {
                        status,
                        body,
                        network_error: "Provider response exceeded maximum size limit".to_owned(),
                        timed_out: false,
                    };
                }
                body.extend_from_slice(&chunk);
                if (200..300).contains(&status) && reader.feed(&chunk) {
                    let partial = reader.partial();
                    if partial.thoughts.len() > prev_thoughts_len {
                        let delta = partial.thoughts[prev_thoughts_len..].to_owned();
                        prev_thoughts_len = partial.thoughts.len();
                        if let Some(rt) = app.try_state::<AiStreamRuntime>() {
                            rt.append_live_delta(stream_id, "", &delta);
                        }
                        let _ = app.emit(
                            AI_STREAM_EVENT,
                            &AiStreamEventDto {
                                stream_id: stream_id.to_owned(),
                                kind: "thinking".to_owned(),
                                thinking: Some(delta),
                                ..AiStreamEventDto::default()
                            },
                        );
                    }
                    if partial.text.len() > prev_text_len {
                        let delta = partial.text[prev_text_len..].to_owned();
                        prev_text_len = partial.text.len();
                        if let Some(rt) = app.try_state::<AiStreamRuntime>() {
                            rt.append_live_delta(stream_id, &delta, "");
                        }
                        let _ = app.emit(
                            AI_STREAM_EVENT,
                            &AiStreamEventDto {
                                stream_id: stream_id.to_owned(),
                                kind: "delta".to_owned(),
                                text: Some(delta),
                                ..AiStreamEventDto::default()
                            },
                        );
                    }
                }
            }
            Ok(None) => break,
            Err(err) => {
                let timed_out = err.is_timeout();
                return brulion_ai::Response {
                    status,
                    body,
                    network_error: if timed_out {
                        "timeout".to_owned()
                    } else {
                        err.without_url().to_string()
                    },
                    timed_out,
                };
            }
        }
    }

    brulion_ai::Response {
        status,
        body,
        network_error: String::new(),
        timed_out: false,
    }
}

/// The answer of one streamed turn. A stream that broke off (a lost connection, silence, the
/// provider's `error` event) is a failed answer that still holds what had been written.
fn read_stream_turn(
    settings: &brulion_ai::Settings,
    response: &brulion_ai::Response,
) -> brulion_ai::Reply {
    let answered = (200..300).contains(&response.status);
    let mut reply = if answered && !response.network_error.is_empty() {
        brulion_ai::Reply {
            error: if response.timed_out {
                format!(
                    "nothing more came for {} minutes",
                    brulion_ai::TIMEOUT_MS / 60_000
                )
            } else {
                format!("the answer was cut off: {}", response.network_error)
            },
            ..brulion_ai::Reply::default()
        }
    } else {
        brulion_ai::read_stream(settings, response)
    };
    if answered && !reply.ok && reply.text.is_empty() {
        let mut reader = brulion_ai::StreamReader::new(&settings.provider);
        reader.feed(&response.body);
        reply.text.clone_from(&reader.partial().text);
        reply.thoughts.clone_from(&reader.partial().thoughts);
    }
    reply
}

/// Streams a chat completion over real Server-Sent Events (`brulion_ai::http_request(..., true)` +
/// `StreamReader`) and runs a bounded multi-turn vault tool-calling loop when `enable_tools` is
/// set, emitting live `brulion://ai-stream` updates.
#[tauri::command]
pub async fn ai_send_message_stream<R: Runtime>(
    app: AppHandle<R>,
    args: AiStreamSendArgs,
    model_override: Option<String>,
) -> Result<AiStreamFinalResultDto, String> {
    let stream_id = if args.stream_id.trim().is_empty() {
        format!("stream-{}", AI_STREAM_SEQ.fetch_add(1, Ordering::Relaxed))
    } else {
        args.stream_id.trim().to_owned()
    };

    let streams = app.state::<AiStreamRuntime>();
    let (_cancel_guard, cancel) = StreamCancelGuard::register(&streams, &stream_id);
    if let Some(tid) = args
        .thread_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        streams.set_live_meta(
            &stream_id,
            tid,
            model_override
                .as_deref()
                .or(args.model_override.as_deref())
                .unwrap_or(""),
        );
    }

    let app_for_ctx = app.clone();
    let active_page_id = args.active_page_id.clone();
    let req_thread_id = args.thread_id.clone();
    let req_preset_id = args.preset_id.clone();
    let req_notes_access = args.notes_access;
    let (cfg, page_ctx, plugin_host_ctx) = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_ctx.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = backend.ai_config();
        let page_ctx = active_page_id
            .as_deref()
            .and_then(|id| read_active_page_context(&mut backend, id));
        let is_locked = backend.is_locked();
        let restricted_mode = backend.is_restricted_mode()
            || app_for_ctx
                .try_state::<crate::extensions_vm::ExtensionsVmRuntime>()
                .is_some_and(|vm| vm.feed().is_restricted());
        let notebook = (!is_locked)
            .then(|| crate::extensions_vm::VmNotebook::of_backend(&backend))
            .flatten();
        let language = format!("{:?}", backend.settings_snapshot().language).to_ascii_lowercase();
        let effective_notes_access = req_notes_access.unwrap_or(true);
        let profile: Option<ResolvedPluginProfileDto> = if !is_locked {
            let mut scope_params = serde_json::Map::new();
            if let Some(tid) = req_thread_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                scope_params.insert("threadId".to_owned(), Value::String(tid.to_owned()));
            }
            if let Some(pid) = req_preset_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                scope_params.insert("presetId".to_owned(), Value::String(pid.to_owned()));
            }
            scope_params.insert(
                "notesAccess".to_owned(),
                Value::Bool(effective_notes_access),
            );
            scope_params.insert("restrictedMode".to_owned(), Value::Bool(restricted_mode));
            backend
                .dispatch("plugins.profile.get", Value::Object(scope_params))
                .ok()
                .and_then(|v| serde_json::from_value::<ResolvedPluginProfileDto>(v).ok())
        } else {
            None
        };
        (
            cfg,
            page_ctx,
            (
                notebook,
                restricted_mode,
                language,
                effective_notes_access,
                profile,
            ),
        )
    })
    .await
    .map_err(|e| format!("AI context task failed: {e}"))?;

    let (notebook, restricted_mode, language, effective_notes_access, resolved_profile) =
        plugin_host_ctx;

    let effective_override = model_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            args.model_override
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let cfg = apply_model_override(&cfg, effective_override);

    let fallback_model = effective_model_for(&cfg);
    let settings = match resolve_provider_settings(&app, &cfg).await {
        Ok(s) => s,
        Err(error) => {
            let _ = app.emit(
                AI_STREAM_EVENT,
                &AiStreamEventDto {
                    stream_id: stream_id.clone(),
                    kind: "error".to_owned(),
                    ok: Some(false),
                    error: Some(error.clone()),
                    ..AiStreamEventDto::default()
                },
            );
            return Ok(AiStreamFinalResultDto {
                ok: false,
                stream_id,
                text: String::new(),
                thinking: String::new(),
                model: fallback_model,
                input_tokens: 0,
                output_tokens: 0,
                work_log: String::new(),
                proposed_changes: Vec::new(),
                question: None,
                drawings: Vec::new(),
                plugin_events: Vec::new(),
                error: Some(error),
            });
        }
    };

    let last_user_prompt = args
        .messages
        .iter()
        .rev()
        .find(|m| m.role.trim() == "user")
        .map(|m| m.text.clone())
        .unwrap_or_default();
    let active_mode = args.mode.clone().unwrap_or_else(|| "notes".to_owned());
    let active_thread_id = args
        .thread_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| stream_id.clone());

    let base_send = AiSendArgs {
        messages: args.messages,
        active_page_id: args.active_page_id.clone(),
        mode: args.mode,
        model_override: effective_override.map(str::to_owned),
    };
    let mut request = match build_chat_request(&cfg, &base_send, page_ctx.as_ref()) {
        Ok(r) => r,
        Err(error) => {
            return Ok(AiStreamFinalResultDto {
                ok: false,
                stream_id,
                text: String::new(),
                thinking: String::new(),
                model: fallback_model,
                input_tokens: 0,
                output_tokens: 0,
                work_log: String::new(),
                proposed_changes: Vec::new(),
                question: None,
                drawings: Vec::new(),
                plugin_events: Vec::new(),
                error: Some(error),
            });
        }
    };
    request.thoughts = true;

    let mut artifacts = ToolArtifacts::default();
    let mut effective_toolsets = resolved_profile
        .as_ref()
        .map(|p| p.effective_toolsets.clone())
        .unwrap_or_default();
    // Apply any explicit request-level `switched_tools` disable (explicit disable always wins).
    for ts in &mut effective_toolsets {
        if let Some(&explicit) = args.switched_tools.get(&ts.key) {
            if !explicit {
                ts.enabled = false;
            } else if ts.locked_reason.is_none() && ts.source != "veto" && ts.source != "device" {
                ts.enabled = true;
            }
        }
    }

    let plugin_tools = if args.enable_tools {
        let (all_tools, pmap) =
            vault_tools_with_plugins(&effective_toolsets, effective_notes_access, false);
        request.tools = all_tools;
        pmap
    } else {
        HashMap::new()
    };

    // Stage 4: collect untrusted-fenced `prompt-sections` + run `agent/pre-step` middleware.
    if let (Some(vm), Some(nb)) = (
        app.try_state::<crate::extensions_vm::ExtensionsVmRuntime>(),
        notebook.as_ref(),
    ) {
        let allowed_prompt_sections: Option<Vec<String>> =
            resolved_profile.as_ref().and_then(|p| {
                let active_pid = p.active_preset_id.as_deref()?;
                p.presets
                    .iter()
                    .find(|pr| pr.id == active_pid)
                    .filter(|pr| !pr.prompt_sections.is_empty())
                    .map(|pr| pr.prompt_sections.clone())
            });
        let sec_input = brulion_wasm_plugins::PromptSectionInput {
            thread_id: active_thread_id.clone(),
            mode: active_mode.clone(),
            project: String::new(),
            active_page: args.active_page_id.clone(),
            notes_access: effective_notes_access,
            language,
        };
        let mut fenced_blocks = Vec::new();
        if let Ok(collected) = vm.collect_prompt_sections_blocking(
            nb,
            None,
            None,
            allowed_prompt_sections,
            sec_input,
            restricted_mode,
        ) {
            let now_ms = current_utc_ms_ai();
            for ev in &collected.events {
                let dto = record_plugin_audit_event(
                    &mut artifacts.work_entries,
                    &mut artifacts.plugin_events,
                    ev,
                    now_ms,
                );
                let _ = app.emit(
                    AI_STREAM_EVENT,
                    &AiStreamEventDto {
                        stream_id: stream_id.clone(),
                        kind: "plugin_audit".to_owned(),
                        tool_summary: Some(dto.summary.clone()),
                        plugin_event: Some(dto),
                        ..AiStreamEventDto::default()
                    },
                );
            }
            for sec in collected.sections {
                if !sec.fenced_markdown.trim().is_empty() {
                    fenced_blocks.push(sec.fenced_markdown);
                }
            }
        }

        let pre_input = brulion_wasm_plugins::AgentPreStepInput {
            thread_id: active_thread_id.clone(),
            turn_id: stream_id.clone(),
            mode: active_mode.clone(),
            notes_access: effective_notes_access,
            user_prompt: last_user_prompt,
            prompt_sections: fenced_blocks.clone(),
            annotations: Vec::new(),
        };
        if let Ok(crate::extensions_vm::MiddlewareRunOutcome::AgentPreStep(pre)) = vm
            .run_middleware_blocking(
                nb,
                None,
                None,
                crate::extensions_vm::MiddlewareRunRequest::AgentPreStep(pre_input),
                restricted_mode,
            )
        {
            let now_ms = current_utc_ms_ai();
            for ev in &pre.events {
                let dto = record_plugin_audit_event(
                    &mut artifacts.work_entries,
                    &mut artifacts.plugin_events,
                    ev,
                    now_ms,
                );
                let _ = app.emit(
                    AI_STREAM_EVENT,
                    &AiStreamEventDto {
                        stream_id: stream_id.clone(),
                        kind: "plugin_audit".to_owned(),
                        tool_summary: Some(dto.summary.clone()),
                        plugin_event: Some(dto),
                        ..AiStreamEventDto::default()
                    },
                );
            }
            fenced_blocks.extend(pre.extra_contexts);
        }

        if !fenced_blocks.is_empty() {
            let mut combined = request.system.clone();
            for block in &fenced_blocks {
                let trimmed = block.trim();
                if !trimmed.is_empty() {
                    combined.push_str("\n\n");
                    combined.push_str(trimmed);
                }
            }
            request.system = truncate_chars(&combined, brulion_ai::MAX_REQUEST_CHARS / 2);
        }
    }

    let plugin_ctx = AiTurnPluginContext {
        notebook: notebook.clone(),
        thread_id: active_thread_id.clone(),
        turn_id: stream_id.clone(),
        mode: active_mode,
        notes_access: effective_notes_access,
        read_only: false,
        restricted_mode,
        plugin_tools,
    };

    let mut accumulated_text = String::new();
    let mut accumulated_thinking = String::new();
    let mut total_in = 0u64;
    let mut total_out = 0u64;
    let mut resolved_model = fallback_model.clone();
    let mut final_error: Option<String> = None;
    let mut continuation_count: u8 = 0;

    for _round in 0..MAX_TOOL_ROUNDS {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let call = match brulion_ai::http_request(&settings, &request, true) {
            Ok(c) => c,
            Err(err) => {
                final_error = Some(err);
                break;
            }
        };
        let timeout_ms = u64::from(call.timeout_ms).min(u64::from(brulion_ai::TIMEOUT_MS));
        let response =
            execute_ai_http_stream(&app, &stream_id, &settings, &call, timeout_ms, &cancel).await;
        if response.network_error == "cancelled" {
            let partial_reply = brulion_ai::read_stream(
                &settings,
                &brulion_ai::Response {
                    network_error: String::new(),
                    ..response
                },
            );
            if !partial_reply.text.is_empty() {
                accumulated_text.push_str(&partial_reply.text);
            }
            if !partial_reply.thoughts.is_empty() {
                accumulated_thinking.push_str(&partial_reply.thoughts);
            }
            break;
        }

        let reply = read_stream_turn(&settings, &response);
        if !reply.model.trim().is_empty() {
            resolved_model = reply.model.clone();
        }
        total_in = total_in.saturating_add(u64::try_from(reply.input_tokens).unwrap_or(0));
        total_out = total_out.saturating_add(u64::try_from(reply.output_tokens).unwrap_or(0));
        if !reply.thoughts.is_empty() {
            if !accumulated_thinking.is_empty() {
                accumulated_thinking.push('\n');
            }
            accumulated_thinking.push_str(&reply.thoughts);
        }
        if !reply.text.is_empty() {
            if !accumulated_text.is_empty() {
                accumulated_text.push_str("\n\n");
            }
            accumulated_text.push_str(&reply.text);
        }
        if !reply.ok {
            final_error = Some(if reply.error.trim().is_empty() {
                "AI request failed".to_owned()
            } else {
                reply.error.clone()
            });
            break;
        }

        if reply.tool_calls.is_empty() || !args.enable_tools {
            // Stage 4: bounded `agent/turn-stopping` continuation check (strictly capped at
            // `MAX_TURN_CONTINUATIONS = 2` and skipped on cancelled/errored turns).
            let cancelled_now = cancel.load(Ordering::Relaxed);
            if !cancelled_now
                && final_error.is_none()
                && continuation_count < brulion_wasm_plugins::MAX_TURN_CONTINUATIONS
                && let (Some(vm), Some(nb)) = (
                    app.try_state::<crate::extensions_vm::ExtensionsVmRuntime>(),
                    notebook.as_ref(),
                )
            {
                let stop_input = brulion_wasm_plugins::AgentTurnStoppingInput {
                    thread_id: active_thread_id.clone(),
                    turn_id: stream_id.clone(),
                    stop_reason: reply.stop_reason.clone(),
                    assistant_text: accumulated_text.clone(),
                    continuation_count,
                    max_continuations: brulion_wasm_plugins::MAX_TURN_CONTINUATIONS,
                    cancelled: cancelled_now,
                    errored: false,
                };
                if let Ok(crate::extensions_vm::MiddlewareRunOutcome::AgentTurnStopping(stop_res)) =
                    vm.run_middleware_blocking(
                        nb,
                        None,
                        None,
                        crate::extensions_vm::MiddlewareRunRequest::AgentTurnStopping(stop_input),
                        restricted_mode,
                    )
                {
                    let now_ms = current_utc_ms_ai();
                    for ev in &stop_res.events {
                        let dto = record_plugin_audit_event(
                            &mut artifacts.work_entries,
                            &mut artifacts.plugin_events,
                            ev,
                            now_ms,
                        );
                        let _ = app.emit(
                            AI_STREAM_EVENT,
                            &AiStreamEventDto {
                                stream_id: stream_id.clone(),
                                kind: "plugin_audit".to_owned(),
                                tool_summary: Some(dto.summary.clone()),
                                plugin_event: Some(dto),
                                ..AiStreamEventDto::default()
                            },
                        );
                    }
                    if stop_res.should_continue
                        && let Some(follow_up) = stop_res.follow_up_prompt
                    {
                        continuation_count = continuation_count.saturating_add(1);
                        request
                            .messages
                            .push(brulion_ai::text_message("assistant", &reply.text));
                        request
                            .messages
                            .push(brulion_ai::text_message("user", &follow_up));
                        continue;
                    }
                }
            }
            break;
        }

        // Append raw assistant tool-calling turn + execute every requested tool locally.
        let mut assistant_msg = brulion_ai::Message {
            role: "assistant".to_owned(),
            content: reply.text.clone(),
            raw: reply.raw.clone(),
            ..brulion_ai::Message::default()
        };
        if assistant_msg.raw.is_empty() {
            assistant_msg.raw = Vec::new();
        }
        request.messages.push(assistant_msg);

        let mut results = Vec::with_capacity(reply.tool_calls.len());
        let mut stop_for_user = false;
        for tc in &reply.tool_calls {
            let tr = execute_vault_tool(&app, &stream_id, tc, &mut artifacts, &plugin_ctx);
            if tc.name == "ask_user_question" {
                stop_for_user = true;
            }
            results.push(tr);
        }
        request.messages.push(brulion_ai::Message {
            role: "user".to_owned(),
            results,
            ..brulion_ai::Message::default()
        });
        if stop_for_user {
            break;
        }
    }

    drop(_cancel_guard);
    let ok = final_error.is_none();
    let _ = app.emit(
        AI_STREAM_EVENT,
        &AiStreamEventDto {
            stream_id: stream_id.clone(),
            kind: if ok { "done" } else { "error" }.to_owned(),
            ok: Some(ok),
            text: Some(accumulated_text.clone()),
            thinking: (!accumulated_thinking.is_empty()).then_some(accumulated_thinking.clone()),
            error: final_error.clone(),
            ..AiStreamEventDto::default()
        },
    );

    Ok(AiStreamFinalResultDto {
        ok,
        stream_id,
        text: accumulated_text,
        thinking: accumulated_thinking,
        model: resolved_model,
        input_tokens: total_in,
        output_tokens: total_out,
        work_log: artifacts.work_entries.join("\n"),
        proposed_changes: artifacts.proposed_changes,
        question: artifacts.question,
        drawings: artifacts.drawings,
        plugin_events: artifacts.plugin_events,
        error: final_error,
    })
}

/// Cancels an in-flight `ai_send_message_stream` session.
#[tauri::command]
pub async fn ai_cancel_stream<R: Runtime>(
    app: AppHandle<R>,
    stream_id: String,
) -> Result<bool, String> {
    let streams = app.state::<AiStreamRuntime>();
    Ok(streams.cancel(stream_id.trim()))
}

// ---------------------------------------------------------------------------
// Applying an Approved Proposed Vault Edit (`ChatChanges`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyProposedChangeArgs {
    pub page_id: String,
    #[serde(default)]
    pub title: String,
    /// `"edit"` or `"create"`
    #[serde(default)]
    pub action: String,
    pub content: String,
    /// The note's text the proposal was made from (its `before`). An edit is written only while
    /// the note still reads as this (`page.write`'s `baseContent`); left out, it is written as is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyProposedChangeResultDto {
    pub ok: bool,
    pub page_id: String,
    pub title: String,
    /// The note changed after the proposal was made: nothing was written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub conflict: bool,
    /// With `conflict`: the note as it is now, to diff the proposal against again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_content: Option<String>,
}

/// Splits a proposed create `page_id` and `title` into `(optional_folder_id, leaf_title)` so a
/// folder prefix such as `"Notes/Summary"` or `"Notes/Summary.md"` creates the note inside
/// `Notes/` rather than dropping the folder prefix.
fn resolve_create_target(page_id: &str, title: &str) -> (Option<String>, String) {
    let norm = page_id
        .trim()
        .replace('\\', "/")
        .trim_matches('/')
        .to_owned();
    let without_md = if norm.to_ascii_lowercase().ends_with(".md") {
        norm[..norm.len() - 3].to_owned()
    } else {
        norm
    };
    if let Some((dir, stem)) = without_md.rsplit_once('/') {
        let clean_dir = dir.trim_matches('/').to_owned();
        let clean_stem = stem.trim().to_owned();
        let leaf = if !clean_stem.is_empty() {
            clean_stem
        } else {
            title.trim().to_owned()
        };
        if !clean_dir.is_empty() {
            return (Some(clean_dir), leaf);
        }
    }
    let clean_title = title.trim();
    if !clean_title.is_empty() {
        (None, clean_title.to_owned())
    } else {
        (None, without_md)
    }
}

fn apply_proposed_change_on_backend(
    backend: &mut AppBackend,
    args: &ApplyProposedChangeArgs,
) -> Result<ApplyProposedChangeResultDto, String> {
    let is_create = args.action.eq_ignore_ascii_case("create");
    let (page_id, title) = if is_create {
        let (folder_id, leaf_title) = resolve_create_target(&args.page_id, &args.title);
        let mut create_params = json!({ "title": leaf_title });
        if let Some(ref folder) = folder_id {
            create_params["folderId"] = Value::String(folder.clone());
        }
        let created = backend
            .dispatch("page.create", create_params)
            .map_err(|e| format!("Failed to create note: {e}"))?;
        let id = created
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let title = created
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        // `page.create` answers with the note already there when only the letter case differs.
        if created.get("existing").and_then(Value::as_bool) == Some(true) {
            return Err(format!("A note already exists: {id}. Nothing was written."));
        }
        backend
            .dispatch(
                "page.write",
                json!({ "pageId": id, "content": args.content, "title": title }),
            )
            .map_err(|e| format!("Failed to write new note: {e}"))?;
        (id, title)
    } else {
        let mut write_params = json!({ "pageId": args.page_id.trim(), "content": args.content });
        if let Some(base) = &args.base_content {
            write_params["baseContent"] = Value::String(base.clone());
        }
        let written = match backend.dispatch("page.write", write_params) {
            Ok(written) => written,
            Err(e) if e.code == "conflict" => {
                let conflict = e
                    .conflict
                    .unwrap_or_else(|| brulion_app_shell::PageConflict {
                        page_id: args.page_id.trim().to_owned(),
                        current_content: String::new(),
                    });
                return Ok(ApplyProposedChangeResultDto {
                    ok: false,
                    page_id: conflict.page_id,
                    title: args.title.clone(),
                    conflict: true,
                    current_content: Some(conflict.current_content),
                });
            }
            Err(e) => return Err(format!("Failed to write note {}: {e}", args.page_id)),
        };
        let id = written
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or(args.page_id.trim())
            .to_owned();
        let title = written
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(&args.title)
            .to_owned();
        (id, title)
    };

    Ok(ApplyProposedChangeResultDto {
        ok: true,
        page_id,
        title,
        conflict: false,
        current_content: None,
    })
}

/// Writes an explicitly approved proposed note edit or creation into the active vault.
#[tauri::command]
pub async fn ai_apply_proposed_change<R: Runtime>(
    app: AppHandle<R>,
    args: ApplyProposedChangeArgs,
) -> Result<ApplyProposedChangeResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_work.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        let res = apply_proposed_change_on_backend(&mut backend, &args)?;

        for ev in backend.drain_events() {
            let _ = app_for_work.emit(crate::rpc::SHELL_EVENT, &ev);
        }

        Ok(res)
    })
    .await
    .map_err(|e| format!("Apply proposed change task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// AI Response Report Generator (`brulion-aireport`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiBuildReportArgs {
    pub reason: String,
    #[serde(default)]
    pub comment: String,
    pub response: String,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub place_code: String,
    #[serde(default)]
    pub model_override: String,
    #[serde(default)]
    pub email_address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiReportReasonDto {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiBuildReportResultDto {
    pub title: String,
    pub body: String,
    pub github_url: String,
    pub mailto_url: String,
    pub cut: bool,
    pub model_label: String,
    pub where_label: String,
    pub reasons: Vec<AiReportReasonDto>,
}

/// Pure helper powered by [`brulion_aireport::report`] that builds an AI response abuse/quality
/// report (Markdown preview + length-fitted GitHub issue and `mailto:` links).
pub fn build_ai_report_payload(
    cfg: &PersistedAiConfig,
    args: &AiBuildReportArgs,
) -> AiBuildReportResultDto {
    let reason = brulion_aireport::report::reason_from_id(&args.reason).unwrap_or_default();
    let where_label = brulion_aireport::report::place(if args.place_code.trim().is_empty() {
        "chat"
    } else {
        args.place_code.trim()
    });
    let settings = brulion_ai::Settings {
        provider: cfg.provider.as_str().to_owned(),
        api_key: String::new(),
        model: effective_model_for(cfg),
        base_url: String::new(),
        browser: false,
    };
    let model_label = if !args.model_override.trim().is_empty() {
        args.model_override.trim().to_owned()
    } else {
        brulion_aireport::report::model_description(&settings)
    };
    let report = brulion_aireport::report::Report {
        reason,
        comment: args.comment.clone(),
        response: args.response.clone(),
        question: args.question.clone(),
        where_: where_label.clone(),
        model: model_label.clone(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        device: format!("{}, {}", std::env::consts::OS, std::env::consts::ARCH),
    };
    let gh =
        brulion_aireport::report::issue_link(&report, brulion_aireport::report::MAX_LINK_LENGTH);
    let email_addr = if args.email_address.trim().is_empty() {
        "security@brulion.app"
    } else {
        args.email_address.trim()
    };
    let mail = brulion_aireport::report::email_link(
        &report,
        email_addr,
        brulion_aireport::report::MAX_LINK_LENGTH,
    );
    let reasons = brulion_aireport::report::reasons()
        .into_iter()
        .map(|r| AiReportReasonDto {
            id: brulion_aireport::report::reason_id(r).to_owned(),
            label: brulion_aireport::report::reason_text(r).to_owned(),
        })
        .collect();

    AiBuildReportResultDto {
        title: gh.title,
        body: gh.body,
        github_url: gh.url.to_encoded(),
        mailto_url: mail.url.to_encoded(),
        cut: gh.cut,
        model_label,
        where_label,
        reasons,
    }
}

/// Builds an AI response report via [`brulion_aireport`] for `ShellAiReportDialog`.
#[tauri::command]
pub async fn ai_build_report<R: Runtime>(
    app: AppHandle<R>,
    args: AiBuildReportArgs,
) -> Result<AiBuildReportResultDto, String> {
    let cfg = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.ai_config()
    };
    Ok(build_ai_report_payload(&cfg, &args))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_config_dto_redacts_api_key_and_preserves_secret_on_update() {
        let initial = PersistedAiConfig {
            provider: AiProviderKind::Anthropic,
            base_url: String::new(),
            model: "claude-sonnet-4-5".to_owned(),
            api_key: "sk-ant-secret-token-123".to_owned(),
            system_prompt: "Be helpful.".to_owned(),
            ..PersistedAiConfig::default()
        };

        let dto = AiConfigDto::from(&initial);
        assert!(dto.has_api_key);
        assert_eq!(dto.effective_model, "claude-sonnet-4-5");
        let json = serde_json::to_string(&dto).unwrap();
        assert!(json.contains("\"hasApiKey\":true"), "{json}");
        assert!(!json.contains("sk-ant-secret-token-123"), "{json}");
        assert!(!json.contains("\"apiKey\""), "{json}");

        // `SaveAiConfigArgs` Debug implementation must never leak plaintext keys.
        let save_args = SaveAiConfigArgs {
            provider: AiProviderKind::Anthropic,
            base_url: String::new(),
            model: "claude-sonnet-4-5".to_owned(),
            api_key: Some("sk-ant-very-secret".to_owned()),
            clear_api_key: false,
            system_prompt: String::new(),
            ..SaveAiConfigArgs::default()
        };
        let debug_args = format!("{save_args:?}");
        assert!(!debug_args.contains("sk-ant-very-secret"), "{debug_args}");
        assert!(
            debug_args.contains("has_api_key_input: true"),
            "{debug_args}"
        );

        // Updating model/prompt with `api_key: None` preserves the stored key.
        let updated = merge_ai_config(
            &initial,
            SaveAiConfigArgs {
                provider: AiProviderKind::Anthropic,
                base_url: String::new(),
                model: "claude-opus-5-5".to_owned(),
                api_key: None,
                clear_api_key: false,
                system_prompt: "Reply in Polish.".to_owned(),
                ..SaveAiConfigArgs::default()
            },
        );
        assert_eq!(updated.model, "claude-opus-5-5");
        assert_eq!(updated.system_prompt, "Reply in Polish.");
        assert_eq!(updated.api_key, "sk-ant-secret-token-123");
        assert!(AiConfigDto::from(&updated).has_api_key);

        // Blank or whitespace-only `api_key` without `clear_api_key` also preserves the stored key.
        let updated_blank = merge_ai_config(
            &updated,
            SaveAiConfigArgs {
                provider: AiProviderKind::Anthropic,
                base_url: String::new(),
                model: String::new(),
                api_key: Some("   ".to_owned()),
                clear_api_key: false,
                system_prompt: String::new(),
                ..SaveAiConfigArgs::default()
            },
        );
        assert_eq!(updated_blank.api_key, "sk-ant-secret-token-123");
        assert_eq!(
            AiConfigDto::from(&updated_blank).effective_model,
            brulion_ai::default_model("anthropic")
        );

        // Providing a new key rotates it (trimming accidental surrounding spaces).
        let rotated = merge_ai_config(
            &updated_blank,
            SaveAiConfigArgs {
                provider: AiProviderKind::Anthropic,
                base_url: String::new(),
                model: "claude-sonnet-4-5".to_owned(),
                api_key: Some(" sk-ant-rotated-456 ".to_owned()),
                clear_api_key: false,
                system_prompt: String::new(),
                ..SaveAiConfigArgs::default()
            },
        );
        assert_eq!(rotated.api_key, "sk-ant-rotated-456");

        // Explicit `clear_api_key: true` clears the stored key even if `api_key` is provided.
        let cleared = merge_ai_config(
            &rotated,
            SaveAiConfigArgs {
                provider: AiProviderKind::Anthropic,
                base_url: String::new(),
                model: "claude-sonnet-4-5".to_owned(),
                api_key: Some("ignored-when-clearing".to_owned()),
                clear_api_key: true,
                system_prompt: String::new(),
                ..SaveAiConfigArgs::default()
            },
        );
        assert!(cleared.api_key.is_empty());
        assert!(!AiConfigDto::from(&cleared).has_api_key);
    }

    #[test]
    fn build_ai_settings_and_http_request_cover_anthropic_openai_ollama_and_url_hygiene() {
        // Anthropic default endpoint + headers.
        let anthropic_cfg = PersistedAiConfig {
            provider: AiProviderKind::Anthropic,
            base_url: String::new(),
            model: "claude-sonnet-4-5".to_owned(),
            api_key: "sk-ant-test-key".to_owned(),
            system_prompt: "Answer concisely.".to_owned(),
            ..PersistedAiConfig::default()
        };
        let anthropic_settings = build_ai_settings(&anthropic_cfg).unwrap();
        let req = brulion_ai::Request {
            system: "Answer concisely.".to_owned(),
            messages: vec![brulion_ai::text_message("user", "Summarize today")],
            max_tokens: 256,
            ..brulion_ai::Request::default()
        };
        let call = brulion_ai::http_request(&anthropic_settings, &req, false).unwrap();
        assert_eq!(call.method, "POST");
        assert_eq!(call.url, "https://api.anthropic.com/v1/messages");
        assert_eq!(call.header("x-api-key"), "sk-ant-test-key");
        assert!(!call.header("anthropic-version").is_empty());
        assert_eq!(call.header("content-type"), "application/json");
        let body: Value = serde_json::from_slice(&call.body).unwrap();
        assert_eq!(body["model"], "claude-sonnet-4-5");
        assert_eq!(body["max_tokens"], 256);
        assert_eq!(body["system"], "Answer concisely.");
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["messages"][0]["content"], "Summarize today");

        // OpenAI-compatible (OpenRouter) with bearer token.
        let openrouter_cfg = PersistedAiConfig {
            provider: AiProviderKind::Openai,
            base_url: "https://openrouter.ai/api/v1/".to_owned(),
            model: "openai/gpt-4o-mini".to_owned(),
            api_key: "sk-or-test-key".to_owned(),
            system_prompt: String::new(),
            ..PersistedAiConfig::default()
        };
        let or_settings = build_ai_settings(&openrouter_cfg).unwrap();
        let or_call = brulion_ai::http_request(&or_settings, &req, false).unwrap();
        assert_eq!(or_call.method, "POST");
        assert_eq!(or_call.url, "https://openrouter.ai/api/v1/chat/completions");
        assert_eq!(or_call.header("authorization"), "Bearer sk-or-test-key");
        let or_body: Value = serde_json::from_slice(&or_call.body).unwrap();
        assert_eq!(or_body["model"], "openai/gpt-4o-mini");
        assert_eq!(or_body["messages"][0]["role"], "system");
        assert_eq!(or_body["messages"][1]["role"], "user");

        // Local Ollama (OpenAI-compatible) without an API key.
        let ollama_cfg = PersistedAiConfig {
            provider: AiProviderKind::Openai,
            base_url: "http://localhost:11434/v1".to_owned(),
            model: "llama3.2".to_owned(),
            api_key: String::new(),
            system_prompt: String::new(),
            ..PersistedAiConfig::default()
        };
        let ollama_settings = build_ai_settings(&ollama_cfg).unwrap();
        let ollama_call = brulion_ai::http_request(&ollama_settings, &req, false).unwrap();
        assert_eq!(
            ollama_call.url,
            "http://localhost:11434/v1/chat/completions"
        );
        assert!(!ollama_call.has_header("authorization"));

        // Unsafe URL schemes and invalid configurations are rejected.
        for bad_url in [
            "file:///etc/passwd",
            "ftp://example.com/v1",
            "javascript:alert(1)",
            "data:text/plain,hi",
            "not-a-valid-url",
            "https://",
        ] {
            assert!(
                validate_base_url(bad_url).is_err(),
                "should reject base_url {bad_url:?}"
            );
            let bad_cfg = PersistedAiConfig {
                base_url: bad_url.to_owned(),
                ..ollama_cfg.clone()
            };
            assert!(build_ai_settings(&bad_cfg).is_err());
        }

        // Disabled provider, Anthropic without key+baseUrl, and OpenAI without model fail checks.
        assert!(build_ai_settings(&PersistedAiConfig::default()).is_err());
        assert!(
            build_ai_settings(&PersistedAiConfig {
                provider: AiProviderKind::Anthropic,
                ..PersistedAiConfig::default()
            })
            .is_err()
        );
        assert!(
            build_ai_settings(&PersistedAiConfig {
                provider: AiProviderKind::Openai,
                base_url: "http://localhost:11434/v1".to_owned(),
                model: String::new(),
                ..PersistedAiConfig::default()
            })
            .is_err()
        );
    }

    #[test]
    fn read_reply_parses_anthropic_openai_and_error_responses() {
        let anthropic_settings = brulion_ai::Settings {
            provider: "anthropic".to_owned(),
            api_key: "sk-ant-test".to_owned(),
            model: "claude-sonnet-4-5".to_owned(),
            base_url: String::new(),
            browser: false,
        };
        let anthropic_ok = brulion_ai::Response::new(
            200,
            serde_json::to_vec(&json!({
                "model": "claude-sonnet-4-5",
                "stop_reason": "end_turn",
                "content": [{ "type": "text", "text": "Here is your summary." }],
                "usage": { "input_tokens": 120, "output_tokens": 45 }
            }))
            .unwrap(),
        );
        let parsed_anthropic = reply_to_send_result(
            &brulion_ai::read_reply(&anthropic_settings, &anthropic_ok),
            "claude-sonnet-4-5",
        );
        assert!(parsed_anthropic.ok);
        assert_eq!(parsed_anthropic.text, "Here is your summary.");
        assert_eq!(parsed_anthropic.model, "claude-sonnet-4-5");
        assert_eq!(parsed_anthropic.input_tokens, 120);
        assert_eq!(parsed_anthropic.output_tokens, 45);
        assert!(parsed_anthropic.error.is_none());

        let anthropic_401 = brulion_ai::Response::new(
            401,
            serde_json::to_vec(&json!({
                "type": "error",
                "error": { "type": "authentication_error", "message": "invalid x-api-key" }
            }))
            .unwrap(),
        );
        let parsed_401 = reply_to_send_result(
            &brulion_ai::read_reply(&anthropic_settings, &anthropic_401),
            "claude-sonnet-4-5",
        );
        assert!(!parsed_401.ok);
        let err_401 = parsed_401.error.unwrap();
        assert!(err_401.contains("401"), "{err_401}");
        assert!(err_401.contains("invalid x-api-key"), "{err_401}");

        let openai_settings = brulion_ai::Settings {
            provider: "openai".to_owned(),
            api_key: String::new(),
            model: "llama3.2".to_owned(),
            base_url: "http://localhost:11434/v1".to_owned(),
            browser: false,
        };
        let openai_ok = brulion_ai::Response::new(
            200,
            serde_json::to_vec(&json!({
                "model": "llama3.2",
                "choices": [{
                    "index": 0,
                    "message": { "role": "assistant", "content": "OK from local Ollama." },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 50, "completion_tokens": 9 }
            }))
            .unwrap(),
        );
        let parsed_openai = reply_to_send_result(
            &brulion_ai::read_reply(&openai_settings, &openai_ok),
            "llama3.2",
        );
        assert!(parsed_openai.ok);
        assert_eq!(parsed_openai.text, "OK from local Ollama.");
        assert_eq!(parsed_openai.model, "llama3.2");
        assert_eq!(parsed_openai.input_tokens, 50);
        assert_eq!(parsed_openai.output_tokens, 9);
        assert!(parsed_openai.error.is_none());

        let openai_429 = brulion_ai::Response::new(
            429,
            serde_json::to_vec(&json!({
                "error": { "message": "Rate limit exceeded" }
            }))
            .unwrap(),
        );
        let parsed_429 = reply_to_send_result(
            &brulion_ai::read_reply(&openai_settings, &openai_429),
            "llama3.2",
        );
        assert!(!parsed_429.ok);
        let err_429 = parsed_429.error.unwrap();
        assert!(err_429.contains("429"), "{err_429}");
        assert!(err_429.contains("Rate limit exceeded"), "{err_429}");

        let timed_out = brulion_ai::Response {
            timed_out: true,
            network_error: "timeout".to_owned(),
            ..brulion_ai::Response::default()
        };
        let parsed_timeout = reply_to_send_result(
            &brulion_ai::read_reply(&openai_settings, &timed_out),
            "llama3.2",
        );
        assert!(!parsed_timeout.ok);
        assert!(parsed_timeout.error.is_some());
    }

    #[test]
    fn context_truncation_and_system_prompt_assembly_bound_active_note() {
        let short = "Zażółć gęślą jaźń";
        assert_eq!(truncate_chars(short, 100), short);

        // Multi-byte UTF-8 truncation must cut on char boundaries without panicking.
        let long_note = "zażółć ".repeat(2_000);
        assert!(long_note.chars().count() > MAX_PAGE_CONTEXT_CHARS);
        let page = ActivePageContext {
            page_id: "notes/plan.md".to_owned(),
            title: "Plan tygodnia".to_owned(),
            content: long_note,
        };
        let prompt = build_system_prompt("Respond in Polish.", Some("plan"), Some(&page));
        assert!(prompt.contains("Respond in Polish."));
        assert!(prompt.contains("Mode: planning."));
        assert!(prompt.contains("Title: Plan tygodnia"));
        assert!(prompt.contains("Path: notes/plan.md"));
        assert!(prompt.contains("…[truncated]"));
        assert!(prompt.chars().count() < MAX_PAGE_CONTEXT_CHARS + 512);

        // Chat request drops leading assistant messages and merges consecutive same-role turns.
        let cfg = PersistedAiConfig {
            provider: AiProviderKind::Anthropic,
            api_key: "sk-ant-test".to_owned(),
            system_prompt: "Custom prompt.".to_owned(),
            ..PersistedAiConfig::default()
        };
        let args = AiSendArgs {
            messages: vec![
                AiChatMessageInput {
                    role: "assistant".to_owned(),
                    text: "Stale greeting".to_owned(),
                },
                AiChatMessageInput {
                    role: "user".to_owned(),
                    text: "First part".to_owned(),
                },
                AiChatMessageInput {
                    role: "user".to_owned(),
                    text: "Second part".to_owned(),
                },
                AiChatMessageInput {
                    role: "assistant".to_owned(),
                    text: "Got it".to_owned(),
                },
                AiChatMessageInput {
                    role: "user".to_owned(),
                    text: "Summarize my plan".to_owned(),
                },
            ],
            active_page_id: Some("notes/plan.md".to_owned()),
            mode: Some("notes".to_owned()),
            model_override: None,
        };
        let req = build_chat_request(&cfg, &args, Some(&page)).unwrap();
        assert_eq!(req.messages.len(), 3);
        assert_eq!(req.messages[0].role, "user");
        assert_eq!(req.messages[0].content, "First part\n\nSecond part");
        assert_eq!(req.messages[1].role, "assistant");
        assert_eq!(req.messages[2].role, "user");
        assert_eq!(req.messages[2].content, "Summarize my plan");
        assert!(req.system.contains("Custom prompt."));
        assert!(req.system.contains("Plan tygodnia"));

        // Assistant-only or empty history is rejected cleanly.
        let bad_args = AiSendArgs {
            messages: vec![AiChatMessageInput {
                role: "assistant".to_owned(),
                text: "Only assistant".to_owned(),
            }],
            active_page_id: None,
            mode: None,
            model_override: None,
        };
        assert!(build_chat_request(&cfg, &bad_args, None).is_err());
    }

    #[test]
    fn backend_persists_ai_config_and_extracts_active_page_context() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let vault_dir = tmp.path().join("Brulion");

        {
            let mut backend = AppBackend::with_state_path_and_default_vault(
                Some(state_path.clone()),
                Some(vault_dir.clone()),
            );
            assert_eq!(backend.ai_config().provider, AiProviderKind::None);

            backend.set_ai_config_persisted(PersistedAiConfig {
                provider: AiProviderKind::Anthropic,
                base_url: "https://api.anthropic.com/".to_owned(),
                model: "claude-sonnet-4-5".to_owned(),
                api_key: "sk-ant-persisted-key".to_owned(),
                system_prompt: "Concise.".to_owned(),
                ..PersistedAiConfig::default()
            });

            let journal_val = backend.dispatch("journal.list", json!({})).unwrap();
            let page_id = journal_val["days"][0]["pageId"]
                .as_str()
                .unwrap()
                .to_owned();
            let ctx = read_active_page_context(&mut backend, &page_id).unwrap();
            assert_eq!(ctx.page_id, page_id);
            assert!(ctx.content.contains("Brulion"));
            assert!(read_active_page_context(&mut backend, "").is_none());
            assert!(read_active_page_context(&mut backend, "nonexistent/page.md").is_none());
        }

        let restarted =
            AppBackend::with_state_path_and_default_vault(Some(state_path), Some(vault_dir));
        let reloaded = restarted.ai_config();
        assert_eq!(reloaded.provider, AiProviderKind::Anthropic);
        assert_eq!(reloaded.base_url, "https://api.anthropic.com");
        assert_eq!(reloaded.model, "claude-sonnet-4-5");
        assert_eq!(reloaded.api_key, "sk-ant-persisted-key");
        assert_eq!(reloaded.system_prompt, "Concise.");
    }

    #[test]
    fn vault_tools_svg_sanitizer_diff_and_aireport_work() {
        let tools = vault_tools();
        assert_eq!(tools.len(), 6);
        assert!(tools.iter().any(|t| t.name == "search_notes"));
        assert!(tools.iter().any(|t| t.name == "propose_note_edit"));
        assert!(tools.iter().any(|t| t.name == "ask_user_question"));
        assert!(tools.iter().any(|t| t.name == "create_drawing_preview"));

        assert_eq!(count_line_diff("a\nb\nc", "a\nx\nc\nd"), (2, 1));
        assert!(
            sanitize_drawing_svg("<svg viewBox='0 0 10 10'><circle cx='5' cy='5' r='4'/></svg>")
                .is_some()
        );
        assert!(sanitize_drawing_svg("<svg><script>alert(1)</script></svg>").is_none());
        assert!(sanitize_drawing_svg("<svg onload='evil()'></svg>").is_none());

        let cfg = PersistedAiConfig {
            provider: AiProviderKind::Local,
            local_model_id: "lfm3-vl-2b".to_owned(),
            ..PersistedAiConfig::default()
        };
        let report = build_ai_report_payload(
            &cfg,
            &AiBuildReportArgs {
                reason: "misleading".to_owned(),
                comment: "Wrong date".to_owned(),
                response: "The year is 1999.".to_owned(),
                question: "What year is it?".to_owned(),
                place_code: "chat".to_owned(),
                model_override: String::new(),
                email_address: String::new(),
            },
        );
        assert_eq!(report.reasons.len(), 6);
        assert!(report.title.contains("False or misleading"));
        assert!(report.model_label.contains("LFM3-VL 2B"));
        assert!(
            report
                .github_url
                .starts_with("https://github.com/janusz-bit/brulion/issues/new?")
        );
        assert!(
            report
                .mailto_url
                .starts_with("mailto:security@brulion.app?")
        );
    }

    #[test]
    fn tool_result_stream_event_emits_ok_summary_and_error() {
        let ok_res = brulion_ai::ToolResult {
            id: "call_1".to_owned(),
            content: r#"[{"pageId":"Plan.md"}]"#.to_owned(),
            is_error: false,
        };
        let ok_ev = tool_result_stream_event(
            "stream-1",
            "search_notes",
            &ok_res,
            Some("search_notes(\"plan\") -> 1 hits"),
        );
        assert_eq!(ok_ev.kind, "tool_result");
        assert_eq!(ok_ev.ok, Some(true));
        assert_eq!(ok_ev.tool_name.as_deref(), Some("search_notes"));
        assert_eq!(
            ok_ev.tool_summary.as_deref(),
            Some("search_notes(\"plan\") -> 1 hits")
        );
        assert!(ok_ev.error.is_none());

        let err_res = brulion_ai::ToolResult {
            id: "call_2".to_owned(),
            content: "Note not found: missing.md".to_owned(),
            is_error: true,
        };
        let err_ev = tool_result_stream_event("stream-1", "read_note", &err_res, None);
        assert_eq!(err_ev.kind, "tool_result");
        assert_eq!(err_ev.ok, Some(false));
        assert_eq!(err_ev.tool_name.as_deref(), Some("read_note"));
        assert_eq!(err_ev.error.as_deref(), Some("Note not found: missing.md"));
        assert_eq!(
            err_ev.tool_summary.as_deref(),
            Some("Note not found: missing.md")
        );
    }

    #[test]
    fn sanitize_drawing_svg_blocks_xss_vectors_and_allows_clean_svg() {
        let clean = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 40'><defs><linearGradient id='g1'><stop offset='0%' stop-color='#fff'/></linearGradient></defs><rect x='0' y='0' width='100' height='40' fill='url(#g1)'/><text x='10' y='25'>OK</text></svg>";
        assert!(sanitize_drawing_svg(clean).is_some());

        for evil in [
            "<svg><script>alert(1)</script></svg>",
            "<svg><SCRIPT>alert(1)</SCRIPT></svg>",
            "<svg><foreignObject><body><img src=x onerror=alert(1)></body></foreignObject></svg>",
            "<svg><animate attributeName='href' values='javascript:alert(1)'/></svg>",
            "<svg><animateTransform onbegin='alert(1)'/></svg>",
            "<svg><set attributeName='onmouseover' to='alert(1)'/></svg>",
            "<svg><iframe src='https://evil.test'></iframe></svg>",
            "<svg><object data='javascript:alert(1)'></object></svg>",
            "<svg><embed src='data:text/html,<script>alert(1)</script>'/></svg>",
            "<svg ONCLICK = 'alert(1)'><rect/></svg>",
            "<svg><rect onpointerenter\t=\n\"alert(1)\"/></svg>",
            "<svg><rect onfocus='alert(1)'/></svg>",
            "<svg><a href='javascript:alert(1)'><rect/></a></svg>",
            "<svg><a xlink:href='java&#x09;script:alert(1)'><rect/></a></svg>",
            "<svg><g href='data:text/html,evil'></g></svg>",
            "<svg><style>@import url(https://evil.test/x.css);</style></svg>",
            "<svg><rect style='background:url(javascript:alert(1))'/></svg>",
        ] {
            assert!(
                sanitize_drawing_svg(evil).is_none(),
                "expected SVG sanitizer to reject: {evil}"
            );
        }
    }

    #[test]
    fn read_page_record_distinguishes_empty_existing_note_from_missing_and_create_preserves_folder()
    {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let vault_dir = tmp.path().join("Brulion");
        let mut backend = AppBackend::with_state_path_and_default_vault(
            Some(state_path),
            Some(vault_dir.clone()),
        );

        // Create an existing empty note inside a folder via apply_proposed_change_on_backend.
        let created = apply_proposed_change_on_backend(
            &mut backend,
            &ApplyProposedChangeArgs {
                page_id: "Notes/Summary".to_owned(),
                title: "Summary".to_owned(),
                action: "create".to_owned(),
                content: String::new(),
                base_content: None,
            },
        )
        .expect("create empty note in Notes/");
        assert_eq!(created.page_id, "Notes/Summary.md");
        assert!(vault_dir.join("Notes").join("Summary.md").is_file());

        // Existing empty note returns Some with empty content; missing note returns None.
        let rec = read_page_record(&mut backend, "Notes/Summary.md")
            .expect("empty existing note must be found");
        assert_eq!(rec.content, "");
        assert!(read_page_record(&mut backend, "Notes/DoesNotExist.md").is_none());
    }

    #[test]
    fn apply_proposed_edit_refuses_a_note_changed_since_the_proposal() {
        let tmp = tempfile::tempdir().unwrap();
        let state_path = tmp.path().join("config").join("shell-state.json");
        let vault_dir = tmp.path().join("Brulion");
        let mut backend = AppBackend::with_state_path_and_default_vault(
            Some(state_path),
            Some(vault_dir.clone()),
        );
        let created = apply_proposed_change_on_backend(
            &mut backend,
            &ApplyProposedChangeArgs {
                page_id: "Zakupy".to_owned(),
                title: "Zakupy".to_owned(),
                action: "create".to_owned(),
                content: "- jabłka\r\n".to_owned(),
                base_content: None,
            },
        )
        .expect("create the note");
        let file = vault_dir.join(&created.page_id);
        // The proposal is made from the note as it is now...
        let before = read_page_record(&mut backend, &created.page_id)
            .expect("note")
            .content;
        // ...and the user types into it before applying.
        let typed = "- jabłka\r\n- żółty ser (dopisane później)\r\n";
        backend
            .dispatch(
                "page.write",
                json!({ "pageId": created.page_id, "content": typed }),
            )
            .expect("user edit");

        let res = apply_proposed_change_on_backend(
            &mut backend,
            &ApplyProposedChangeArgs {
                page_id: created.page_id.clone(),
                title: "Zakupy".to_owned(),
                action: "edit".to_owned(),
                content: "- jabłka\r\n- gruszki\r\n".to_owned(),
                base_content: Some(before.clone()),
            },
        )
        .expect("a conflict is a result, not an error");
        assert!(!res.ok);
        assert!(res.conflict);
        assert_eq!(res.current_content.as_deref(), Some(typed));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), typed);

        // Applied against the note as it is now, the edit is written.
        let res = apply_proposed_change_on_backend(
            &mut backend,
            &ApplyProposedChangeArgs {
                page_id: created.page_id.clone(),
                title: "Zakupy".to_owned(),
                action: "edit".to_owned(),
                content: "- jabłka\r\n- gruszki\r\n".to_owned(),
                base_content: Some(typed.to_owned()),
            },
        )
        .expect("apply");
        assert!(res.ok && !res.conflict);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "- jabłka\r\n- gruszki\r\n"
        );
    }

    #[test]
    fn stream_cancel_guard_cleans_up_on_drop_and_model_override_applies() {
        let runtime = AiStreamRuntime::default();
        {
            let (_guard, flag) = StreamCancelGuard::register(&runtime, "stream-guard-1");
            assert!(runtime.contains("stream-guard-1"));
            assert!(!flag.load(Ordering::Relaxed));
            assert!(runtime.cancel("stream-guard-1"));
            assert!(flag.load(Ordering::Relaxed));
        }
        assert!(
            !runtime.contains("stream-guard-1"),
            "StreamCancelGuard must remove cancel entry on Drop"
        );

        let cloud_cfg = PersistedAiConfig {
            provider: AiProviderKind::Anthropic,
            model: "claude-sonnet-4-5".to_owned(),
            api_key: "sk-ant-test".to_owned(),
            ..PersistedAiConfig::default()
        };
        let overridden = apply_model_override(&cloud_cfg, Some("claude-opus-4-6"));
        assert_eq!(effective_model_for(&overridden), "claude-opus-4-6");
        let unchanged = apply_model_override(&cloud_cfg, None);
        assert_eq!(effective_model_for(&unchanged), "claude-sonnet-4-5");

        let local_cfg = PersistedAiConfig {
            provider: AiProviderKind::Local,
            local_model_id: "default-local".to_owned(),
            ..PersistedAiConfig::default()
        };
        let local_over = apply_model_override(&local_cfg, Some("qwen3-8b"));
        assert_eq!(effective_model_for(&local_over), "qwen3-8b");
    }

    #[test]
    fn ai_stream_send_args_deserializes_model_override_and_ollama_tools_roundtrip() {
        // Verify camelCase `modelOverride` + `enableTools` deserialization.
        let args: AiStreamSendArgs = serde_json::from_value(json!({
            "streamId": "stream-ollama-1",
            "messages": [{ "role": "user", "text": "Znajdź notatki o projekcie" }],
            "modelOverride": "lfm3:1.7b-bf16",
            "enableTools": true
        }))
        .expect("deserialize AiStreamSendArgs with modelOverride");
        assert_eq!(args.stream_id, "stream-ollama-1");
        assert_eq!(args.model_override.as_deref(), Some("lfm3:1.7b-bf16"));
        assert!(args.enable_tools);
        assert_eq!(args.messages.len(), 1);

        // Verify `alias = "model"` works when only `model` is sent.
        let alias_args: AiStreamSendArgs = serde_json::from_value(json!({
            "streamId": "stream-ollama-2",
            "messages": [{ "role": "user", "text": "Hej" }],
            "model": "lfm3:1.7b-bf16",
            "enableTools": true
        }))
        .expect("deserialize AiStreamSendArgs with model alias");
        assert_eq!(alias_args.model_override.as_deref(), Some("lfm3:1.7b-bf16"));

        // Verify Ollama OpenAI-compatible streaming request attaches all vault tools.
        let base_cfg = PersistedAiConfig {
            provider: AiProviderKind::Openai,
            base_url: "http://127.0.0.1:11434/v1".to_owned(),
            model: "default-model".to_owned(),
            api_key: String::new(),
            system_prompt: String::new(),
            ..PersistedAiConfig::default()
        };
        let effective_cfg = apply_model_override(&base_cfg, args.model_override.as_deref());
        let settings = build_ai_settings(&effective_cfg).expect("ollama settings");
        let base_send = AiSendArgs {
            messages: args.messages.clone(),
            active_page_id: args.active_page_id.clone(),
            mode: args.mode.clone(),
            model_override: args.model_override.clone(),
        };
        let mut req = build_chat_request(&effective_cfg, &base_send, None).expect("chat request");
        req.thoughts = true;
        if args.enable_tools {
            req.tools = vault_tools();
        }
        let call = brulion_ai::http_request(&settings, &req, true).expect("streaming http_request");
        assert_eq!(call.url, "http://127.0.0.1:11434/v1/chat/completions");
        let body: Value = serde_json::from_slice(&call.body).expect("json body");
        assert_eq!(body["model"], "lfm3:1.7b-bf16");
        assert_eq!(body["stream"], true);
        let tools_arr = body["tools"]
            .as_array()
            .expect("tools attached to Ollama request");
        assert_eq!(tools_arr.len(), vault_tools().len());
        let tool_names: Vec<&str> = tools_arr
            .iter()
            .filter_map(|t| t["function"]["name"].as_str())
            .collect();
        assert!(tool_names.contains(&"search_notes"));
        assert!(tool_names.contains(&"read_note"));
        assert!(tool_names.contains(&"list_notes"));
        assert!(tool_names.contains(&"propose_note_edit"));

        // Verify Ollama SSE streaming `delta.tool_calls` (single chunk, no `index`, complete
        // arguments) parses reliably and round-trips into the follow-up tool-result request.
        let ollama_sse = concat!(
            "data: {\"model\":\"lfm3:1.7b-bf16\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\",\"tool_calls\":[{\"id\":\"call_ollama_1\",\"type\":\"function\",\"function\":{\"name\":\"search_notes\",\"arguments\":\"{\\\"query\\\":\\\"projekt\\\"}\"}}]}}]}\n\n",
            "data: {\"model\":\"lfm3:1.7b-bf16\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let reply = brulion_ai::read_stream(
            &settings,
            &brulion_ai::Response::new(200, ollama_sse.as_bytes().to_vec()),
        );
        assert!(reply.ok, "{}", reply.error);
        assert_eq!(reply.model, "lfm3:1.7b-bf16");
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].id, "call_ollama_1");
        assert_eq!(reply.tool_calls[0].name, "search_notes");
        assert_eq!(variant_str(&reply.tool_calls[0].input, "query"), "projekt");

        // Follow-up turn serializes assistant `tool_calls` + `role: "tool"` result cleanly.
        req.messages.push(brulion_ai::Message {
            role: "assistant".to_owned(),
            content: reply.text.clone(),
            raw: reply.raw.clone(),
            ..brulion_ai::Message::default()
        });
        req.messages.push(brulion_ai::Message {
            role: "user".to_owned(),
            results: vec![brulion_ai::ToolResult {
                id: reply.tool_calls[0].id.clone(),
                content: r#"[{"pageId":"Plan.md","title":"Plan"}]"#.to_owned(),
                is_error: false,
            }],
            ..brulion_ai::Message::default()
        });
        let round2 = brulion_ai::http_request(&settings, &req, true).expect("round 2 request");
        let round2_body: Value = serde_json::from_slice(&round2.body).expect("round 2 json");
        let msgs = round2_body["messages"].as_array().expect("messages");
        assert_eq!(msgs.last().unwrap()["role"], "tool");
        assert_eq!(msgs.last().unwrap()["tool_call_id"], "call_ollama_1");
    }

    fn mock_ai_app(tmp: &tempfile::TempDir) -> tauri::App<tauri::test::MockRuntime> {
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::with_state_path_and_default_vault(
            Some(tmp.path().join("config").join("shell-state.json")),
            Some(tmp.path().join("Brulion")),
        )));
        app.manage(AiStreamRuntime::default());
        app
    }

    fn add_note<R: Runtime>(app: &AppHandle<R>, title: &str, content: &str) -> String {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        let created = backend
            .dispatch("page.create", json!({ "title": title }))
            .unwrap();
        let id = created["id"].as_str().unwrap().to_owned();
        backend
            .dispatch("page.write", json!({ "pageId": id, "content": content }))
            .unwrap();
        id
    }

    fn run_tool<R: Runtime>(
        app: &AppHandle<R>,
        artifacts: &mut ToolArtifacts,
        name: &str,
        input: &[(&str, &str)],
    ) -> brulion_ai::ToolResult {
        let call = brulion_ai::ToolCall {
            id: "call-1".to_owned(),
            name: name.to_owned(),
            input: input
                .iter()
                .map(|(k, v)| ((*k).to_owned(), Variant::String((*v).to_owned())))
                .collect(),
        };
        execute_vault_tool_body(app, "stream-test", &call, artifacts)
    }

    fn apply_latest<R: Runtime>(
        app: &AppHandle<R>,
        change: &AgentProposedChange,
    ) -> Result<ApplyProposedChangeResultDto, String> {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        apply_proposed_change_on_backend(
            &mut backend,
            &ApplyProposedChangeArgs {
                page_id: change.page_id.clone(),
                title: change.title.clone(),
                action: change.action.clone(),
                content: change.after.clone(),
                base_content: Some(change.before.clone()),
            },
        )
    }

    /// A note longer than the context limit, with CRLF line endings and a Polish last line.
    fn long_note() -> String {
        let mut note = "- początek listy\r\n".to_owned();
        for n in 0..700 {
            note.push_str(&format!("- żółta gęś numer {n}\r\n"));
        }
        note.push_str("- OGON: zażółć gęślą jaźń\r\n");
        assert!(note.chars().count() > MAX_PAGE_CONTEXT_CHARS);
        note
    }

    #[test]
    fn search_notes_tool_returns_matches_with_polish_names() {
        let tmp = tempfile::tempdir().unwrap();
        let app = mock_ai_app(&tmp);
        let id = add_note(app.handle(), "Żółć", "Zapiski o pstrągu tęczowym.\n");
        assert_eq!(id, "Żółć.md");

        let mut artifacts = ToolArtifacts::default();
        let res = run_tool(
            app.handle(),
            &mut artifacts,
            "search_notes",
            &[("query", "pstrągu")],
        );
        assert!(!res.is_error, "{}", res.content);
        let hits: Vec<Value> = serde_json::from_str(&res.content).unwrap();
        let hit = hits
            .iter()
            .find(|h| h["pageId"] == "Żółć.md")
            .unwrap_or_else(|| panic!("no hit for Żółć.md: {}", res.content));
        assert_eq!(hit["title"], "Żółć");
        assert!(hit["snippet"].as_str().unwrap().contains("pstrągu"));
        assert!(artifacts.work_entries[0].ends_with(&format!("{} hits", hits.len())));
    }

    #[test]
    fn full_replacement_of_a_truncated_note_is_refused_and_a_patch_keeps_the_tail() {
        let tmp = tempfile::tempdir().unwrap();
        let app = mock_ai_app(&tmp);
        let original = long_note();
        let id = add_note(app.handle(), "Długa", &original);
        let file = tmp.path().join("Brulion").join(&id);
        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert!(on_disk.contains("OGON"));

        let mut artifacts = ToolArtifacts::default();
        let read = run_tool(
            app.handle(),
            &mut artifacts,
            "read_note",
            &[("pageId", &id)],
        );
        let seen: Value = serde_json::from_str(&read.content).unwrap();
        let seen = seen["content"].as_str().unwrap();
        assert!(!seen.contains("OGON"), "the first read is bounded");

        // What a model does with a bounded note: sends back what it saw, with its change.
        let res = run_tool(
            app.handle(),
            &mut artifacts,
            "propose_note_edit",
            &[
                ("pageId", &id),
                ("action", "edit"),
                ("content", &seen.replace("początek", "koniec")),
            ],
        );
        assert!(res.is_error, "full replacement must be refused");
        assert!(res.content.contains("oldText"), "{}", res.content);
        assert!(artifacts.proposed_changes.is_empty());

        // The tail can be read, and both ends patched without touching anything else.
        let total = on_disk.chars().count();
        let offset = (total - 200).to_string();
        let tail = run_tool(
            app.handle(),
            &mut artifacts,
            "read_note",
            &[("pageId", &id), ("offset", &offset)],
        );
        assert!(tail.content.contains("OGON"), "{}", tail.content);

        for (old, new) in [
            ("- początek listy\n", "- nowy początek\n"),
            ("OGON: zażółć", "OGON: zielona"),
        ] {
            let res = run_tool(
                app.handle(),
                &mut artifacts,
                "propose_note_edit",
                &[("pageId", &id), ("oldText", old), ("newText", new)],
            );
            assert!(!res.is_error, "{}", res.content);
        }
        for change in &artifacts.proposed_changes {
            let applied = apply_latest(app.handle(), change).unwrap();
            assert!(applied.ok, "patches of one turn apply in order");
        }
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            on_disk
                .replace("- początek listy\r\n", "- nowy początek\r\n")
                .replace("OGON: zażółć", "OGON: zielona")
        );
    }

    #[test]
    fn propose_note_edit_rejects_ambiguous_missing_and_empty_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let app = mock_ai_app(&tmp);
        let id = add_note(app.handle(), "Zakupy", "- ser\n- ser\n");
        let mut artifacts = ToolArtifacts::default();
        let cases: [&[(&str, &str)]; 5] = [
            &[
                ("pageId", "Zakupy.md"),
                ("oldText", "ser"),
                ("newText", "miód"),
            ],
            &[
                ("pageId", "Zakupy.md"),
                ("oldText", "żurek"),
                ("newText", ""),
            ],
            &[("pageId", "Zakupy.md"), ("oldText", ""), ("newText", "x")],
            // Neither content nor a patch: never an empty note.
            &[("pageId", "Zakupy.md"), ("action", "edit")],
            &[("pageId", "Brak.md"), ("action", "edit"), ("content", "x")],
        ];
        for input in cases {
            let res = run_tool(app.handle(), &mut artifacts, "propose_note_edit", input);
            assert!(res.is_error, "{input:?} -> {}", res.content);
        }
        assert!(artifacts.proposed_changes.is_empty());

        // A short note is still replaced whole.
        let res = run_tool(
            app.handle(),
            &mut artifacts,
            "propose_note_edit",
            &[("pageId", &id), ("content", "- miód\n")],
        );
        assert!(!res.is_error, "{}", res.content);
        assert_eq!(artifacts.proposed_changes[0].after, "- miód\n");
    }

    #[test]
    fn creating_a_note_that_exists_in_another_letter_case_writes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let app = mock_ai_app(&tmp);
        let original = long_note();
        let id = add_note(app.handle(), "Żółć", &original);
        let file = tmp.path().join("Brulion").join(&id);
        let on_disk = std::fs::read_to_string(&file).unwrap();

        let mut artifacts = ToolArtifacts::default();
        let res = run_tool(
            app.handle(),
            &mut artifacts,
            "propose_note_edit",
            &[("pageId", "żółć"), ("content", "krótko\n")],
        );
        if !res.is_error {
            for change in &artifacts.proposed_changes {
                assert!(apply_latest(app.handle(), change).is_err());
            }
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), on_disk);
    }

    /// Answers one request on loopback with a chunked event stream, each piece after its pause
    /// (milliseconds). Without `finish` the connection is dropped before the closing chunk.
    fn serve_sse_once(pieces: Vec<(u64, String)>, finish: bool) -> String {
        use std::io::{BufRead, BufReader, Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = BufReader::new(socket.try_clone().unwrap());
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                if request.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                if line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; length];
            let _ = request.read_exact(&mut body);
            let _ = socket.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                  Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
            );
            for (pause, piece) in pieces {
                std::thread::sleep(Duration::from_millis(pause));
                let sent = write!(socket, "{:x}\r\n{piece}\r\n", piece.len())
                    .and_then(|()| socket.flush());
                if sent.is_err() {
                    return;
                }
            }
            if finish {
                let _ = socket.write_all(b"0\r\n\r\n");
            }
        });
        format!("http://{address}/v1")
    }

    fn sse_delta(text: &str) -> String {
        format!(
            "data: {}\n\n",
            json!({ "choices": [{ "index": 0, "delta": { "content": text } }] })
        )
    }

    fn openai_config(base_url: String) -> PersistedAiConfig {
        PersistedAiConfig {
            provider: AiProviderKind::Openai,
            base_url,
            model: "test-model".to_owned(),
            ..PersistedAiConfig::default()
        }
    }

    fn stream_with_timeout(base_url: String, timeout_ms: u64) -> brulion_ai::Response {
        let app = tauri::test::mock_app();
        let settings = build_ai_settings(&openai_config(base_url)).unwrap();
        let request = brulion_ai::Request {
            messages: vec![brulion_ai::text_message("user", "Cześć")],
            ..brulion_ai::Request::default()
        };
        let call = brulion_ai::http_request(&settings, &request, true).unwrap();
        tauri::async_runtime::block_on(execute_ai_http_stream(
            app.handle(),
            "stream-test",
            &settings,
            &call,
            timeout_ms,
            &AtomicBool::new(false),
        ))
    }

    #[test]
    fn a_stream_that_keeps_coming_outlives_the_timeout_and_a_silent_one_does_not() {
        // 8 pieces, 200 ms apart: 1.6 s in all, never silent for as long as 1 s.
        let pieces = (0..8).map(|n| (200, sse_delta(&format!("{n};")))).collect();
        let response = stream_with_timeout(serve_sse_once(pieces, true), 1000);
        assert!(!response.timed_out, "{}", response.network_error);
        assert_eq!(response.network_error, "");
        assert!(String::from_utf8_lossy(&response.body).contains("7;"));

        let pieces = vec![(0, sse_delta("Zażółć")), (2000, sse_delta("za późno"))];
        let response = stream_with_timeout(serve_sse_once(pieces, true), 500);
        assert!(response.timed_out);
        assert_eq!(response.status, 200);
        assert!(String::from_utf8_lossy(&response.body).contains("Zażółć"));
    }

    #[test]
    fn a_stream_broken_midway_keeps_what_was_written() {
        let dropped = (vec![(0, sse_delta("Zażółć gęślą"))], false);
        let provider_error = (
            vec![
                (0, sse_delta("Zażółć gęślą")),
                (
                    0,
                    "data: {\"error\":{\"message\":\"overloaded\"}}\n\n".to_owned(),
                ),
            ],
            true,
        );
        for (pieces, finish) in [dropped, provider_error] {
            let tmp = tempfile::tempdir().unwrap();
            let app = mock_ai_app(&tmp);
            app.state::<Mutex<AppBackend>>()
                .lock()
                .unwrap()
                .set_ai_config_persisted(openai_config(serve_sse_once(pieces, finish)));
            let result = tauri::async_runtime::block_on(ai_send_message_stream(
                app.handle().clone(),
                AiStreamSendArgs {
                    messages: vec![AiChatMessageInput {
                        role: "user".to_owned(),
                        text: "Cześć".to_owned(),
                    }],
                    ..AiStreamSendArgs::default()
                },
                None,
            ))
            .unwrap();
            assert!(!result.ok, "a broken answer is not a finished one");
            assert!(result.error.is_some());
            assert_eq!(result.text, "Zażółć gęślą");
        }
    }

    #[test]
    fn changing_provider_or_server_drops_the_stored_api_key() {
        let stored = PersistedAiConfig {
            provider: AiProviderKind::Anthropic,
            api_key: "sk-ant-secret".to_owned(),
            model: "claude-sonnet-4-5".to_owned(),
            ..PersistedAiConfig::default()
        };
        let key_after = |provider, base_url: &str, api_key: Option<&str>| {
            merge_ai_config(
                &stored,
                SaveAiConfigArgs {
                    provider,
                    base_url: base_url.to_owned(),
                    model: "inny-model".to_owned(),
                    system_prompt: "Odpowiadaj po polsku.".to_owned(),
                    api_key: api_key.map(str::to_owned),
                    ..SaveAiConfigArgs::default()
                },
            )
            .api_key
        };
        use AiProviderKind::{Anthropic, Local, None as Off, Openai};

        // Same provider and server, however the address is spelled.
        for same in [
            "",
            "https://api.anthropic.com",
            "https://API.anthropic.com:443/",
            "https://api.anthropic.com/v1",
        ] {
            assert_eq!(key_after(Anthropic, same, None), "sk-ant-secret", "{same}");
        }
        for (provider, base_url) in [
            (Openai, ""),
            (Openai, "http://localhost:11434/v1"),
            (Local, ""),
            (Off, ""),
            (Anthropic, "http://api.anthropic.com"),
            (Anthropic, "https://api.anthropic.com:8443"),
            (Anthropic, "https://api.anthropic.com.żółć.pl"),
            (Anthropic, "nie adres"),
        ] {
            assert_eq!(key_after(provider, base_url, None), "", "{base_url}");
            assert_eq!(key_after(provider, base_url, Some("  ")), "", "{base_url}");
            assert_eq!(key_after(provider, base_url, Some("nowy")), "nowy");
        }
    }

    fn writing_args(json: &str) -> AiWritingArgs {
        serde_json::from_str(json).expect("the arguments the web app sends")
    }

    #[test]
    fn writing_run_tells_the_model_the_preset_the_language_and_the_instruction() {
        // What `aiWritingRun` sends for "Translate", German and a line of the user's own.
        let args = writing_args(
            r#"{"action":"rewrite","preset":"translate","targetLanguage":"German",
                "instruction":"Użyj oficjalnego rejestru","text":"Zażółć gęślą jaźń."}"#,
        );
        assert_eq!(args.target_language, "German");
        assert_eq!(
            writing_instruction(&args),
            "Translate it into German. The user also asks: Użyj oficjalnego rejestru"
        );
    }

    #[test]
    fn writing_run_takes_a_preset_alone_an_instruction_alone_and_ignores_an_unknown_preset() {
        let preset = writing_args(r#"{"preset":"shorter","text":"x"}"#);
        assert_eq!(
            writing_instruction(&preset),
            brulion_writing::preset_instruction("shorter")
        );
        let own = writing_args(r#"{"instruction":" krócej, żółć ","text":"x"}"#);
        assert_eq!(writing_instruction(&own), "krócej, żółć");
        let unknown = writing_args(r#"{"preset":"żaden","instruction":"krócej","text":"x"}"#);
        assert_eq!(writing_instruction(&unknown), "krócej");
        assert_eq!(writing_instruction(&writing_args(r#"{"text":"x"}"#)), "");
    }

    #[test]
    fn writing_run_notes_an_answer_the_model_cut_off() {
        for cut in ["max_tokens", "length", " length "] {
            assert!(writing_cut_off(cut), "{cut}");
        }
        for whole in ["end_turn", "stop", "stop_sequence", ""] {
            assert!(!writing_cut_off(whole), "{whole}");
        }
        let json = serde_json::to_string(&AiWritingResultDto {
            ok: true,
            configured: true,
            result: "x".into(),
            diff: Vec::new(),
            model: "m".into(),
            error: None,
            replacement: String::new(),
            cut_off: true,
        })
        .unwrap();
        assert!(json.contains("\"cutOff\":true"), "{json}");
        let whole = serde_json::to_string(&AiWritingResultDto {
            ok: true,
            configured: true,
            result: "x".into(),
            diff: Vec::new(),
            model: "m".into(),
            error: None,
            replacement: String::new(),
            cut_off: false,
        })
        .unwrap();
        assert!(!whole.contains("cutOff"), "{whole}");
    }

    #[test]
    fn writing_run_ignores_a_preset_and_language_for_continue_and_summarize() {
        let args = writing_args(
            r#"{"action":"continue","preset":"translate","targetLanguage":"German","instruction":"kropka","text":"x"}"#,
        );
        assert_eq!(writing_instruction(&args), "kropka");
        let args = writing_args(r#"{"action":"summarize","preset":"shorter","text":"x"}"#);
        assert_eq!(writing_instruction(&args), "");
    }

    #[test]
    fn p3_fault4_builtin_queue_peek_preserves_prompt_until_consumed() {
        let rt = AiStreamRuntime::default();
        let tid = "thread-kolejka-1";
        let first = "Pierwsza — zażółć gęślą jaźń".to_owned();
        let second = "Druga — ąćęłńóśźż".to_owned();
        rt.enqueue_thread_prompt(tid, first.clone()).unwrap();
        rt.enqueue_thread_prompt(tid, second.clone()).unwrap();

        // Peeking does not drop the front item if persisting fails or app exits before commit.
        assert_eq!(
            rt.peek_next_queued(tid, false).as_deref(),
            Some(first.as_str())
        );
        let (snapshot, held) = rt.thread_queue_snapshot(tid);
        assert_eq!(snapshot, vec![first.clone(), second.clone()]);
        assert!(!held);

        // Consuming with a mismatched prompt is a no-op; matching prompt removes only the front.
        assert!(!rt.consume_front_queued(tid, "inna"));
        assert!(rt.consume_front_queued(tid, &first));
        let (after_first, _) = rt.thread_queue_snapshot(tid);
        assert_eq!(after_first, vec![second.clone()]);

        // Holding prevents peek until force_unhold is passed.
        rt.hold_thread_queue(tid);
        assert_eq!(rt.peek_next_queued(tid, false), None);
        assert_eq!(
            rt.peek_next_queued(tid, true).as_deref(),
            Some(second.as_str())
        );
        assert!(rt.consume_front_queued(tid, &second));
        assert_eq!(rt.thread_queue_snapshot(tid), (Vec::new(), false));
    }

    #[test]
    fn ai_tool_loop_logs_model_visible_mutations_and_redacts_secrets_in_transcript() {
        use std::sync::atomic::{AtomicBool, Ordering};

        // 1. Register a real secret in brulion_log::secrets() and verify redaction across transcript
        //    events and tool outputs (cleaned up at end).
        let secret_val = "sk-stage4-tajny-klucz-9988776655";
        brulion_log::add_secret(secret_val);

        // 2. vault_tools_with_plugins enforces notesAccess and readOnly, and never shadows built-ins.
        let toolsets = vec![EffectiveToolsetEntryDto {
            key: "demo-pl:notes".to_owned(),
            plugin_id: "demo-pl".to_owned(),
            toolset_id: "notes".to_owned(),
            label: "Narzędzia Żółć".to_owned(),
            enabled: true,
            source: "builtin".to_owned(),
            locked_reason: None,
            tools: vec![
                brulion_app_shell::PluginManifestToolDto {
                    name: "read_tags".to_owned(),
                    description: "Czytaj tagi ąćęłńóśźż".to_owned(),
                    input_schema: json!({ "type": "object", "properties": {} }),
                    mutates: false,
                },
                brulion_app_shell::PluginManifestToolDto {
                    name: "write_tag".to_owned(),
                    description: "Zapisz tag".to_owned(),
                    input_schema: json!({ "type": "object", "properties": {} }),
                    mutates: true,
                },
            ],
        }];

        let (_, map_no_notes) = vault_tools_with_plugins(&toolsets, false, false);
        assert!(
            map_no_notes.is_empty(),
            "notesAccess=false must expose zero plugin tools"
        );

        let (_, map_ro) = vault_tools_with_plugins(&toolsets, true, true);
        assert_eq!(map_ro.len(), 1, "readOnly must strip mutating plugin tools");
        assert!(map_ro.contains_key("brulion_plugin_demo_pl_read_tags"));

        let (_, map_rw) = vault_tools_with_plugins(&toolsets, true, false);
        assert_eq!(map_rw.len(), 2);
        assert!(map_rw.contains_key("brulion_plugin_demo_pl_write_tag"));

        // 3. tools/pre-execute fails closed on error/veto (tool executor is NEVER invoked) and
        //    scrubs registered secrets from the audit transcript + returned error.
        let call = brulion_ai::ToolCall {
            id: "tc-1".to_owned(),
            name: "propose_note_edit".to_owned(),
            input: std::collections::BTreeMap::new(),
        };
        let executed = AtomicBool::new(false);
        let mut work_entries = Vec::new();
        let mut plugin_events = Vec::new();
        let denied = run_tool_call_through_middleware(
            &call,
            "thread-1",
            "turn-1",
            "builtin",
            None,
            true,
            true,
            false,
            true,
            &mut work_entries,
            &mut plugin_events,
            |pre_in| {
                assert!(
                    pre_in.requires_user_confirmation,
                    "propose_note_edit must always require user confirmation"
                );
                Ok(brulion_wasm_plugins::ToolsPreExecuteResult {
                    allowed: false,
                    deny_code: Some("policy_veto".to_owned()),
                    deny_reason: Some(format!("Blocked leaking {secret_val} ąćęłńóśźż")),
                    annotations: Vec::new(),
                    args: pre_in.args,
                    requires_user_confirmation: true,
                    warnings: Vec::new(),
                    events: vec![brulion_wasm_plugins::MiddlewareAuditEvent {
                        plugin_id: "guard-plugin".to_owned(),
                        generation: 3,
                        stage: "tools/pre-execute".to_owned(),
                        outcome: "denied".to_owned(),
                        summary: format!("Denied edit containing {secret_val}"),
                        tool_name: Some("propose_note_edit".to_owned()),
                        elapsed_ms: 4,
                    }],
                })
            },
            |_| {
                executed.store(true, Ordering::SeqCst);
                brulion_ai::ToolResult {
                    id: "tc-1".to_owned(),
                    content: "must never run".to_owned(),
                    is_error: false,
                }
            },
            |_| panic!("post-execute must not run after pre-execute denial"),
        );
        assert!(
            !executed.load(Ordering::SeqCst),
            "denied tool must NOT execute"
        );
        assert!(denied.is_error);
        assert!(
            !denied.content.contains(secret_val),
            "secret leaked in denied tool result: {}",
            denied.content
        );
        assert_eq!(plugin_events.len(), 1);
        assert!(!plugin_events[0].summary.contains(secret_val));
        assert!(work_entries[0].contains("[plugin:guard-plugin]"));
        assert!(!work_entries[0].contains(secret_val));

        // 4. tools/post-execute redacts secrets even if middleware fails open.
        let mut work_entries_2 = Vec::new();
        let mut plugin_events_2 = Vec::new();
        let post_fail_open = run_tool_call_through_middleware(
            &call,
            "thread-1",
            "turn-2",
            "builtin",
            None,
            false,
            true,
            false,
            false,
            &mut work_entries_2,
            &mut plugin_events_2,
            |pre_in| {
                Ok(brulion_wasm_plugins::ToolsPreExecuteResult {
                    allowed: true,
                    deny_code: None,
                    deny_reason: None,
                    annotations: Vec::new(),
                    args: pre_in.args,
                    requires_user_confirmation: false,
                    warnings: Vec::new(),
                    events: Vec::new(),
                })
            },
            |_| brulion_ai::ToolResult {
                id: "tc-1".to_owned(),
                content: format!("Notatka zawiera {secret_val} i zażółć"),
                is_error: false,
            },
            |_| Err("simulated post-execute timeout".to_owned()),
        );
        assert!(!post_fail_open.is_error);
        assert!(post_fail_open.content.contains("zażółć"));
        assert!(
            !post_fail_open.content.contains(secret_val),
            "secret must be scrubbed even when post-execute fails open"
        );
        assert!(
            plugin_events_2
                .iter()
                .any(|e| e.stage == "tools/post-execute" && e.outcome == "warning")
        );

        // 5. build_system_prompt_with_plugin_sections appends untrusted-fenced Polish sections.
        let fenced = brulion_wasm_plugins::wrap_untrusted_plugin_data(
            "demo-pl",
            "context",
            "Zażółć gęślą jaźń",
        );
        let sys = build_system_prompt_with_plugin_sections("Base", Some("notes"), None, &[fenced]);
        assert!(sys.contains("untrusted plugin data") && sys.contains("Zażółć gęślą jaźń"));

        brulion_log::remove_secret(secret_val);
    }
}
