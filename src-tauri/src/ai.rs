//! Real AI provider integration (Anthropic Messages API and OpenAI-compatible chat APIs such as
//! OpenAI, OpenRouter, and local Ollama/vLLM servers) backed by [`brulion_ai`] and
//! [`tauri_plugin_http::reqwest`].
//!
//! Request construction and response parsing stay in pure-Rust [`brulion_ai`] (`http_request` and
//! `read_reply`); this module persists redacted provider settings in `shell-state.json`, extracts
//! bounded active-note context from [`AppBackend`] before releasing its lock, and executes async
//! HTTPS/HTTP calls via `reqwest` (`rustls-tls`, no redirects, bounded timeout and body size).

#![forbid(unsafe_code)]

use std::fmt;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_http::reqwest;

use crate::backend::AppBackend;
use crate::paths::{AiProviderKind, PersistedAiConfig};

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
    let trimmed = cfg.model.trim();
    if trimmed.is_empty() {
        brulion_ai::default_model(cfg.provider.as_str())
    } else {
        trimmed.to_owned()
    }
}

/// Merges a UI update into `existing`, keeping the stored API key when `args.api_key` is omitted
/// or blank unless `args.clear_api_key` is explicitly set.
pub fn merge_ai_config(existing: &PersistedAiConfig, args: SaveAiConfigArgs) -> PersistedAiConfig {
    let api_key = if args.clear_api_key {
        String::new()
    } else {
        match args.api_key {
            Some(key) if !key.trim().is_empty() => key.trim().to_owned(),
            _ => existing.api_key.clone(),
        }
    };
    let mut merged = PersistedAiConfig {
        provider: args.provider,
        base_url: args.base_url,
        model: args.model,
        api_key,
        system_prompt: args.system_prompt,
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

fn build_ai_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("Brulion/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))
}

async fn execute_ai_http_call(
    call: &brulion_ai::HttpCall,
    timeout_ms: u64,
) -> brulion_ai::Response {
    let client = match build_ai_http_client() {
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

fn read_active_page_context(backend: &mut AppBackend, page_id: &str) -> Option<ActivePageContext> {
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
    if content.trim().is_empty() {
        return None;
    }
    Some(ActivePageContext {
        page_id: trimmed.to_owned(),
        title,
        content,
    })
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

/// Returns the persisted AI configuration (with API key redacted to `hasApiKey`).
#[tauri::command]
pub async fn ai_get_config<R: Runtime>(app: AppHandle<R>) -> Result<AiConfigDto, String> {
    let state = app.state::<Mutex<AppBackend>>();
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

    let settings = match build_ai_settings(&effective) {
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
) -> Result<AiSendResultDto, String> {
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

    let fallback_model = effective_model_for(&cfg);
    let settings = match build_ai_settings(&cfg) {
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

/// Executes a single-turn user prompt against the configured real AI provider (`brulion-ai` +
/// `reqwest`). Shared by scheduled AI conversations and webhook automations.
pub(crate) async fn run_prompt_with_config(
    cfg: &PersistedAiConfig,
    prompt: &str,
    mode: Option<&str>,
) -> AiSendResultDto {
    let fallback_model = effective_model_for(cfg);
    let settings = match build_ai_settings(cfg) {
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

    let args = AiSendArgs {
        messages: vec![AiChatMessageInput {
            role: "user".to_owned(),
            text: prompt.to_owned(),
        }],
        active_page_id: None,
        mode: mode.map(str::to_owned),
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

    let call = match brulion_ai::http_request(&settings, &request, false) {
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
}

/// Runs the in-editor AI writing assistant (`brulion-writing`) against the configured provider
/// (`brulion-ai`), cleans the output, and computes the word-by-word diff.
#[tauri::command]
pub async fn ai_writing_run<R: Runtime>(
    app: AppHandle<R>,
    args: AiWritingArgs,
) -> Result<AiWritingResultDto, String> {
    let action = brulion_writing::action_from(&args.action);
    let instruction = if !args.instruction.trim().is_empty() {
        args.instruction.trim().to_owned()
    } else if !args.preset.trim().is_empty() {
        brulion_writing::preset_instruction(args.preset.trim())
    } else {
        String::new()
    };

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
            ok: false,
            configured: true,
            result: String::new(),
            diff: Vec::new(),
            model: String::new(),
            error: Some(validation_problem),
        });
    }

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
            ok: false,
            configured: false,
            result: String::new(),
            diff: Vec::new(),
            model: fallback_model,
            error: Some("AI provider is not configured.".to_owned()),
        });
    }

    let settings = match build_ai_settings(&cfg) {
        Ok(s) => s,
        Err(error) => {
            return Ok(AiWritingResultDto {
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
        result: cleaned,
        diff,
        model: send_res.model,
        error: None,
    })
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
}
