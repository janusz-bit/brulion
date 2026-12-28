//! Audited pure-Rust native `HostEffect` executors for `brulion-platform-ffi`.
//!
//! Executes real sandboxed, codec, TLS/SSRF, read-only git, OS keychain, vault-jail,
//! stateful PTY, LLM HTTP, STT/Whisper, and PDF search/annotation/raster operations behind
//! `brulion_session_host_effect`, enforcing App Lock refusal rules and returning explicit
//! structured errors (`{"code":"...","message":"..."}`) whenever an operation is disallowed
//! or an optional external binary (`whisper-cli`, `pdftoppm`/`mutool`) is not installed.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::io::{Cursor, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, UNIX_EPOCH};

use brulion_ai::{
    Message as AiMessage, Request as AiRequest, Response as AiResponse, Settings as AiSettings,
    http_request as ai_http_request, read_reply as ai_read_reply,
};
use brulion_app_host::{keychain, paths};
use brulion_app_pdf::search::find_pdf_text;
use brulion_app_terminal::shell::{is_appimage_variable, shell_kind, shell_launch};
use brulion_attachments::document_format_of;
use brulion_crypto::{Base64Mode, decode_base64, encode_base64};
use brulion_docscan::{
    Look, Point, Quad, apply_look, detect_document, jpeg_info, look_name, look_named,
    order_corners, scan_pdf, straighten,
};
use brulion_extensions::host::{BlockQuery, Host, HostError};
use brulion_extensions::{Engine as LuauEngine, Extension, Limits as LuauLimits, VariantMap};
use brulion_gitcli::{
    branch_format, is_safe_relative_path, is_safe_revision, log_format, parse_branches, parse_log,
    parse_numstat, parse_patch, parse_status,
};
use brulion_media::transcript::{
    ParagraphRules, place_timed_transcript, place_transcript, transcript_paragraphs,
    transcript_text,
};
use brulion_pdfoutline::{
    AnnotateError, Limits as PdfLimits, NewAnnotation, NewAnnotationKind,
    add_annotations as pdf_add_annotations_raw, read_annotations, read_outline,
};
use brulion_speech::{
    SPEECH_LANGUAGES, Segment as SpeechSegment, known_language, speech_model, speech_models,
    spoken_segments, spoken_texts,
};
use brulion_term::{Event as TermEvent, Terminal};
use brulion_wasm_plugins::{
    ABI_VERSION as WASM_ABI_VERSION, MAX_WASM_BYTES, WasmEngine, WasmLimits, WasmPlugin,
    builtin_wasm_plugin, builtin_wasm_plugins, compile_module, inspect_wasm_compiled,
    json_to_variant_map, new_wasmi_engine, variant_to_json, wasm_bytes_sha256,
};
use brulion_webhook::{mask_paths, new_token};
use brulion_webpicture::is_private_host;
use image::codecs::jpeg::JpegEncoder;
use image::{ColorType, ImageFormat, RgbImage};
use serde::Serialize;
use serde_json::{Map, Value, json};
use ureq::tls::{Certificate, RootCerts, TlsConfig, TlsProvider};

const MAX_BINARY_INPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_WAV_INPUT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_HTTP_RESPONSE_BYTES: u64 = 256 * 1024;
const MAX_LLM_RESPONSE_BYTES: u64 = 1024 * 1024;
const MAX_GIT_STDOUT_BYTES: usize = 512 * 1024;
const MAX_GIT_DIFF_BYTES: usize = 128 * 1024;
const MAX_DOCSCAN_PAGES: usize = 64;
const DEFAULT_HTTP_TIMEOUT_MS: u64 = 10_000;
const MIN_HTTP_TIMEOUT_MS: u64 = 100;
const MAX_HTTP_TIMEOUT_MS: u64 = 30_000;
const DEFAULT_LLM_TIMEOUT_MS: u64 = 60_000;
const MAX_LLM_TIMEOUT_MS: u64 = 120_000;
const DEFAULT_LUAU_MEMORY_BYTES: i64 = 4 * 1024 * 1024;
const MIN_LUAU_MEMORY_BYTES: i64 = 64 * 1024;
const MAX_LUAU_MEMORY_BYTES: i64 = 16 * 1024 * 1024;
const DEFAULT_LUAU_TIMEOUT_MS: i64 = 250;
const MAX_LUAU_TIMEOUT_MS: i64 = 2_000;
const MAX_DOCSCAN_SIDE: i32 = 3_508;
const DEFAULT_DOCSCAN_SIDE: i32 = 1_600;
const MAX_IMAGE_PIXELS: usize = 4096 * 4096;
const MAX_PTY_SESSIONS: usize = 16;
const MAX_PTY_RAW_BUFFER_BYTES: usize = 1024 * 1024;
const DEFAULT_PTY_COLS: i32 = 80;
const DEFAULT_PTY_ROWS: i32 = 24;
const PTY_SCROLLBACK_LINES: i32 = 1_000;
const MAX_PTY_READ_WAIT_MS: u64 = 5_000;
const MAX_PDF_SEARCH_HITS: usize = 500;
const DEFAULT_PDF_SEARCH_HITS: usize = 50;
const DEFAULT_WALK_MAX_ENTRIES: usize = 10_000;
const MAX_WALK_MAX_ENTRIES: usize = 50_000;
const MAX_TOOL_OUTPUT_BYTES: u64 = 2 * 1024 * 1024;

/// Snapshot of session state extracted before invoking a potentially blocking executor so the
/// session mutex is never held across TLS network calls, PTY I/O, or subprocesses.
#[derive(Debug, Clone)]
pub struct SessionContext {
    pub locked: bool,
    pub active_vault_path: Option<String>,
    pub config_dir: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub pty: Arc<PtyManager>,
}

/// Structured executor error serialized as `{"code":"...","message":"..."}` on
/// `BRULION_STATUS_RPC_ERROR`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExecutorError {
    pub code: String,
    pub message: String,
}

impl ExecutorError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    fn app_locked(effect_kind: &str) -> Self {
        Self::new(
            "app_locked",
            format!("Refused `{effect_kind}` while App Lock is active"),
        )
    }

    fn invalid_payload(message: impl Into<String>) -> Self {
        Self::new("invalid_payload", message)
    }
}

/// Fail-closed, read-only, side-effect-free [`Host`] used for sandboxed Luau and WASM execution.
struct SandboxHost {
    language: String,
}

impl SandboxHost {
    fn new(language: Option<&str>) -> Self {
        let lang = match language.unwrap_or("en").trim() {
            "pl" => "pl",
            "de" => "de",
            _ => "en",
        };
        Self {
            language: lang.to_owned(),
        }
    }
}

impl Host for SandboxHost {
    fn pages(&mut self, _tag: &str) -> Vec<String> {
        Vec::new()
    }
    fn read(&mut self, _page: &str) -> Option<String> {
        None
    }
    fn page(&mut self, _page: &str) -> VariantMap {
        VariantMap::new()
    }
    fn blocks(&mut self, _query: &BlockQuery) -> Vec<brulion_extensions::Variant> {
        Vec::new()
    }
    fn search(&mut self, _query: &str, _limit: usize) -> Vec<brulion_extensions::Variant> {
        Vec::new()
    }
    fn query(&mut self, _source: &str, _limit: usize) -> Result<VariantMap, HostError> {
        Err("sandbox host has no open notebook".into())
    }
    fn write(&mut self, _extension: &str, _page: &str, _content: &str) -> Result<(), HostError> {
        Err("sandbox write denied".into())
    }
    fn append_to_journal(
        &mut self,
        _extension: &str,
        _date: &str,
        _markdown: &str,
    ) -> Result<(), HostError> {
        Err("sandbox write denied".into())
    }
    fn replace_block(
        &mut self,
        _extension: &str,
        _reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, HostError> {
        Err("sandbox write denied".into())
    }
    fn today(&mut self) -> String {
        "2026-01-01".into()
    }
    fn language(&mut self) -> String {
        self.language.clone()
    }
    fn ui_language(&mut self) -> String {
        self.language.clone()
    }
    fn timer(&mut self, _extension: &str, _seconds: i64, _label: &str) {}
    fn log(&mut self, _extension: &str, _message: &str) {}
}

/// Dispatches a single native `HostEffect` call using real audited workspace crates.
pub fn execute_host_effect(
    effect_kind: &str,
    payload_json: &str,
    ctx: &SessionContext,
) -> Result<Value, ExecutorError> {
    let kind = effect_kind.trim();
    let payload: Value = if payload_json.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(payload_json)
            .map_err(|e| ExecutorError::invalid_payload(format!("invalid payload JSON: {e}")))?
    };
    if !payload.is_object() {
        return Err(ExecutorError::invalid_payload(
            "payload JSON must be an object",
        ));
    }

    match kind {
        "host_sandbox_vm_required" => exec_sandbox_vm(&payload, ctx),
        "host_pdf_codec_required" => exec_pdf_codec(&payload, ctx),
        "host_image_codec_required" => exec_image_codec(&payload, ctx),
        "host_tls_required" => exec_tls(&payload, ctx),
        "host_process_runtime_required" => exec_process_runtime(&payload, ctx),
        "host_os_adapter_required" => exec_os_adapter(&payload, ctx),
        "host_pty_required" => exec_pty_runtime(&payload, ctx),
        "host_stt_runtime_required" => exec_stt_runtime(&payload, ctx),
        "host_llm_provider_required" => exec_llm_provider(&payload, ctx),
        "delegate_rust_ffi" => Err(ExecutorError::new(
            "delegate_rust_ffi",
            "Call encryption.* and lock.* methods directly via brulion_session_rpc_call",
        )),
        other => Err(ExecutorError::new(
            "unknown_host_effect",
            format!("Unsupported host effect kind `{other}`"),
        )),
    }
}

fn require_unlocked(ctx: &SessionContext, effect_kind: &str) -> Result<(), ExecutorError> {
    if ctx.locked {
        return Err(ExecutorError::app_locked(effect_kind));
    }
    Ok(())
}

fn get_required_str<'a>(payload: &'a Value, key: &str) -> Result<&'a str, ExecutorError> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ExecutorError::invalid_payload(format!("missing non-empty string `{key}`")))
}

fn get_optional_str<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(Value::as_str)
}

fn decode_b64_limited(b64: &str, max_bytes: usize, label: &str) -> Result<Vec<u8>, ExecutorError> {
    let cleaned: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return Err(ExecutorError::invalid_payload(format!(
            "`{label}` must not be empty"
        )));
    }
    // Bound encoded length before allocating the decoded buffer.
    let max_encoded = max_bytes
        .saturating_div(3)
        .saturating_mul(4)
        .saturating_add(4);
    if cleaned.len() > max_encoded {
        return Err(ExecutorError::invalid_payload(format!(
            "`{label}` exceeds maximum allowed size ({max_bytes} bytes)"
        )));
    }
    let bytes = decode_base64(&cleaned, Base64Mode::Strict)
        .ok_or_else(|| ExecutorError::invalid_payload(format!("`{label}` is not valid base64")))?;
    if bytes.len() > max_bytes {
        return Err(ExecutorError::invalid_payload(format!(
            "`{label}` exceeds maximum allowed size ({max_bytes} bytes)"
        )));
    }
    Ok(bytes)
}

// ---- 1. Sandboxed VM executor (Luau + wasmi) ---------------------------------------------------

fn exec_sandbox_vm(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_sandbox_vm_required")?;

    let op = get_optional_str(payload, "op").unwrap_or_else(|| {
        if payload.get("code").is_some() {
            "luau_eval"
        } else {
            ""
        }
    });

    match op {
        "luau_eval" => exec_luau_eval(payload),
        "wasm_list" => exec_wasm_list(),
        "wasm_inspect" => exec_wasm_inspect(payload),
        "wasm_run_command" => exec_wasm_run_command(payload),
        "wasm_render_view" => exec_wasm_render_view(payload),
        other => Err(ExecutorError::new(
            "unsupported_sandbox_op",
            format!("Unsupported sandbox VM op `{other}`"),
        )),
    }
}

fn exec_luau_eval(payload: &Value) -> Result<Value, ExecutorError> {
    let code = get_required_str(payload, "code")?;
    let name = get_optional_str(payload, "name").unwrap_or("ffi-eval");
    let language = get_optional_str(payload, "language");
    let memory_bytes = payload
        .get("maxMemoryBytes")
        .and_then(Value::as_i64)
        .unwrap_or(DEFAULT_LUAU_MEMORY_BYTES)
        .clamp(MIN_LUAU_MEMORY_BYTES, MAX_LUAU_MEMORY_BYTES);
    let timeout_ms = payload
        .get("maxMs")
        .and_then(Value::as_i64)
        .unwrap_or(DEFAULT_LUAU_TIMEOUT_MS)
        .clamp(1, MAX_LUAU_TIMEOUT_MS);

    let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(SandboxHost::new(language)));
    let engine = LuauEngine::new();
    engine
        .start(
            host,
            LuauLimits {
                timeout_ms,
                memory_bytes,
            },
        )
        .map_err(|e| ExecutorError::new("sandbox_error", e))?;

    let ext = Extension::new("ffi-sandbox", "").named("FFI Sandbox");
    let load_res = engine.load(&ext);
    if !load_res.ok() {
        return Err(ExecutorError::new("sandbox_error", load_res.error));
    }

    let eval_res = engine.evaluate("ffi-sandbox", code, name);
    let memory_used = engine.memory_used();
    if !eval_res.ok() {
        return Err(ExecutorError::new("sandbox_error", eval_res.error));
    }

    Ok(json!({
        "engine": "luau",
        "version": LuauEngine::version(),
        "ok": true,
        "value": variant_to_json(&eval_res.value),
        "memoryUsed": memory_used,
    }))
}

fn exec_wasm_list() -> Result<Value, ExecutorError> {
    let plugins: Vec<Value> = builtin_wasm_plugins()
        .into_iter()
        .map(|entry| {
            let sha256 = wasm_bytes_sha256(&entry.plugin.bytes);
            json!({
                "id": entry.plugin.id,
                "titleEn": entry.title_en,
                "titlePl": entry.title_pl,
                "titleDe": entry.title_de,
                "permissions": entry.plugin.permissions,
                "byteLen": entry.plugin.bytes.len(),
                "sha256": sha256,
            })
        })
        .collect();

    Ok(json!({
        "engine": "wasmi",
        "abiVersion": WASM_ABI_VERSION,
        "count": plugins.len(),
        "plugins": plugins,
    }))
}

fn resolve_wasm_plugin(payload: &Value) -> Result<WasmPlugin, ExecutorError> {
    let plugin_id = get_required_str(payload, "pluginId")?;
    if let Some(b64) = get_optional_str(payload, "wasmBase64") {
        let bytes = decode_b64_limited(b64, MAX_WASM_BYTES, "wasmBase64")?;
        let mut plugin = WasmPlugin::new(plugin_id, bytes);
        if let Some(perms) = payload.get("permissions").and_then(Value::as_array) {
            plugin.permissions = perms
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
        }
        return Ok(plugin);
    }
    builtin_wasm_plugin(plugin_id).ok_or_else(|| {
        ExecutorError::new(
            "plugin_not_found",
            format!("Built-in WASM plugin `{plugin_id}` not found"),
        )
    })
}

fn exec_wasm_inspect(payload: &Value) -> Result<Value, ExecutorError> {
    let plugin = resolve_wasm_plugin(payload)?;
    let language = get_optional_str(payload, "language").unwrap_or("en");
    let sha256 = wasm_bytes_sha256(&plugin.bytes);
    let byte_len = plugin.bytes.len();
    let wasmi_engine = new_wasmi_engine();
    let module = compile_module(&wasmi_engine, &plugin.id, &plugin.bytes)
        .map_err(|e| ExecutorError::new("wasm_compile_error", e))?;
    let summary = inspect_wasm_compiled(
        &wasmi_engine,
        &plugin.id,
        &plugin.name,
        &plugin.permissions,
        module,
        language,
    )
    .map_err(|e| ExecutorError::new("wasm_inspect_error", e))?;

    let commands: Vec<Value> = summary
        .commands
        .into_iter()
        .map(|c| {
            json!({
                "name": c.name,
                "label": c.label,
                "needsBlock": c.needs_block,
                "palette": c.palette,
            })
        })
        .collect();
    let views: Vec<Value> = summary
        .views
        .into_iter()
        .map(|v| {
            json!({
                "name": v.name,
                "label": v.label,
                "icon": v.icon,
                "panel": v.panel,
                "actions": v.actions,
            })
        })
        .collect();

    Ok(json!({
        "engine": "wasmi",
        "abiVersion": WASM_ABI_VERSION,
        "pluginId": plugin.id,
        "permissions": plugin.permissions,
        "byteLen": byte_len,
        "sha256": sha256,
        "commands": commands,
        "views": views,
        "hooks": summary.hooks,
    }))
}

fn exec_wasm_run_command(payload: &Value) -> Result<Value, ExecutorError> {
    let plugin = resolve_wasm_plugin(payload)?;
    let command = get_required_str(payload, "command")?;
    let language = get_optional_str(payload, "language");
    let ctx_map = match payload.get("ctx") {
        Some(v) => json_to_variant_map(v)
            .map_err(|e| ExecutorError::invalid_payload(format!("invalid `ctx`: {e}")))?,
        None => VariantMap::new(),
    };

    let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(SandboxHost::new(language)));
    let engine = WasmEngine::new();
    engine
        .start(host, WasmLimits::default())
        .map_err(|e| ExecutorError::new("wasm_start_error", e))?;
    let loaded = engine.load(&plugin);
    if !loaded.ok() {
        return Err(ExecutorError::new("wasm_load_error", loaded.error));
    }

    let res = engine.run_command(&plugin.id, command, &ctx_map);
    if !res.ok() {
        return Err(ExecutorError::new("wasm_exec_error", res.error));
    }

    Ok(json!({
        "engine": "wasmi",
        "abiVersion": WASM_ABI_VERSION,
        "ok": true,
        "pluginId": plugin.id,
        "command": command,
        "value": variant_to_json(&res.value),
    }))
}

fn exec_wasm_render_view(payload: &Value) -> Result<Value, ExecutorError> {
    let plugin = resolve_wasm_plugin(payload)?;
    let view = get_required_str(payload, "view")?;
    let language = get_optional_str(payload, "language");
    let params_map = match payload.get("params") {
        Some(v) => json_to_variant_map(v)
            .map_err(|e| ExecutorError::invalid_payload(format!("invalid `params`: {e}")))?,
        None => VariantMap::new(),
    };

    let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(SandboxHost::new(language)));
    let engine = WasmEngine::new();
    engine
        .start(host, WasmLimits::default())
        .map_err(|e| ExecutorError::new("wasm_start_error", e))?;
    let loaded = engine.load(&plugin);
    if !loaded.ok() {
        return Err(ExecutorError::new("wasm_load_error", loaded.error));
    }

    let res = engine.render(&plugin.id, view, &params_map);
    if !res.ok() {
        return Err(ExecutorError::new("wasm_exec_error", res.error));
    }

    Ok(json!({
        "engine": "wasmi",
        "abiVersion": WASM_ABI_VERSION,
        "ok": true,
        "pluginId": plugin.id,
        "view": view,
        "value": variant_to_json(&res.value),
    }))
}

// ---- Shared subprocess & temp-dir helpers -------------------------------------------------------

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Result<Self, ExecutorError> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("brulion-ffi-{label}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).map_err(|e| {
            ExecutorError::new(
                "temp_dir_error",
                format!("Failed to create temp directory for `{label}`: {e}"),
            )
        })?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        #[cfg(windows)]
        let candidates = [dir.join(format!("{name}.exe")), dir.join(name)];
        #[cfg(not(windows))]
        let candidates = [dir.join(name)];
        for candidate in candidates {
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn read_file_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>, ExecutorError> {
    let file = std::fs::File::open(path).map_err(|e| {
        ExecutorError::new(
            "file_read_error",
            format!("Failed to read output file: {e}"),
        )
    })?;
    let mut buf = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| {
            ExecutorError::new("file_read_error", format!("Failed to read output: {e}"))
        })?;
    if buf.len() as u64 > max_bytes {
        return Err(ExecutorError::new(
            "output_too_large",
            format!("Tool output exceeded {max_bytes} bytes"),
        ));
    }
    Ok(buf)
}

fn run_tool_argv(
    program: &Path,
    args: &[&str],
    label: &str,
) -> Result<(Vec<u8>, Vec<u8>), ExecutorError> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            ExecutorError::new(
                "tool_spawn_failed",
                format!("Failed to spawn `{label}`: {e}"),
            )
        })?;
    let mut stdout_buf = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        stdout
            .take(MAX_TOOL_OUTPUT_BYTES + 1)
            .read_to_end(&mut stdout_buf)
            .map_err(|e| ExecutorError::new("tool_read_failed", e.to_string()))?;
    }
    let mut stderr_buf = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        let _ = stderr.take(16 * 1024).read_to_end(&mut stderr_buf);
    }
    let status = child
        .wait()
        .map_err(|e| ExecutorError::new("tool_wait_failed", e.to_string()))?;
    if !status.success() {
        let msg = String::from_utf8_lossy(&stderr_buf).trim().to_owned();
        return Err(ExecutorError::new(
            "tool_failed",
            if msg.is_empty() {
                format!("`{label}` exited with status {status}")
            } else {
                msg
            },
        ));
    }
    if stdout_buf.len() as u64 > MAX_TOOL_OUTPUT_BYTES {
        stdout_buf.truncate(MAX_TOOL_OUTPUT_BYTES as usize);
    }
    Ok((stdout_buf, stderr_buf))
}

// ---- 2. PDF codec executor (brulion-pdfoutline + brulion-app-pdf + brulion-docscan) ------------

fn exec_pdf_codec(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_pdf_codec_required")?;
    let op = get_required_str(payload, "op")?;
    match op {
        "pdf_outline" => exec_pdf_outline(payload),
        "pdf_annotations" | "pdf_read_annotations" => exec_pdf_annotations(payload),
        "pdf_add_annotations" => exec_pdf_add_annotations(payload),
        "pdf_search_text" => exec_pdf_search_text(payload),
        "docscan_to_pdf" | "docscan_save_pages_pdf" => exec_docscan_to_pdf(payload),
        "pdf_render_page" => exec_pdf_render_page(payload),
        other => Err(ExecutorError::new(
            "unsupported_pdf_op",
            format!("Unsupported PDF codec op `{other}`"),
        )),
    }
}

fn require_pdf_bytes(payload: &Value) -> Result<Vec<u8>, ExecutorError> {
    let b64 = get_required_str(payload, "pdfBase64")?;
    let bytes = decode_b64_limited(b64, MAX_BINARY_INPUT_BYTES, "pdfBase64")?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(ExecutorError::new(
            "invalid_pdf",
            "Input bytes do not begin with a `%PDF-` header",
        ));
    }
    Ok(bytes)
}

fn exec_pdf_outline(payload: &Value) -> Result<Value, ExecutorError> {
    let bytes = require_pdf_bytes(payload)?;
    let entries: Vec<Value> = read_outline(&bytes, &PdfLimits::default())
        .into_iter()
        .map(|entry| {
            json!({
                "title": entry.title,
                "level": entry.level,
                "page": entry.page,
                "top": entry.top,
            })
        })
        .collect();
    Ok(json!({
        "codec": "brulion-pdfoutline",
        "count": entries.len(),
        "entries": entries,
    }))
}

fn exec_pdf_annotations(payload: &Value) -> Result<Value, ExecutorError> {
    let bytes = require_pdf_bytes(payload)?;
    let annotations: Vec<Value> = read_annotations(&bytes, &PdfLimits::default())
        .into_iter()
        .map(|ann| {
            json!({
                "page": ann.page,
                "index": ann.index,
                "kind": ann.kind,
                "text": ann.text,
                "author": ann.author,
                "rect": {
                    "x": ann.area.x,
                    "y": ann.area.y,
                    "width": ann.area.width(),
                    "height": ann.area.height(),
                },
            })
        })
        .collect();
    Ok(json!({
        "codec": "brulion-pdfoutline",
        "count": annotations.len(),
        "annotations": annotations,
    }))
}

fn parse_unit_f64(obj: &Value, key: &str, default: f64) -> Result<f64, ExecutorError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => {
            let n = v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| {
                ExecutorError::invalid_payload(format!("`{key}` must be a finite number"))
            })?;
            Ok(n.clamp(0.0, 1.0))
        }
    }
}

fn exec_pdf_add_annotations(payload: &Value) -> Result<Value, ExecutorError> {
    let bytes = require_pdf_bytes(payload)?;
    let arr = payload
        .get("annotations")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| ExecutorError::invalid_payload("missing non-empty array `annotations`"))?;
    if arr.len() > 200 {
        return Err(ExecutorError::invalid_payload(
            "too many annotations in one request (max 200)",
        ));
    }

    let mut new_anns = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let kind = match item
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("highlight")
        {
            "highlight" | "Highlight" => NewAnnotationKind::Highlight,
            "note" | "Note" | "text" | "Text" => NewAnnotationKind::Note,
            other => {
                return Err(ExecutorError::invalid_payload(format!(
                    "annotations[{idx}].kind `{other}` must be `highlight` or `note`"
                )));
            }
        };
        let page = item
            .get("page")
            .and_then(Value::as_i64)
            .filter(|&p| p >= 1 && p <= i64::from(i32::MAX))
            .ok_or_else(|| {
                ExecutorError::invalid_payload(format!(
                    "annotations[{idx}].page must be a positive integer"
                ))
            })? as i32;
        let areas_arr = item
            .get("areas")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
            .ok_or_else(|| {
                ExecutorError::invalid_payload(format!(
                    "annotations[{idx}].areas must be a non-empty array"
                ))
            })?;
        let text = item
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let author = item
            .get("author")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let (red, green, blue) = if let Some(color) = item.get("color") {
            (
                parse_unit_f64(color, "r", 1.0)?,
                parse_unit_f64(color, "g", 0.85)?,
                parse_unit_f64(color, "b", 0.2)?,
            )
        } else {
            (1.0, 0.85, 0.2)
        };
        let mut ann = NewAnnotation {
            kind,
            page,
            areas: Vec::with_capacity(areas_arr.len()),
            text,
            author,
            when: None,
            red,
            green,
            blue,
        };
        for (ai, rect_val) in areas_arr.iter().enumerate() {
            let x = parse_unit_f64(rect_val, "x", 0.0)?;
            let y = parse_unit_f64(rect_val, "y", 0.0)?;
            let w = parse_unit_f64(rect_val, "width", 0.1)?;
            let h = parse_unit_f64(rect_val, "height", 0.03)?;
            if kind == NewAnnotationKind::Highlight && (w <= 0.0 || h <= 0.0) {
                return Err(ExecutorError::invalid_payload(format!(
                    "annotations[{idx}].areas[{ai}] highlight rect must have positive width and height"
                )));
            }
            ann.areas.push(Default::default());
            if let Some(rect) = ann.areas.last_mut() {
                rect.x = x;
                rect.y = y;
                rect.w = w;
                rect.h = h;
            }
        }
        new_anns.push(ann);
    }

    let updated =
        pdf_add_annotations_raw(&bytes, &new_anns, &PdfLimits::default()).map_err(|err| {
            let code = match err {
                AnnotateError::NotPdf => "invalid_pdf",
                AnnotateError::Encrypted => "pdf_encrypted",
                AnnotateError::Page => "invalid_page",
                AnnotateError::Unreadable => "pdf_unreadable",
                AnnotateError::Annotation => "invalid_annotation",
            };
            ExecutorError::new(
                code,
                format!("Failed to add PDF annotations ({})", err.code()),
            )
        })?;

    Ok(json!({
        "codec": "brulion-pdfoutline",
        "addedCount": new_anns.len(),
        "byteLen": updated.len(),
        "pdfBase64": encode_base64(&updated),
    }))
}

fn exec_pdf_search_text(payload: &Value) -> Result<Value, ExecutorError> {
    let text = get_optional_str(payload, "text")
        .ok_or_else(|| ExecutorError::invalid_payload("missing string `text`"))?;
    let query = get_required_str(payload, "query")?;
    let max_hits = payload
        .get("maxHits")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_PDF_SEARCH_HITS as u64)
        .clamp(1, MAX_PDF_SEARCH_HITS as u64) as usize;
    let ranges = find_pdf_text(text, query, max_hits);
    let hits: Vec<Value> = ranges
        .into_iter()
        .map(|r| {
            let end = r.end().min(text.len());
            let slice = text.get(r.start..end).unwrap_or("");
            json!({
                "start": r.start,
                "length": r.length,
                "end": end,
                "matchText": slice,
            })
        })
        .collect();
    Ok(json!({
        "codec": "brulion-app-pdf",
        "count": hits.len(),
        "hits": hits,
    }))
}

fn available_pdf_raster_tool() -> Option<(&'static str, PathBuf)> {
    if let Some(p) = find_in_path("pdftoppm") {
        return Some(("pdftoppm", p));
    }
    if let Some(p) = find_in_path("mutool") {
        return Some(("mutool", p));
    }
    None
}

fn exec_pdf_render_page(payload: &Value) -> Result<Value, ExecutorError> {
    let bytes = require_pdf_bytes(payload)?;
    let page = payload
        .get("page")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1) as u32;
    let dpi = payload
        .get("dpi")
        .and_then(Value::as_u64)
        .unwrap_or(150)
        .clamp(36, 300) as u32;

    let Some((renderer, bin)) = available_pdf_raster_tool() else {
        return Err(ExecutorError::new(
            "host_pdf_renderer_unavailable",
            "Neither `pdftoppm` nor `mutool` is installed on PATH; attach a platform PDF renderer (PDFKit/PdfRenderer/pdfium) or install poppler-utils/mupdf-tools",
        ));
    };

    let tmp = TempDirGuard::new("pdf-render")?;
    let input_path = tmp.path().join("input.pdf");
    std::fs::write(&input_path, &bytes).map_err(|e| {
        ExecutorError::new("temp_write_error", format!("Failed to write temp PDF: {e}"))
    })?;
    let input_str = input_path.to_string_lossy().into_owned();
    let dpi_str = dpi.to_string();
    let page_str = page.to_string();

    let out_png_path = if renderer == "pdftoppm" {
        let prefix = tmp.path().join("page");
        let prefix_str = prefix.to_string_lossy().into_owned();
        run_tool_argv(
            &bin,
            &[
                "-png",
                "-r",
                &dpi_str,
                "-f",
                &page_str,
                "-l",
                &page_str,
                "-singlefile",
                &input_str,
                &prefix_str,
            ],
            "pdftoppm",
        )?;
        tmp.path().join("page.png")
    } else {
        let out_path = tmp.path().join("page.png");
        let out_str = out_path.to_string_lossy().into_owned();
        run_tool_argv(
            &bin,
            &[
                "draw", "-q", "-F", "png", "-r", &dpi_str, "-o", &out_str, &input_str, &page_str,
            ],
            "mutool",
        )?;
        out_path
    };

    let png_bytes = read_file_bounded(&out_png_path, MAX_BINARY_INPUT_BYTES as u64)?;
    let (width, height) = parse_png_ihdr(&png_bytes)
        .map(|(w, h, _, _)| (w, h))
        .ok_or_else(|| {
            ExecutorError::new(
                "invalid_png_output",
                format!("`{renderer}` did not produce a valid PNG image"),
            )
        })?;

    Ok(json!({
        "renderer": renderer,
        "page": page,
        "dpi": dpi,
        "width": width,
        "height": height,
        "byteLen": png_bytes.len(),
        "pngBase64": encode_base64(&png_bytes),
    }))
}

fn exec_docscan_to_pdf(payload: &Value) -> Result<Value, ExecutorError> {
    let arr = payload
        .get("pagesJpegBase64")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| {
            ExecutorError::invalid_payload("missing non-empty array `pagesJpegBase64`")
        })?;
    if arr.len() > MAX_DOCSCAN_PAGES {
        return Err(ExecutorError::invalid_payload(format!(
            "too many pages ({}, max {MAX_DOCSCAN_PAGES})",
            arr.len()
        )));
    }
    let mut pages = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let b64 = item.as_str().ok_or_else(|| {
            ExecutorError::invalid_payload(format!("pagesJpegBase64[{idx}] must be a string"))
        })?;
        let bytes = decode_b64_limited(b64, MAX_BINARY_INPUT_BYTES, "pagesJpegBase64")?;
        if jpeg_info(&bytes).is_none() {
            return Err(ExecutorError::new(
                "invalid_jpeg",
                format!("pagesJpegBase64[{idx}] is not a valid JPEG frame"),
            ));
        }
        pages.push(bytes);
    }
    let pdf = scan_pdf(&pages);
    if pdf.is_empty() {
        return Err(ExecutorError::new(
            "pdf_encode_error",
            "brulion-docscan failed to encode PDF from provided JPEG pages",
        ));
    }
    Ok(json!({
        "codec": "brulion-docscan",
        "pageCount": pages.len(),
        "byteLen": pdf.len(),
        "pdfBase64": encode_base64(&pdf),
    }))
}

// ---- 3. Image codec executor (image crate JPEG + PNG IHDR + brulion-docscan) -------------------

fn exec_image_codec(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_image_codec_required")?;
    let op = get_required_str(payload, "op")?;
    match op {
        "inspect_image" => exec_inspect_image(payload),
        "docscan_detect_corners" => exec_docscan_detect_corners(payload),
        "docscan_process_page" => exec_docscan_process_page(payload),
        other => Err(ExecutorError::new(
            "unsupported_image_op",
            format!("Unsupported image codec op `{other}`"),
        )),
    }
}

/// Parses a PNG IHDR header cleanly without needing the `png` feature in `image`.
fn parse_png_ihdr(bytes: &[u8]) -> Option<(u32, u32, u8, u8)> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 29 || &bytes[..8] != PNG_SIG {
        return None;
    }
    let chunk_len = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if chunk_len != 13 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width == 0 || height == 0 {
        return None;
    }
    let bit_depth = bytes[24];
    let color_type = bytes[25];
    Some((width, height, bit_depth, color_type))
}

fn color_type_label(ct: ColorType) -> &'static str {
    match ct {
        ColorType::L8 => "l8",
        ColorType::La8 => "la8",
        ColorType::Rgb8 => "rgb8",
        ColorType::Rgba8 => "rgba8",
        ColorType::L16 => "l16",
        ColorType::La16 => "la16",
        ColorType::Rgb16 => "rgb16",
        ColorType::Rgba16 => "rgba16",
        ColorType::Rgb32F => "rgb32f",
        ColorType::Rgba32F => "rgba32f",
        _ => "unknown",
    }
}

fn exec_inspect_image(payload: &Value) -> Result<Value, ExecutorError> {
    let b64 = get_required_str(payload, "imageBase64")?;
    let bytes = decode_b64_limited(b64, MAX_BINARY_INPUT_BYTES, "imageBase64")?;

    if let Some((width, height, bit_depth, color_type)) = parse_png_ihdr(&bytes) {
        return Ok(json!({
            "codec": "png-ihdr",
            "format": "png",
            "width": width,
            "height": height,
            "bitDepth": bit_depth,
            "colorType": color_type,
            "byteLen": bytes.len(),
        }));
    }

    if let Ok(decoded) = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg) {
        let info = jpeg_info(&bytes);
        return Ok(json!({
            "codec": "image-jpeg",
            "format": "jpeg",
            "width": decoded.width(),
            "height": decoded.height(),
            "colorType": color_type_label(decoded.color()),
            "components": info.map(|i| i.components),
            "byteLen": bytes.len(),
        }));
    }

    Err(ExecutorError::new(
        "unsupported_image_format",
        "Image must be a valid JPEG or PNG buffer",
    ))
}

fn decode_rgb_image_for_docscan(payload: &Value) -> Result<brulion_docscan::Rgb, ExecutorError> {
    if let Some(b64) = get_optional_str(payload, "imageBase64") {
        let bytes = decode_b64_limited(b64, MAX_BINARY_INPUT_BYTES, "imageBase64")?;
        let img = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg)
            .map_err(|e| ExecutorError::new("invalid_image", format!("JPEG decode failed: {e}")))?;
        let width = img.width();
        let height = img.height();
        let total = (width as usize).saturating_mul(height as usize);
        if total == 0 || total > MAX_IMAGE_PIXELS {
            return Err(ExecutorError::invalid_payload(
                "image dimensions exceed safety limit",
            ));
        }
        let rgb8 = img.to_rgb8();
        let mut out = brulion_docscan::Rgb::filled(width as i32, height as i32, 0);
        for (idx, pixel) in rgb8.pixels().enumerate() {
            out.pixels[idx] = brulion_docscan::rgb(
                i32::from(pixel[0]),
                i32::from(pixel[1]),
                i32::from(pixel[2]),
            );
        }
        return Ok(out);
    }

    let width = payload
        .get("width")
        .and_then(Value::as_i64)
        .filter(|&w| w > 0 && w <= 4096)
        .ok_or_else(|| ExecutorError::invalid_payload("missing valid `width` (1..=4096)"))?
        as i32;
    let height = payload
        .get("height")
        .and_then(Value::as_i64)
        .filter(|&h| h > 0 && h <= 4096)
        .ok_or_else(|| ExecutorError::invalid_payload("missing valid `height` (1..=4096)"))?
        as i32;
    let pixels_b64 = get_required_str(payload, "pixelsBase64")?;
    let expected_gray = (width as usize) * (height as usize);
    let expected_rgb = expected_gray * 3;
    let raw = decode_b64_limited(pixels_b64, expected_rgb, "pixelsBase64")?;
    let mut out = brulion_docscan::Rgb::filled(width, height, 0);
    if raw.len() == expected_gray {
        for (idx, &v) in raw.iter().enumerate() {
            let g = i32::from(v);
            out.pixels[idx] = brulion_docscan::rgb(g, g, g);
        }
    } else if raw.len() == expected_rgb {
        for (idx, chunk) in raw.as_chunks::<3>().0.iter().enumerate() {
            out.pixels[idx] = brulion_docscan::rgb(
                i32::from(chunk[0]),
                i32::from(chunk[1]),
                i32::from(chunk[2]),
            );
        }
    } else {
        return Err(ExecutorError::invalid_payload(format!(
            "pixelsBase64 length {} does not match gray ({expected_gray}) or RGB ({expected_rgb})",
            raw.len()
        )));
    }
    Ok(out)
}

fn parse_quad_from_payload(
    payload: &Value,
    width: i32,
    height: i32,
) -> Result<Quad, ExecutorError> {
    if let Some(arr) = payload.get("corners").and_then(Value::as_array) {
        if arr.len() != 4 {
            return Err(ExecutorError::invalid_payload(
                "`corners` must contain exactly 4 {x, y} points",
            ));
        }
        let mut pts = [Point::default(); 4];
        for (i, item) in arr.iter().enumerate() {
            let x = item.get("x").and_then(Value::as_f64).ok_or_else(|| {
                ExecutorError::invalid_payload(format!("corners[{i}].x must be a number"))
            })?;
            let y = item.get("y").and_then(Value::as_f64).ok_or_else(|| {
                ExecutorError::invalid_payload(format!("corners[{i}].y must be a number"))
            })?;
            if !x.is_finite() || !y.is_finite() {
                return Err(ExecutorError::invalid_payload(
                    "corner coordinates must be finite",
                ));
            }
            pts[i] = Point::new(x, y);
        }
        return Ok(order_corners(&pts));
    }
    Ok([
        Point::new(0.0, 0.0),
        Point::new(f64::from(width), 0.0),
        Point::new(f64::from(width), f64::from(height)),
        Point::new(0.0, f64::from(height)),
    ])
}

fn exec_docscan_detect_corners(payload: &Value) -> Result<Value, ExecutorError> {
    let rgb = decode_rgb_image_for_docscan(payload)?;
    let gray = brulion_docscan::to_gray(&rgb);
    let detected = detect_document(&gray);
    let corners_json = detected.map(|quad| {
        quad.iter()
            .map(|p| json!({ "x": p.x, "y": p.y }))
            .collect::<Vec<_>>()
    });
    Ok(json!({
        "codec": "brulion-docscan",
        "width": gray.width,
        "height": gray.height,
        "detected": corners_json.is_some(),
        "corners": corners_json,
    }))
}

fn exec_docscan_process_page(payload: &Value) -> Result<Value, ExecutorError> {
    let rgb = decode_rgb_image_for_docscan(payload)?;
    let quad = parse_quad_from_payload(payload, rgb.width, rgb.height)?;
    let look_str = get_optional_str(payload, "look").unwrap_or("document");
    let look = look_named(look_str).ok_or_else(|| {
        ExecutorError::invalid_payload(format!(
            "invalid `look` `{look_str}` (expected original, document, or blackwhite)"
        ))
    })?;
    let max_side = payload
        .get("maxSide")
        .and_then(Value::as_i64)
        .unwrap_or(i64::from(DEFAULT_DOCSCAN_SIDE))
        .clamp(64, i64::from(MAX_DOCSCAN_SIDE)) as i32;

    let straight = straighten(&rgb, &quad, max_side);
    if straight.is_null() {
        return Err(ExecutorError::new(
            "docscan_error",
            "Failed to straighten page (corners must form a valid convex quad)",
        ));
    }
    let processed = if look == Look::Original {
        straight
    } else {
        apply_look(&straight, look)
    };
    if processed.is_null() {
        return Err(ExecutorError::new(
            "docscan_error",
            "Failed to apply scan look filter",
        ));
    }

    let mut out_img = RgbImage::new(processed.width as u32, processed.height as u32);
    for (idx, pixel) in out_img.pixels_mut().enumerate() {
        let px = processed.pixels[idx];
        *pixel = image::Rgb([
            brulion_docscan::red(px) as u8,
            brulion_docscan::green(px) as u8,
            brulion_docscan::blue(px) as u8,
        ]);
    }
    let mut jpeg_bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(Cursor::new(&mut jpeg_bytes), 85);
    encoder
        .encode_image(&out_img)
        .map_err(|e| ExecutorError::new("jpeg_encode_error", e.to_string()))?;

    Ok(json!({
        "codec": "brulion-docscan",
        "look": look_name(look),
        "width": processed.width,
        "height": processed.height,
        "byteLen": jpeg_bytes.len(),
        "jpegBase64": encode_base64(&jpeg_bytes),
    }))
}

// ---- 4. Pure-Rust TLS/HTTPS executor (ureq + rustls + SSRF guard + brulion-webhook) ------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedHttpsTarget {
    host: String,
    port: u16,
}

fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_forbidden_ipv4(mapped);
            }
            let seg = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00 // fc00::/7 unique local
                || (seg[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
                || (seg[0] & 0xffc0) == 0xfec0 // fec0::/10 site-local
        }
    }
}

fn is_forbidden_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || o[0] == 0 // 0.0.0.0/8
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 CGNAT/Tailscale
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24 IETF protocol assignments
}

fn is_ambiguous_ipv4_literal(host: &str) -> bool {
    // Reject single-integer decimal (`2130706433`), hex (`0x7f000001`), or leading-zero octal
    // (`0177.0.0.1`) IPv4 spellings that some resolvers treat as loopback.
    let trimmed = host.trim_end_matches('.');
    if trimmed.is_empty() {
        return false;
    }
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.iter().all(|p| {
        p.starts_with("0x")
            || p.starts_with("0X")
            || (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    }) {
        if parts.len() != 4 {
            return true;
        }
        return parts.iter().any(|p| {
            p.starts_with("0x") || p.starts_with("0X") || (p.len() > 1 && p.starts_with('0'))
        });
    }
    false
}

fn validate_remote_url_ssrf(raw_url: &str) -> Result<ParsedHttpsTarget, ExecutorError> {
    let url = raw_url.trim();
    if url.is_empty() || url.bytes().any(|b| b < 0x20 || b == 0x7f || b == b'\\') {
        return Err(ExecutorError::invalid_payload(
            "URL is empty or contains forbidden control characters or backslashes",
        ));
    }
    let Some(scheme_sep) = url.find("://") else {
        return Err(ExecutorError::invalid_payload(
            "URL must include an explicit scheme (https://)",
        ));
    };
    let scheme = url[..scheme_sep].to_ascii_lowercase();
    if scheme == "http" {
        return Err(ExecutorError::new(
            "plaintext_http_rejected",
            "Plaintext http:// is forbidden; remote requests require https://",
        ));
    }
    if scheme != "https" {
        return Err(ExecutorError::new(
            "invalid_scheme",
            format!("Scheme `{scheme}://` is forbidden; only https:// is allowed"),
        ));
    }

    let after_scheme = &url[scheme_sep + 3..];
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if authority.is_empty() {
        return Err(ExecutorError::invalid_payload("URL is missing host"));
    }
    if authority.contains('@') {
        return Err(ExecutorError::new(
            "ssrf_blocked",
            "URLs with embedded userinfo (`@`) are forbidden",
        ));
    }
    if authority.chars().any(char::is_whitespace) {
        return Err(ExecutorError::invalid_payload(
            "URL host must not contain whitespace",
        ));
    }

    let (host_raw, port) = if authority.starts_with('[') {
        let Some(end_bracket) = authority.find(']') else {
            return Err(ExecutorError::invalid_payload("unclosed IPv6 host bracket"));
        };
        let host_part = &authority[1..end_bracket];
        let rest = &authority[end_bracket + 1..];
        let port = if rest.is_empty() {
            443
        } else if let Some(p_str) = rest.strip_prefix(':') {
            p_str
                .parse::<u16>()
                .ok()
                .filter(|&p| p > 0)
                .ok_or_else(|| ExecutorError::invalid_payload("invalid URL port"))?
        } else {
            return Err(ExecutorError::invalid_payload("malformed IPv6 authority"));
        };
        (host_part, port)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port = p_str
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .ok_or_else(|| ExecutorError::invalid_payload("invalid URL port"))?;
        (h, port)
    } else {
        (authority, 443)
    };

    if host_raw.is_empty() {
        return Err(ExecutorError::invalid_payload("URL host is empty"));
    }
    if is_ambiguous_ipv4_literal(host_raw) {
        return Err(ExecutorError::new(
            "ssrf_blocked",
            format!("Blocked ambiguous IPv4 literal `{host_raw}`"),
        ));
    }
    if is_private_host(host_raw) {
        return Err(ExecutorError::new(
            "ssrf_blocked",
            format!("Blocked private, loopback, or local host `{host_raw}`"),
        ));
    }
    if let Ok(ip) = host_raw.parse::<IpAddr>()
        && is_forbidden_ip(ip)
    {
        return Err(ExecutorError::new(
            "ssrf_blocked",
            format!("Blocked non-public IP address `{ip}`"),
        ));
    }
    if let Ok(v6) = host_raw.parse::<Ipv6Addr>()
        && is_forbidden_ip(IpAddr::V6(v6))
    {
        return Err(ExecutorError::new(
            "ssrf_blocked",
            format!("Blocked non-public IPv6 address `{v6}`"),
        ));
    }

    Ok(ParsedHttpsTarget {
        host: host_raw.to_owned(),
        port,
    })
}

fn verify_dns_addresses_public(target: &ParsedHttpsTarget) -> Result<(), ExecutorError> {
    let addrs = (target.host.as_str(), target.port)
        .to_socket_addrs()
        .map_err(|e| {
            ExecutorError::new(
                "dns_resolution_failed",
                format!("DNS resolution failed for `{}`: {e}", target.host),
            )
        })?;
    let mut saw_any = false;
    for sock in addrs {
        saw_any = true;
        if is_forbidden_ip(sock.ip()) {
            return Err(ExecutorError::new(
                "ssrf_blocked",
                format!(
                    "Host `{}` resolved to forbidden non-public IP `{}`",
                    target.host,
                    sock.ip()
                ),
            ));
        }
    }
    if !saw_any {
        return Err(ExecutorError::new(
            "dns_resolution_failed",
            format!("Host `{}` resolved to no addresses", target.host),
        ));
    }
    Ok(())
}

#[allow(deprecated)]
fn tls_agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            let native = rustls_native_certs::load_native_certs();
            let certs: Vec<Certificate<'static>> = native
                .certs
                .iter()
                .map(|der| Certificate::from_der(der.as_ref()).to_owned())
                .collect();
            let roots = if certs.is_empty() {
                RootCerts::WebPki
            } else {
                RootCerts::Specific(Arc::new(certs))
            };
            let tls = TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(roots)
                .unversioned_rustls_crypto_provider(Arc::new(
                    rustls::crypto::ring::default_provider(),
                ))
                .build();
            let config = ureq::Agent::config_builder()
                .tls_config(tls)
                .http_status_as_error(false)
                .max_redirects(0)
                .user_agent(format!(
                    "Brulion/{} brulion-platform-ffi",
                    env!("CARGO_PKG_VERSION")
                ))
                .build();
            config.new_agent()
        })
        .clone()
}

fn exec_tls(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_tls_required")?;

    let op = get_optional_str(payload, "op").unwrap_or_else(|| {
        if payload.get("url").is_some() {
            "request"
        } else {
            ""
        }
    });

    match op {
        "validate_url" => {
            let url = get_required_str(payload, "url")?;
            let target = validate_remote_url_ssrf(url)?;
            Ok(json!({
                "ok": true,
                "scheme": "https",
                "host": target.host,
                "port": target.port,
                "ssrfSafe": true,
            }))
        }
        "webhook_new_token" => Ok(json!({
            "ok": true,
            "token": new_token(),
        })),
        "webhook_mask_paths" => {
            let text = get_required_str(payload, "text")?;
            Ok(json!({
                "ok": true,
                "masked": mask_paths(text),
            }))
        }
        "request" => exec_https_request(payload),
        other => Err(ExecutorError::new(
            "unsupported_tls_op",
            format!("Unsupported TLS op `{other}`"),
        )),
    }
}

fn exec_https_request(payload: &Value) -> Result<Value, ExecutorError> {
    let url = get_required_str(payload, "url")?;
    let target = validate_remote_url_ssrf(url)?;
    verify_dns_addresses_public(&target)?;

    let method = get_optional_str(payload, "method")
        .unwrap_or("GET")
        .trim()
        .to_ascii_uppercase();
    if !matches!(
        method.as_str(),
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE"
    ) {
        return Err(ExecutorError::invalid_payload(format!(
            "unsupported HTTP method `{method}`"
        )));
    }

    let timeout_ms = payload
        .get("timeoutMs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_HTTP_TIMEOUT_MS)
        .clamp(MIN_HTTP_TIMEOUT_MS, MAX_HTTP_TIMEOUT_MS);
    let body_bytes = if let Some(body_str) = get_optional_str(payload, "body") {
        body_str.as_bytes().to_vec()
    } else if let Some(body_b64) = get_optional_str(payload, "bodyBase64") {
        decode_b64_limited(body_b64, MAX_BINARY_INPUT_BYTES, "bodyBase64")?
    } else {
        Vec::new()
    };

    let mut req_builder = ureq::http::Request::builder()
        .method(method.as_str())
        .uri(url.trim());
    if let Some(headers) = payload.get("headers").and_then(Value::as_object) {
        for (k, v) in headers {
            if let Some(val) = v.as_str() {
                req_builder = req_builder.header(k.as_str(), val);
            }
        }
    }

    use ureq::RequestExt;
    let agent = tls_agent();
    let timeout = Duration::from_millis(timeout_ms);
    let response_result = if body_bytes.is_empty() {
        let req = req_builder
            .body(())
            .map_err(|e| ExecutorError::invalid_payload(mask_paths(&e.to_string())))?;
        req.with_agent(&agent)
            .configure()
            .timeout_global(Some(timeout))
            .run()
    } else {
        let req = req_builder
            .body(body_bytes)
            .map_err(|e| ExecutorError::invalid_payload(mask_paths(&e.to_string())))?;
        req.with_agent(&agent)
            .configure()
            .timeout_global(Some(timeout))
            .run()
    };

    let mut response = response_result.map_err(|err| {
        let code = match err {
            ureq::Error::Timeout(_) => "http_timeout",
            _ => "http_transport_error",
        };
        ExecutorError::new(code, mask_paths(&err.to_string()))
    })?;

    let status = response.status().as_u16();
    let http_version = match response.version() {
        ureq::http::Version::HTTP_2 => "h2",
        ureq::http::Version::HTTP_11 => "http/1.1",
        ureq::http::Version::HTTP_10 => "http/1.0",
        _ => "unknown",
    };

    let mut resp_headers = Map::new();
    for (name, value) in response.headers() {
        if let Ok(s) = value.to_str() {
            resp_headers.insert(name.as_str().to_owned(), Value::String(s.to_owned()));
        }
    }

    let mut buf = Vec::new();
    let mut reader = response
        .body_mut()
        .as_reader()
        .take(MAX_HTTP_RESPONSE_BYTES + 1);
    reader
        .read_to_end(&mut buf)
        .map_err(|e| ExecutorError::new("http_read_error", mask_paths(&e.to_string())))?;
    let truncated = buf.len() as u64 > MAX_HTTP_RESPONSE_BYTES;
    if truncated {
        buf.truncate(MAX_HTTP_RESPONSE_BYTES as usize);
    }

    let (body, body_encoding) = match String::from_utf8(buf) {
        Ok(text) => (text, "utf8"),
        Err(err) => (encode_base64(&err.into_bytes()), "base64"),
    };

    Ok(json!({
        "transport": "ureq+rustls",
        "status": status,
        "httpVersion": http_version,
        "headers": resp_headers,
        "body": body,
        "bodyEncoding": body_encoding,
        "truncated": truncated,
        "byteLen": body.len(),
    }))
}

// ---- 5. Process runtime executor (read-only git via explicit argv, zero shell) -----------------

fn exec_process_runtime(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_process_runtime_required")?;
    let op = get_required_str(payload, "op")?;
    match op {
        "git_status" => exec_git_status(payload),
        "git_log" => exec_git_log(payload),
        "git_branches" => exec_git_branches(payload),
        "git_diff" => exec_git_diff(payload),
        other => Err(ExecutorError::new(
            "unsupported_process_op",
            format!("Process runtime operation `{other}` is not allowed or not attached"),
        )),
    }
}

fn validate_repo_path(payload: &Value) -> Result<PathBuf, ExecutorError> {
    let raw = get_required_str(payload, "repoPath")?;
    if raw.contains('\0') {
        return Err(ExecutorError::invalid_payload(
            "repoPath contains a NUL byte",
        ));
    }
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err(ExecutorError::invalid_payload(
            "repoPath must be an absolute path",
        ));
    }
    let canonical = std::fs::canonicalize(path).map_err(|e| {
        ExecutorError::new(
            "repo_not_found",
            format!("Cannot open repository `{raw}`: {e}"),
        )
    })?;
    if !canonical.is_dir() {
        return Err(ExecutorError::invalid_payload(
            "repoPath must be a directory",
        ));
    }
    Ok(canonical)
}

fn run_git_argv(repo: &Path, args: &[&str], max_bytes: usize) -> Result<Vec<u8>, ExecutorError> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| ExecutorError::new("git_spawn_failed", format!("Failed to spawn git: {e}")))?;

    let mut stdout_buf = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        stdout
            .take((max_bytes as u64) + 1)
            .read_to_end(&mut stdout_buf)
            .map_err(|e| ExecutorError::new("git_read_failed", e.to_string()))?;
    }
    let mut stderr_buf = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        let _ = stderr.take(16 * 1024).read_to_end(&mut stderr_buf);
    }

    let status = child
        .wait()
        .map_err(|e| ExecutorError::new("git_wait_failed", e.to_string()))?;
    if !status.success() {
        let msg = String::from_utf8_lossy(&stderr_buf).trim().to_owned();
        return Err(ExecutorError::new(
            "git_failed",
            if msg.is_empty() {
                format!("git exited with status {status}")
            } else {
                msg
            },
        ));
    }
    if stdout_buf.len() > max_bytes {
        stdout_buf.truncate(max_bytes);
    }
    Ok(stdout_buf)
}

fn exec_git_status(payload: &Value) -> Result<Value, ExecutorError> {
    let repo = validate_repo_path(payload)?;
    let stdout = run_git_argv(
        &repo,
        &["status", "--porcelain=v2", "--branch", "-z"],
        MAX_GIT_STDOUT_BYTES,
    )?;
    let status = parse_status(&stdout);
    let entries: Vec<Value> = status
        .entries
        .into_iter()
        .map(|e| {
            json!({
                "kind": format!("{:?}", e.kind).to_ascii_lowercase(),
                "staged": e.staged.to_string(),
                "unstaged": e.unstaged.to_string(),
                "path": e.path,
                "oldPath": e.old_path,
                "score": e.score,
                "submodule": e.submodule,
            })
        })
        .collect();

    Ok(json!({
        "runtime": "git",
        "repoPath": repo.to_string_lossy(),
        "branch": {
            "oid": status.branch.oid,
            "head": status.branch.head,
            "detached": status.branch.detached,
            "initial": status.branch.initial,
            "upstream": status.branch.upstream,
            "ahead": status.branch.ahead,
            "behind": status.branch.behind,
        },
        "entries": entries,
        "skipped": status.skipped,
    }))
}

fn exec_git_log(payload: &Value) -> Result<Value, ExecutorError> {
    let repo = validate_repo_path(payload)?;
    let limit = payload
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 200);
    let limit_arg = limit.to_string();
    let format_arg = format!("--format={}", log_format());
    let stdout = run_git_argv(
        &repo,
        &["log", "-n", &limit_arg, &format_arg, "-z"],
        MAX_GIT_STDOUT_BYTES,
    )?;
    let commits: Vec<Value> = parse_log(&stdout)
        .into_iter()
        .map(|c| {
            json!({
                "oid": c.oid,
                "parents": c.parents,
                "authorName": c.author_name,
                "authorEmail": c.author_email,
                "authorTime": c.author_time,
                "subject": c.subject,
            })
        })
        .collect();

    Ok(json!({
        "runtime": "git",
        "count": commits.len(),
        "commits": commits,
    }))
}

fn exec_git_branches(payload: &Value) -> Result<Value, ExecutorError> {
    let repo = validate_repo_path(payload)?;
    let format_arg = format!("--format={}", branch_format());
    let stdout = run_git_argv(&repo, &["branch", &format_arg], MAX_GIT_STDOUT_BYTES)?;
    let branches: Vec<Value> = parse_branches(&stdout)
        .into_iter()
        .map(|b| {
            json!({
                "name": b.name,
                "refName": b.ref_name,
                "oid": b.oid,
                "upstream": b.upstream,
                "ahead": b.ahead,
                "behind": b.behind,
                "current": b.current,
                "remote": b.remote,
            })
        })
        .collect();

    Ok(json!({
        "runtime": "git",
        "count": branches.len(),
        "branches": branches,
    }))
}

fn exec_git_diff(payload: &Value) -> Result<Value, ExecutorError> {
    let repo = validate_repo_path(payload)?;
    let staged = payload
        .get("staged")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let revision = match get_optional_str(payload, "revision") {
        Some(r) if !r.is_empty() => {
            if !is_safe_revision(r) {
                return Err(ExecutorError::invalid_payload(format!(
                    "unsafe git revision `{r}`"
                )));
            }
            Some(r)
        }
        _ => None,
    };
    let rel_path = match get_optional_str(payload, "path") {
        Some(p) if !p.is_empty() => {
            if !is_safe_relative_path(p) || paths::normalize_rel(p).is_err() {
                return Err(ExecutorError::invalid_payload(format!(
                    "unsafe relative diff path `{p}`"
                )));
            }
            Some(p)
        }
        _ => None,
    };

    let mut numstat_args = vec!["diff", "--numstat", "-z"];
    let mut patch_args = vec!["diff", "--no-color", "--no-ext-diff"];
    if staged {
        numstat_args.push("--cached");
        patch_args.push("--cached");
    }
    if let Some(rev) = revision {
        numstat_args.push(rev);
        patch_args.push(rev);
    }
    if let Some(p) = rel_path {
        numstat_args.push("--");
        numstat_args.push(p);
        patch_args.push("--");
        patch_args.push(p);
    }

    let numstat_out = run_git_argv(&repo, &numstat_args, MAX_GIT_STDOUT_BYTES)?;
    let stats: Vec<Value> = parse_numstat(&numstat_out)
        .into_iter()
        .map(|s| {
            json!({
                "path": s.path,
                "oldPath": s.old_path,
                "additions": s.additions,
                "deletions": s.deletions,
                "binary": s.binary,
            })
        })
        .collect();

    let patch_out = run_git_argv(&repo, &patch_args, MAX_GIT_DIFF_BYTES)?;
    let patch_text = String::from_utf8_lossy(&patch_out).into_owned();
    let parsed_patch = parse_patch(&patch_out);

    Ok(json!({
        "runtime": "git",
        "staged": staged,
        "files": stats,
        "hunkCount": parsed_patch.hunks.len(),
        "binary": parsed_patch.binary,
        "patch": patch_text,
    }))
}

// ---- 6. OS adapter executor (keychain + strict vault jail) -------------------------------------

fn exec_os_adapter(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    let op = get_required_str(payload, "op")?;
    match op {
        "keychain_status" => {
            let st = keychain::status();
            Ok(json!({
                "backend": st.backend,
                "available": st.available,
                "storedKeys": st.stored_keys,
            }))
        }
        "keychain_set" => exec_keychain_set(payload, ctx),
        "keychain_get" => exec_keychain_get(payload, ctx),
        "keychain_delete" => exec_keychain_delete(payload, ctx),
        "vault_reveal_path" | "vault_open_external_file" => exec_vault_path_check(op, payload, ctx),
        "watch_dir_snapshot" => exec_watch_dir_snapshot(payload, ctx),
        "vault_list_attachments" => exec_vault_list_attachments(payload, ctx),
        "os_capabilities" => exec_os_capabilities(),
        other => Err(ExecutorError::new(
            "unsupported_os_op",
            format!("Unsupported OS adapter op `{other}`"),
        )),
    }
}

fn resolve_keychain_scope(payload: &Value, ctx: &SessionContext) -> Result<PathBuf, ExecutorError> {
    if let Some(raw) = get_optional_str(payload, "scopePath").filter(|s| !s.is_empty()) {
        if raw.contains('\0') {
            return Err(ExecutorError::invalid_payload(
                "scopePath contains a NUL byte",
            ));
        }
        return Ok(PathBuf::from(raw));
    }
    if let Some(dir) = &ctx.config_dir {
        return Ok(dir.clone());
    }
    if let Some(vault) = &ctx.active_vault_path {
        return Ok(PathBuf::from(vault));
    }
    Ok(PathBuf::from("brulion-default-scope"))
}

fn validate_keychain_key(payload: &Value) -> Result<&str, ExecutorError> {
    let key = get_required_str(payload, "key")?;
    if key.len() > 128
        || key.contains('\0')
        || key.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(ExecutorError::invalid_payload(
            "keychain key contains invalid characters or exceeds 128 bytes",
        ));
    }
    Ok(key)
}

fn exec_keychain_set(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_os_adapter_required")?;
    let key = validate_keychain_key(payload)?;
    let scope = resolve_keychain_scope(payload, ctx)?;
    let mut secret = get_required_str(payload, "value")?.to_owned();
    keychain::offload_secret(&scope, key, &mut secret);
    let st = keychain::status();
    if secret == keychain::KEYCHAIN_SENTINEL {
        Ok(json!({
            "stored": true,
            "key": key,
            "backend": st.backend,
            "available": st.available,
        }))
    } else {
        Err(ExecutorError::new(
            "keychain_unavailable",
            format!(
                "OS keychain backend `{}` cannot securely store `{key}`",
                st.backend
            ),
        ))
    }
}

fn exec_keychain_get(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_os_adapter_required")?;
    let key = validate_keychain_key(payload)?;
    let scope = resolve_keychain_scope(payload, ctx)?;
    let mut slot = keychain::KEYCHAIN_SENTINEL.to_owned();
    keychain::resolve_secret(&scope, key, &mut slot);
    let st = keychain::status();
    if !slot.is_empty() && slot != keychain::KEYCHAIN_SENTINEL {
        Ok(json!({
            "found": true,
            "key": key,
            "value": slot,
            "backend": st.backend,
        }))
    } else {
        Ok(json!({
            "found": false,
            "key": key,
            "backend": st.backend,
        }))
    }
}

fn exec_keychain_delete(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_os_adapter_required")?;
    let key = validate_keychain_key(payload)?;
    let scope = resolve_keychain_scope(payload, ctx)?;
    let mut empty = String::new();
    keychain::offload_secret(&scope, key, &mut empty);
    let st = keychain::status();
    Ok(json!({
        "deleted": true,
        "key": key,
        "backend": st.backend,
    }))
}

fn contains_percent_traversal(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    for needle in [
        "%2e", "%2f", "%5c", "%00", "%252e", "%252f", "%255c", "%2500",
    ] {
        if lower.contains(needle) {
            return true;
        }
    }
    false
}

fn validate_vault_jail_path(
    root: &str,
    rel: &str,
) -> Result<(paths::Resolved, bool), ExecutorError> {
    if rel.is_empty() {
        return Err(ExecutorError::new(
            "vault_jail_violation",
            "Vault-relative path must not be empty",
        ));
    }
    if rel.contains('\0') {
        return Err(ExecutorError::new(
            "vault_jail_violation",
            "Vault-relative path contains a NUL byte",
        ));
    }
    if rel.contains('\\') {
        return Err(ExecutorError::new(
            "vault_jail_violation",
            "Vault-relative path must not contain backslashes",
        ));
    }
    if contains_percent_traversal(rel) {
        return Err(ExecutorError::new(
            "vault_jail_violation",
            "Vault-relative path must not contain percent-encoded traversal sequences",
        ));
    }
    if rel.starts_with('/') {
        return Err(ExecutorError::new(
            "vault_jail_violation",
            "Vault-relative path must not be absolute",
        ));
    }

    let resolved = paths::resolve_entry(root, rel)
        .map_err(|msg| ExecutorError::new("vault_jail_violation", msg))?;

    for segment in resolved.rel.split('/') {
        if segment.eq_ignore_ascii_case(".brulion") || segment.eq_ignore_ascii_case(".git") {
            return Err(ExecutorError::new(
                "vault_jail_violation",
                format!("Access to internal directory `{segment}` is forbidden"),
            ));
        }
    }

    // Real filesystem symlink-escape verification when the vault root exists on disk.
    let root_path = Path::new(root);
    let mut exists = false;
    if let Ok(canon_root) = std::fs::canonicalize(root_path) {
        // Walk every prefix to catch intermediate and dangling symlinks escaping the vault root.
        let mut cursor = root_path.to_path_buf();
        for segment in resolved.rel.split('/') {
            cursor.push(segment);
            match std::fs::symlink_metadata(&cursor) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        let target = std::fs::canonicalize(&cursor).map_err(|e| {
                            ExecutorError::new(
                                "vault_jail_violation",
                                format!("Dangling or unreadable symlink `{}`: {e}", resolved.rel),
                            )
                        })?;
                        if !target.starts_with(&canon_root) {
                            return Err(ExecutorError::new(
                                "vault_jail_violation",
                                format!("Symlink escapes vault root: `{}`", resolved.rel),
                            ));
                        }
                    }
                }
                Err(_) => break,
            }
        }
        if resolved.abs.exists() {
            exists = true;
            let canon_target = std::fs::canonicalize(&resolved.abs).map_err(|e| {
                ExecutorError::new(
                    "vault_jail_violation",
                    format!("Failed to canonicalize target `{}`: {e}", resolved.rel),
                )
            })?;
            if !canon_target.starts_with(&canon_root) {
                return Err(ExecutorError::new(
                    "vault_jail_violation",
                    format!("Canonical path escapes vault root: `{}`", resolved.rel),
                ));
            }
        }
    }

    Ok((resolved, exists))
}

fn exec_vault_path_check(
    op: &str,
    payload: &Value,
    ctx: &SessionContext,
) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_os_adapter_required")?;
    let rel = get_optional_str(payload, "relPath")
        .ok_or_else(|| ExecutorError::invalid_payload("missing string `relPath`"))?;
    let root = get_optional_str(payload, "vaultRoot")
        .filter(|s| !s.is_empty())
        .or(ctx.active_vault_path.as_deref())
        .ok_or_else(|| {
            ExecutorError::new(
                "vault_not_open",
                "No vault root provided and no vault is currently open",
            )
        })?;

    let (resolved, exists) = validate_vault_jail_path(root, rel)?;
    Ok(json!({
        "ok": true,
        "op": op,
        "relPath": resolved.rel,
        "absPath": resolved.abs.to_string_lossy(),
        "exists": exists,
        "symlinkSafe": true,
        "openedExternally": false,
        "note": "Path validated against vault jail; UI host opens the OS file manager",
    }))
}

#[derive(Debug, Clone)]
struct WalkedFile {
    rel_path: String,
    size: u64,
    mtime_ms: i64,
}

fn resolve_vault_root_dir(
    payload: &Value,
    ctx: &SessionContext,
) -> Result<(String, PathBuf), ExecutorError> {
    let raw = get_optional_str(payload, "vaultRoot")
        .filter(|s| !s.is_empty())
        .or(ctx.active_vault_path.as_deref())
        .ok_or_else(|| {
            ExecutorError::new(
                "vault_not_open",
                "No vault root provided and no vault is currently open",
            )
        })?;
    if raw.contains('\0') {
        return Err(ExecutorError::new(
            "vault_jail_violation",
            "Vault root contains a NUL byte",
        ));
    }
    let canon = std::fs::canonicalize(Path::new(raw)).map_err(|e| {
        ExecutorError::new(
            "vault_not_found",
            format!("Cannot open vault root `{raw}`: {e}"),
        )
    })?;
    if !canon.is_dir() {
        return Err(ExecutorError::invalid_payload(
            "vaultRoot must be a directory",
        ));
    }
    Ok((raw.to_owned(), canon))
}

fn is_internal_dir_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(".git") || name.eq_ignore_ascii_case(".brulion")
}

fn walk_vault_files(
    canon_root: &Path,
    start_dir: &Path,
    max_entries: usize,
) -> Result<(Vec<WalkedFile>, bool, usize), ExecutorError> {
    let mut files = Vec::new();
    let mut truncated = false;
    let mut skipped_symlinks = 0usize;
    let mut stack = vec![start_dir.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|e| {
            ExecutorError::new(
                "vault_read_error",
                format!("Failed to read directory inside vault: {e}"),
            )
        })?;
        for entry_res in entries {
            let Ok(entry) = entry_res else {
                continue;
            };
            let name_os = entry.file_name();
            let Some(name) = name_os.to_str() else {
                continue;
            };
            if is_internal_dir_name(name) {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                // Never follow directory symlinks (avoids loops and escapes).
                let target_ok = std::fs::canonicalize(&path)
                    .ok()
                    .filter(|t| t.starts_with(canon_root));
                if let Some(target) = target_ok
                    && let Ok(target_meta) = std::fs::metadata(&target)
                    && target_meta.is_file()
                {
                    if files.len() >= max_entries {
                        truncated = true;
                        break;
                    }
                    if let Ok(rel) = path.strip_prefix(canon_root)
                        && let Some(rel_str) = rel.to_str()
                    {
                        let rel_posix = rel_str.replace('\\', "/");
                        let mtime_ms = target_meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(0);
                        files.push(WalkedFile {
                            rel_path: rel_posix,
                            size: target_meta.len(),
                            mtime_ms,
                        });
                    }
                    continue;
                }
                skipped_symlinks += 1;
                continue;
            }

            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                if files.len() >= max_entries {
                    truncated = true;
                    break;
                }
                let Ok(rel) = path.strip_prefix(canon_root) else {
                    continue;
                };
                let Some(rel_str) = rel.to_str() else {
                    continue;
                };
                let rel_posix = rel_str.replace('\\', "/");
                let mtime_ms = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                files.push(WalkedFile {
                    rel_path: rel_posix,
                    size: meta.len(),
                    mtime_ms,
                });
            }
        }
        if truncated {
            break;
        }
    }

    files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok((files, truncated, skipped_symlinks))
}

fn resolve_walk_start(
    raw_root: &str,
    canon_root: &Path,
    payload: &Value,
) -> Result<PathBuf, ExecutorError> {
    match get_optional_str(payload, "relDir").filter(|s| !s.is_empty() && *s != ".") {
        Some(rel_dir) => {
            let (resolved, exists) = validate_vault_jail_path(raw_root, rel_dir)?;
            if !exists || !resolved.abs.is_dir() {
                return Err(ExecutorError::new(
                    "dir_not_found",
                    format!("Vault subdirectory `{}` does not exist", resolved.rel),
                ));
            }
            let canon_sub = std::fs::canonicalize(&resolved.abs).map_err(|e| {
                ExecutorError::new(
                    "vault_jail_violation",
                    format!("Cannot resolve subdir: {e}"),
                )
            })?;
            if !canon_sub.starts_with(canon_root) {
                return Err(ExecutorError::new(
                    "vault_jail_violation",
                    format!("Subdirectory escapes vault root: `{}`", resolved.rel),
                ));
            }
            Ok(canon_sub)
        }
        None => Ok(canon_root.to_path_buf()),
    }
}

fn exec_watch_dir_snapshot(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_os_adapter_required")?;
    let (raw_root, canon_root) = resolve_vault_root_dir(payload, ctx)?;
    let start_dir = resolve_walk_start(&raw_root, &canon_root, payload)?;
    let max_entries = payload
        .get("maxEntries")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_WALK_MAX_ENTRIES as u64)
        .clamp(1, MAX_WALK_MAX_ENTRIES as u64) as usize;

    let (files, truncated, skipped_symlinks) =
        walk_vault_files(&canon_root, &start_dir, max_entries)?;
    let entries: Vec<Value> = files
        .into_iter()
        .map(|f| {
            json!({
                "relPath": f.rel_path,
                "size": f.size,
                "mtimeMs": f.mtime_ms,
            })
        })
        .collect();
    Ok(json!({
        "ok": true,
        "vaultRoot": canon_root.to_string_lossy(),
        "count": entries.len(),
        "truncated": truncated,
        "skippedSymlinks": skipped_symlinks,
        "entries": entries,
    }))
}

fn classify_attachment_kind(rel_path: &str) -> Option<(&'static str, String)> {
    let file_name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let (_, ext_raw) = file_name.rsplit_once('.')?;
    let ext = ext_raw.to_ascii_lowercase();
    let kind = if ext == "pdf" {
        "pdf"
    } else if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "tif" | "tiff" | "avif" | "heic"
    ) {
        "image"
    } else if matches!(
        ext.as_str(),
        "mp3" | "m4a" | "wav" | "ogg" | "opus" | "flac" | "aac" | "webm"
    ) {
        "audio"
    } else if matches!(ext.as_str(), "mp4" | "mov" | "mkv" | "avi") {
        "video"
    } else if document_format_of(rel_path).is_some() {
        "document"
    } else {
        return None;
    };
    Some((kind, ext))
}

fn exec_vault_list_attachments(
    payload: &Value,
    ctx: &SessionContext,
) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_os_adapter_required")?;
    let (raw_root, canon_root) = resolve_vault_root_dir(payload, ctx)?;
    let start_dir = resolve_walk_start(&raw_root, &canon_root, payload)?;
    let max_entries = payload
        .get("maxEntries")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_WALK_MAX_ENTRIES as u64)
        .clamp(1, MAX_WALK_MAX_ENTRIES as u64) as usize;
    let kind_filter: Option<Vec<String>> =
        payload.get("kinds").and_then(Value::as_array).map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_ascii_lowercase())
                .collect()
        });
    let include_other = payload
        .get("includeOther")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let (files, truncated, skipped_symlinks) =
        walk_vault_files(&canon_root, &start_dir, max_entries)?;
    let mut attachments = Vec::new();
    for f in files {
        let classified = classify_attachment_kind(&f.rel_path);
        let (kind, ext) = match classified {
            Some((k, e)) => (k, e),
            None => {
                if !include_other {
                    continue;
                }
                let file_name = f.rel_path.rsplit('/').next().unwrap_or(&f.rel_path);
                let ext = file_name
                    .rsplit_once('.')
                    .map(|(_, e)| e.to_ascii_lowercase())
                    .unwrap_or_default();
                if matches!(ext.as_str(), "md" | "markdown") {
                    continue;
                }
                ("other", ext)
            }
        };
        if let Some(filter) = &kind_filter
            && !filter.iter().any(|k| k == kind)
        {
            continue;
        }
        attachments.push(json!({
            "relPath": f.rel_path,
            "kind": kind,
            "extension": ext,
            "size": f.size,
            "mtimeMs": f.mtime_ms,
        }));
    }

    Ok(json!({
        "ok": true,
        "vaultRoot": canon_root.to_string_lossy(),
        "count": attachments.len(),
        "truncated": truncated,
        "skippedSymlinks": skipped_symlinks,
        "attachments": attachments,
    }))
}

fn exec_os_capabilities() -> Result<Value, ExecutorError> {
    let kc = keychain::status();
    let pty_backend = if use_python_pty_helper() {
        "python3-pty"
    } else {
        "pipe"
    };
    let whisper_cli = find_in_path("whisper-cli");
    let whisper_server = find_in_path("whisper-server");
    let pdf_raster = available_pdf_raster_tool().map(|(name, _)| name);
    Ok(json!({
        "ok": true,
        "inProcess": {
            "keychain": {
                "backend": kc.backend,
                "available": kc.available,
            },
            "vaultJail": true,
            "watchDirSnapshot": true,
            "vaultListAttachments": true,
            "pty": {
                "available": true,
                "backend": pty_backend,
            },
            "llmHttp": {
                "available": true,
                "httpsDefault": true,
                "allowLocalhostFlag": true,
            },
            "stt": {
                "models": true,
                "parseAndPlace": true,
                "whisperCliAvailable": whisper_cli.is_some(),
                "whisperServerAvailable": whisper_server.is_some(),
            },
            "pdf": {
                "outline": true,
                "annotations": true,
                "search": true,
                "rasterTool": pdf_raster,
            },
        },
        "nativeShellRequired": {
            "tray": {
                "supportedInFfi": false,
                "owner": "native_ui_shell",
                "reason": "System tray menus require the platform UI event loop",
            },
            "clipboard": {
                "supportedInFfi": false,
                "owner": "native_ui_shell",
                "reason": "OS clipboard access belongs to the native UI shell / windowing toolkit",
            },
            "alarms": {
                "supportedInFfi": false,
                "owner": "native_ui_shell",
                "reason": "Scheduled OS notifications and exact alarms require platform shell APIs",
            },
        },
    }))
}

// ---- 7. Stateful PTY / interactive shell executor (brulion-term + brulion-app-terminal) --------

const PYTHON_PTY_BRIDGE: &str = r#"
import base64, errno, fcntl, json, os, pty, select, signal, struct, subprocess, sys, termios, time

def write_all(fd, data):
    view = memoryview(data)
    while view:
        n = os.write(fd, view)
        if n <= 0:
            break
        view = view[n:]

def terminate_group(pid):
    try:
        os.killpg(pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    except OSError:
        return

def main():
    cols = max(10, min(500, int(sys.argv[1])))
    rows = max(4, min(200, int(sys.argv[2])))
    cmd = sys.argv[3:]
    master, slave = pty.openpty()
    try:
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
    except OSError:
        pass
    proc = subprocess.Popen(
        cmd,
        stdin=slave,
        stdout=slave,
        stderr=slave,
        start_new_session=True,
        close_fds=True,
    )
    os.close(slave)
    stdin_fd = 0
    stdout_fd = 1
    in_buf = b""
    stdin_open = True
    exit_code = None

    try:
        while True:
            watch = [master]
            if stdin_open:
                watch.append(stdin_fd)
            try:
                readable, _, _ = select.select(watch, [], [], 0.05)
            except (InterruptedError, ValueError):
                continue

            if master in readable:
                try:
                    data = os.read(master, 4096)
                except OSError as e:
                    if e.errno in (errno.EIO, errno.EBADF):
                        break
                    raise
                if not data:
                    break
                try:
                    write_all(stdout_fd, data)
                except BrokenPipeError:
                    terminate_group(proc.pid)
                    break

            if stdin_open and stdin_fd in readable:
                try:
                    chunk = os.read(stdin_fd, 4096)
                except OSError:
                    chunk = b""
                if not chunk:
                    stdin_open = False
                    terminate_group(proc.pid)
                    deadline = time.monotonic() + 0.25
                    while proc.poll() is None and time.monotonic() < deadline:
                        time.sleep(0.02)
                    if proc.poll() is None:
                        try:
                            os.killpg(proc.pid, signal.SIGKILL)
                        except OSError:
                            pass
                    break
                in_buf += chunk
                while b"\n" in in_buf:
                    line, in_buf = in_buf.split(b"\n", 1)
                    if not line.strip():
                        continue
                    try:
                        msg = json.loads(line.decode("utf-8", "replace"))
                    except ValueError:
                        continue
                    op = msg.get("op")
                    if op == "write":
                        b64 = msg.get("b64", "")
                        if isinstance(b64, str) and b64:
                            try:
                                write_all(master, base64.b64decode(b64))
                            except (OSError, ValueError):
                                pass
                    elif op == "resize":
                        try:
                            nc = max(10, min(500, int(msg.get("cols", cols))))
                            nr = max(4, min(200, int(msg.get("rows", rows))))
                            fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", nr, nc, 0, 0))
                        except (OSError, ValueError, TypeError):
                            pass
                    elif op == "kill":
                        terminate_group(proc.pid)
                        deadline = time.monotonic() + 0.25
                        while proc.poll() is None and time.monotonic() < deadline:
                            time.sleep(0.02)
                        if proc.poll() is None:
                            try:
                                os.killpg(proc.pid, signal.SIGKILL)
                            except OSError:
                                pass
            elif proc.poll() is not None and master not in readable:
                # Drain any remaining bytes buffered in PTY slave before exiting.
                try:
                    r2, _, _ = select.select([master], [], [], 0.02)
                    if master in r2:
                        data = os.read(master, 4096)
                        if data:
                            write_all(stdout_fd, data)
                            continue
                except OSError:
                    pass
                break
    finally:
        try:
            os.close(master)
        except OSError:
            pass
        try:
            rc = proc.wait(timeout=1.0)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except OSError:
                pass
            rc = proc.wait()
        exit_code = (128 - rc) if rc < 0 else rc
    sys.exit(exit_code if exit_code is not None else 0)

if __name__ == "__main__":
    main()
"#;

fn use_python_pty_helper() -> bool {
    #[cfg(unix)]
    {
        if std::env::var_os("BRULION_PTY_FORCE_PIPE").is_some() {
            return false;
        }
        find_in_path("python3").is_some()
    }
    #[cfg(not(unix))]
    {
        false
    }
}

struct PtyOutputState {
    terminal: Terminal,
    pending_raw: Vec<u8>,
    exit_code: Option<i32>,
    exited: bool,
    closed: bool,
    seq: u64,
}

struct PtyShared {
    state: Mutex<PtyOutputState>,
    condvar: Condvar,
    stdin: Mutex<Option<ChildStdin>>,
    use_json_stdin: bool,
}

impl PtyShared {
    fn feed_output(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let replies = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.terminal.feed(bytes);
            if st.pending_raw.len() + bytes.len() > MAX_PTY_RAW_BUFFER_BYTES {
                let overflow = (st.pending_raw.len() + bytes.len()) - MAX_PTY_RAW_BUFFER_BYTES;
                let drain_n = overflow.min(st.pending_raw.len());
                st.pending_raw.drain(..drain_n);
            }
            let keep = bytes.len().min(MAX_PTY_RAW_BUFFER_BYTES);
            st.pending_raw
                .extend_from_slice(&bytes[bytes.len() - keep..]);
            st.seq = st.seq.wrapping_add(1);
            let mut replies = Vec::new();
            for ev in st.terminal.take_events() {
                if let TermEvent::Reply(r) = ev {
                    replies.push(r);
                }
            }
            self.condvar.notify_all();
            replies
        };
        for reply in replies {
            let _ = self.write_bytes(&reply);
        }
    }

    fn write_bytes(&self, data: &[u8]) -> Result<(), ExecutorError> {
        let mut slot = self.stdin.lock().unwrap_or_else(|e| e.into_inner());
        let Some(stdin) = slot.as_mut() else {
            return Err(ExecutorError::new(
                "pty_closed",
                "PTY session stdin is closed",
            ));
        };
        if self.use_json_stdin {
            let line = json!({
                "op": "write",
                "b64": encode_base64(data),
            })
            .to_string();
            stdin
                .write_all(line.as_bytes())
                .and_then(|()| stdin.write_all(b"\n"))
                .and_then(|()| stdin.flush())
                .map_err(|e| ExecutorError::new("pty_write_failed", e.to_string()))
        } else {
            stdin
                .write_all(data)
                .and_then(|()| stdin.flush())
                .map_err(|e| ExecutorError::new("pty_write_failed", e.to_string()))
        }
    }

    fn send_resize(&self, cols: i32, rows: i32) -> Result<bool, ExecutorError> {
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.terminal.resize(cols, rows);
        }
        if !self.use_json_stdin {
            return Ok(false);
        }
        let mut slot = self.stdin.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(stdin) = slot.as_mut() {
            let line = json!({
                "op": "resize",
                "cols": cols,
                "rows": rows,
            })
            .to_string();
            stdin
                .write_all(line.as_bytes())
                .and_then(|()| stdin.write_all(b"\n"))
                .and_then(|()| stdin.flush())
                .map_err(|e| ExecutorError::new("pty_resize_failed", e.to_string()))?;
            return Ok(true);
        }
        Ok(false)
    }

    fn send_kill_signal(&self) {
        if self.use_json_stdin {
            let mut slot = self.stdin.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(stdin) = slot.as_mut() {
                let _ = stdin.write_all(br#"{"op":"kill"}"#);
                let _ = stdin.write_all(b"\n");
                let _ = stdin.flush();
            }
        }
    }

    fn mark_stream_eof(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.closed = true;
        st.seq = st.seq.wrapping_add(1);
        self.condvar.notify_all();
    }
}

struct PtySessionEntry {
    id: String,
    shell: String,
    cwd: String,
    backend: &'static str,
    child: Child,
    shared: Arc<PtyShared>,
    readers: Vec<JoinHandle<()>>,
    killed: AtomicBool,
}

impl PtySessionEntry {
    fn poll_exit(&mut self) -> (bool, Option<i32>) {
        if let Ok(Some(status)) = self.child.try_wait() {
            let code = status.code().unwrap_or(-1);
            let mut st = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            st.exited = true;
            st.exit_code = Some(code);
            self.shared.condvar.notify_all();
            return (false, Some(code));
        }
        let st = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        (!st.exited, st.exit_code)
    }

    fn shutdown(&mut self) -> Option<i32> {
        if !self.killed.swap(true, Ordering::SeqCst) {
            self.shared.send_kill_signal();
            {
                let mut slot = self.shared.stdin.lock().unwrap_or_else(|e| e.into_inner());
                slot.take();
            }
            let deadline = Instant::now() + Duration::from_millis(300);
            loop {
                if let Ok(Some(status)) = self.child.try_wait() {
                    let code = status.code().unwrap_or(-1);
                    let mut st = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
                    st.exited = true;
                    st.exit_code = Some(code);
                    self.shared.condvar.notify_all();
                    break;
                }
                if Instant::now() >= deadline {
                    let _ = self.child.kill();
                    if let Ok(status) = self.child.wait() {
                        let code = status.code().unwrap_or(-1);
                        let mut st = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
                        st.exited = true;
                        st.exit_code = Some(code);
                        self.shared.condvar.notify_all();
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        for handle in self.readers.drain(..) {
            let _ = handle.join();
        }
        let st = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        st.exit_code
    }
}

impl Drop for PtySessionEntry {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// Stateful per-session PTY/interactive shell manager owned by a `BrulionSession`.
pub struct PtyManager {
    next_id: AtomicU64,
    sessions: Mutex<BTreeMap<String, PtySessionEntry>>,
}

impl fmt::Debug for PtyManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.sessions.lock().map(|m| m.len()).unwrap_or(0);
        f.debug_struct("PtyManager")
            .field("session_count", &count)
            .finish()
    }
}

impl Default for PtyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PtyManager {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            sessions: Mutex::new(BTreeMap::new()),
        }
    }

    fn alloc_id(&self) -> String {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        format!("pty-{id}")
    }
}

impl Drop for PtyManager {
    fn drop(&mut self) {
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.clear();
    }
}

fn default_shell_program() -> String {
    #[cfg(windows)]
    {
        std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_owned())
    }
    #[cfg(not(windows))]
    {
        if let Ok(sh) = std::env::var("SHELL")
            && !sh.trim().is_empty()
            && Path::new(&sh).exists()
        {
            return sh;
        }
        if Path::new("/bin/bash").exists() {
            "/bin/bash".to_owned()
        } else {
            "/bin/sh".to_owned()
        }
    }
}

fn resolve_pty_cwd(payload: &Value, ctx: &SessionContext) -> Result<PathBuf, ExecutorError> {
    if let Some(raw) = get_optional_str(payload, "cwd").filter(|s| !s.is_empty()) {
        if raw.contains('\0') {
            return Err(ExecutorError::invalid_payload("cwd contains a NUL byte"));
        }
        let canon = std::fs::canonicalize(Path::new(raw)).map_err(|e| {
            ExecutorError::new(
                "cwd_not_found",
                format!("Invalid working directory `{raw}`: {e}"),
            )
        })?;
        if !canon.is_dir() {
            return Err(ExecutorError::invalid_payload("cwd must be a directory"));
        }
        return Ok(canon);
    }
    if let Some(vault) = ctx.active_vault_path.as_deref()
        && let Ok(canon) = std::fs::canonicalize(Path::new(vault))
        && canon.is_dir()
    {
        return Ok(canon);
    }
    std::env::current_dir()
        .map_err(|e| ExecutorError::new("cwd_not_found", format!("Cannot resolve cwd: {e}")))
}

fn spawn_output_reader(
    mut reader: impl Read + Send + 'static,
    shared: Arc<PtyShared>,
    mark_eof: bool,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => shared.feed_output(&buf[..n]),
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if mark_eof {
            shared.mark_stream_eof();
        }
    })
}

fn exec_pty_runtime(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_pty_required")?;
    let op = get_required_str(payload, "op")?;
    match op {
        "pty_spawn" => exec_pty_spawn(payload, ctx),
        "pty_write" => exec_pty_write(payload, ctx),
        "pty_read" => exec_pty_read(payload, ctx),
        "pty_resize" => exec_pty_resize(payload, ctx),
        "pty_list" => exec_pty_list(ctx),
        "pty_kill" => exec_pty_kill(payload, ctx),
        other => Err(ExecutorError::new(
            "unsupported_pty_op",
            format!("Unsupported PTY op `{other}`"),
        )),
    }
}

fn exec_pty_spawn(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    {
        let sessions = ctx.pty.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if sessions.len() >= MAX_PTY_SESSIONS {
            return Err(ExecutorError::new(
                "pty_limit_reached",
                format!("Maximum concurrent PTY sessions ({MAX_PTY_SESSIONS}) reached"),
            ));
        }
    }

    let cwd = resolve_pty_cwd(payload, ctx)?;
    let cols = payload
        .get("cols")
        .and_then(Value::as_i64)
        .unwrap_or(i64::from(DEFAULT_PTY_COLS))
        .clamp(10, 500) as i32;
    let rows = payload
        .get("rows")
        .and_then(Value::as_i64)
        .unwrap_or(i64::from(DEFAULT_PTY_ROWS))
        .clamp(4, 200) as i32;
    let shell = match get_optional_str(payload, "shell").filter(|s| !s.is_empty()) {
        Some(s) => {
            if s.contains('\0') {
                return Err(ExecutorError::invalid_payload("shell contains a NUL byte"));
            }
            s.to_owned()
        }
        None => default_shell_program(),
    };
    let command = get_optional_str(payload, "command").unwrap_or("");
    let kind = shell_kind(&shell);

    let use_pty = use_python_pty_helper();
    let mut cmd = if use_pty {
        let python = find_in_path("python3").ok_or_else(|| {
            ExecutorError::new("pty_spawn_failed", "python3 disappeared from PATH")
        })?;
        let mut c = Command::new(python);
        c.arg("-u")
            .arg("-c")
            .arg(PYTHON_PTY_BRIDGE)
            .arg(cols.to_string())
            .arg(rows.to_string())
            .arg(&shell);
        if command.is_empty() {
            let launch = shell_launch(kind, "");
            // Avoid `-l` on POSIX sh/dash where login flags may be unsupported or emit noise.
            let is_plain_sh = shell.ends_with("/sh") || shell == "sh" || shell.ends_with("/dash");
            if is_plain_sh {
                c.arg("-i");
            } else {
                for a in launch.arguments {
                    c.arg(a);
                }
            }
        } else {
            let launch = shell_launch(kind, command);
            for a in launch.arguments {
                c.arg(a);
            }
        }
        c
    } else {
        let mut c = Command::new(&shell);
        if !command.is_empty() {
            let launch = shell_launch(kind, command);
            for a in launch.arguments {
                c.arg(a);
            }
            #[cfg(windows)]
            if !launch.native_arguments.is_empty() {
                use std::os::windows::process::CommandExt;
                c.raw_arg(launch.native_arguments);
            }
        }
        c
    };

    cmd.current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    // Strip AppImage runtime variables via brulion-app-terminal and ensure UTF-8 locale.
    cmd.env_clear();
    let mut has_utf8_locale = false;
    for (k, v) in std::env::vars_os() {
        let entry = format!("{}=", k.to_string_lossy());
        if is_appimage_variable(&entry) {
            continue;
        }
        if (k == "LANG" || k == "LC_ALL")
            && v.to_string_lossy().to_ascii_lowercase().contains("utf")
        {
            has_utf8_locale = true;
        }
        cmd.env(k, v);
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("PYTHONUTF8", "1");
    if !has_utf8_locale {
        cmd.env("LANG", "C.UTF-8");
    }

    let mut child = cmd.spawn().map_err(|e| {
        ExecutorError::new("pty_spawn_failed", format!("Failed to spawn shell: {e}"))
    })?;

    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let backend = if use_pty { "python3-pty" } else { "pipe" };

    let shared = Arc::new(PtyShared {
        state: Mutex::new(PtyOutputState {
            terminal: Terminal::new(cols, rows, PTY_SCROLLBACK_LINES),
            pending_raw: Vec::new(),
            exit_code: None,
            exited: false,
            closed: false,
            seq: 0,
        }),
        condvar: Condvar::new(),
        stdin: Mutex::new(stdin),
        use_json_stdin: use_pty,
    });

    let mut readers = Vec::new();
    if let Some(out) = stdout {
        readers.push(spawn_output_reader(out, Arc::clone(&shared), true));
    }
    if let Some(err) = stderr {
        readers.push(spawn_output_reader(err, Arc::clone(&shared), false));
    }

    let id = ctx.pty.alloc_id();
    let cwd_str = cwd.to_string_lossy().into_owned();
    let entry = PtySessionEntry {
        id: id.clone(),
        shell: shell.clone(),
        cwd: cwd_str.clone(),
        backend,
        child,
        shared,
        readers,
        killed: AtomicBool::new(false),
    };
    {
        let mut sessions = ctx.pty.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.insert(id.clone(), entry);
    }

    Ok(json!({
        "ok": true,
        "sessionId": id,
        "shell": shell,
        "cwd": cwd_str,
        "cols": cols,
        "rows": rows,
        "backend": backend,
        "running": true,
    }))
}

fn exec_pty_write(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    let id = get_required_str(payload, "sessionId")?;
    let bytes = if let Some(b64) = get_optional_str(payload, "dataBase64") {
        decode_b64_limited(b64, MAX_PTY_RAW_BUFFER_BYTES, "dataBase64")?
    } else if let Some(text) = get_optional_str(payload, "data") {
        text.as_bytes().to_vec()
    } else {
        return Err(ExecutorError::invalid_payload(
            "missing `data` or `dataBase64`",
        ));
    };

    let shared = {
        let sessions = ctx.pty.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let entry = sessions.get(id).ok_or_else(|| {
            ExecutorError::new("pty_not_found", format!("PTY session `{id}` not found"))
        })?;
        Arc::clone(&entry.shared)
    };
    shared.write_bytes(&bytes)?;
    Ok(json!({
        "ok": true,
        "sessionId": id,
        "bytesWritten": bytes.len(),
    }))
}

fn exec_pty_read(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    let id = get_required_str(payload, "sessionId")?;
    let timeout_ms = payload
        .get("timeoutMs")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(MAX_PTY_READ_WAIT_MS);

    let (shared, backend) = {
        let mut sessions = ctx.pty.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let entry = sessions.get_mut(id).ok_or_else(|| {
            ExecutorError::new("pty_not_found", format!("PTY session `{id}` not found"))
        })?;
        let _ = entry.poll_exit();
        (Arc::clone(&entry.shared), entry.backend)
    };

    let (raw_bytes, lines, text, cursor_row, cursor_col, cols, rows, title, wd, exited, exit_code) = {
        let mut guard = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.pending_raw.is_empty() && !guard.closed && !guard.exited && timeout_ms > 0 {
            let deadline = Instant::now() + Duration::from_millis(timeout_ms);
            let start_seq = guard.seq;
            while guard.seq == start_seq && !guard.closed && !guard.exited {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                let (next_guard, _) = shared
                    .condvar
                    .wait_timeout(guard, deadline - now)
                    .unwrap_or_else(|e| e.into_inner());
                guard = next_guard;
            }
        }
        let raw = std::mem::take(&mut guard.pending_raw);
        let screen = guard.terminal.screen();
        let rows = screen.rows();
        let cols = screen.columns();
        let mut lines = Vec::with_capacity(rows);
        for r in 0..rows {
            lines.push(screen.line(r).trimmed_text());
        }
        let text = screen.text();
        let cursor_row = screen.cursor_row();
        let cursor_col = screen.cursor_column();
        let title = guard.terminal.title().to_owned();
        let wd = guard.terminal.working_directory().to_owned();
        (
            raw,
            lines,
            text,
            cursor_row,
            cursor_col,
            cols,
            rows,
            title,
            wd,
            guard.exited,
            guard.exit_code,
        )
    };

    // Refresh child exit status once more after waiting.
    let (running, final_exit) = {
        let mut sessions = ctx.pty.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = sessions.get_mut(id) {
            entry.poll_exit()
        } else {
            (!exited, exit_code)
        }
    };

    Ok(json!({
        "ok": true,
        "sessionId": id,
        "backend": backend,
        "raw": String::from_utf8_lossy(&raw_bytes),
        "rawBase64": encode_base64(&raw_bytes),
        "lines": lines,
        "text": text,
        "cursor": {
            "row": cursor_row,
            "col": cursor_col,
        },
        "cols": cols,
        "rows": rows,
        "title": title,
        "workingDirectory": wd,
        "running": running,
        "exitCode": final_exit,
    }))
}

fn exec_pty_resize(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    let id = get_required_str(payload, "sessionId")?;
    let cols = payload
        .get("cols")
        .and_then(Value::as_i64)
        .ok_or_else(|| ExecutorError::invalid_payload("missing integer `cols`"))?
        .clamp(10, 500) as i32;
    let rows = payload
        .get("rows")
        .and_then(Value::as_i64)
        .ok_or_else(|| ExecutorError::invalid_payload("missing integer `rows`"))?
        .clamp(4, 200) as i32;

    let shared = {
        let sessions = ctx.pty.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let entry = sessions.get(id).ok_or_else(|| {
            ExecutorError::new("pty_not_found", format!("PTY session `{id}` not found"))
        })?;
        Arc::clone(&entry.shared)
    };
    let pty_resized = shared.send_resize(cols, rows)?;
    Ok(json!({
        "ok": true,
        "sessionId": id,
        "cols": cols,
        "rows": rows,
        "ptyResized": pty_resized,
    }))
}

fn exec_pty_list(ctx: &SessionContext) -> Result<Value, ExecutorError> {
    let mut sessions = ctx.pty.sessions.lock().unwrap_or_else(|e| e.into_inner());
    let mut items = Vec::with_capacity(sessions.len());
    for entry in sessions.values_mut() {
        let (running, exit_code) = entry.poll_exit();
        let (cols, rows, title) = {
            let st = entry.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            (
                st.terminal.screen().columns(),
                st.terminal.screen().rows(),
                st.terminal.title().to_owned(),
            )
        };
        items.push(json!({
            "sessionId": entry.id,
            "shell": entry.shell,
            "cwd": entry.cwd,
            "backend": entry.backend,
            "cols": cols,
            "rows": rows,
            "title": title,
            "running": running,
            "exitCode": exit_code,
        }));
    }
    Ok(json!({
        "ok": true,
        "count": items.len(),
        "sessions": items,
    }))
}

fn exec_pty_kill(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    let id = get_required_str(payload, "sessionId")?;
    let mut entry = {
        let mut sessions = ctx.pty.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.remove(id).ok_or_else(|| {
            ExecutorError::new("pty_not_found", format!("PTY session `{id}` not found"))
        })?
    };
    let exit_code = entry.shutdown();
    Ok(json!({
        "ok": true,
        "sessionId": id,
        "killed": true,
        "exitCode": exit_code,
    }))
}

// ---- 8. LLM provider executor (brulion-ai + ureq/rustls with strict SSRF guard) ---------------

fn is_exact_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
}

fn validate_llm_url(
    raw_url: &str,
    allow_localhost: bool,
) -> Result<(ParsedHttpsTarget, bool), ExecutorError> {
    if !allow_localhost {
        let target = validate_remote_url_ssrf(raw_url)?;
        return Ok((target, false));
    }

    let url = raw_url.trim();
    if url.is_empty() || url.bytes().any(|b| b < 0x20 || b == 0x7f || b == b'\\') {
        return Err(ExecutorError::invalid_payload(
            "URL is empty or contains forbidden control characters or backslashes",
        ));
    }
    let Some(scheme_sep) = url.find("://") else {
        return Err(ExecutorError::invalid_payload(
            "URL must include an explicit scheme (https:// or http://)",
        ));
    };
    let scheme = url[..scheme_sep].to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(ExecutorError::new(
            "invalid_scheme",
            format!("Scheme `{scheme}://` is forbidden"),
        ));
    }
    let after_scheme = &url[scheme_sep + 3..];
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if authority.is_empty() {
        return Err(ExecutorError::invalid_payload("URL is missing host"));
    }
    if authority.contains('@') {
        return Err(ExecutorError::new(
            "ssrf_blocked",
            "URLs with embedded userinfo (`@`) are forbidden",
        ));
    }
    if authority.chars().any(char::is_whitespace) {
        return Err(ExecutorError::invalid_payload(
            "URL host must not contain whitespace",
        ));
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let (host_raw, port) = if authority.starts_with('[') {
        let Some(end_bracket) = authority.find(']') else {
            return Err(ExecutorError::invalid_payload("unclosed IPv6 host bracket"));
        };
        let host_part = &authority[1..end_bracket];
        let rest = &authority[end_bracket + 1..];
        let port = if rest.is_empty() {
            default_port
        } else if let Some(p_str) = rest.strip_prefix(':') {
            p_str
                .parse::<u16>()
                .ok()
                .filter(|&p| p > 0)
                .ok_or_else(|| ExecutorError::invalid_payload("invalid URL port"))?
        } else {
            return Err(ExecutorError::invalid_payload("malformed IPv6 authority"));
        };
        (host_part, port)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port = p_str
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .ok_or_else(|| ExecutorError::invalid_payload("invalid URL port"))?;
        (h, port)
    } else {
        (authority, default_port)
    };

    if is_ambiguous_ipv4_literal(host_raw) {
        return Err(ExecutorError::new(
            "ssrf_blocked",
            format!("Blocked ambiguous IPv4 literal `{host_raw}`"),
        ));
    }

    if is_exact_loopback_host(host_raw) {
        return Ok((
            ParsedHttpsTarget {
                host: host_raw.to_owned(),
                port,
            },
            true,
        ));
    }

    if scheme == "http" {
        return Err(ExecutorError::new(
            "plaintext_http_rejected",
            "Plaintext http:// with allowLocalhost=true permits ONLY 127.0.0.1, [::1], or localhost",
        ));
    }
    let target = validate_remote_url_ssrf(raw_url)?;
    Ok((target, false))
}

fn verify_loopback_dns(target: &ParsedHttpsTarget) -> Result<(), ExecutorError> {
    let addrs = (target.host.as_str(), target.port)
        .to_socket_addrs()
        .map_err(|e| {
            ExecutorError::new(
                "dns_resolution_failed",
                format!("DNS resolution failed for `{}`: {e}", target.host),
            )
        })?;
    let mut saw_any = false;
    for sock in addrs {
        saw_any = true;
        if !sock.ip().is_loopback() {
            return Err(ExecutorError::new(
                "ssrf_blocked",
                format!(
                    "Loopback host `{}` resolved to non-loopback IP `{}`",
                    target.host,
                    sock.ip()
                ),
            ));
        }
    }
    if !saw_any {
        return Err(ExecutorError::new(
            "dns_resolution_failed",
            format!("Host `{}` resolved to no addresses", target.host),
        ));
    }
    Ok(())
}

fn parse_ai_settings(payload: &Value) -> AiSettings {
    let src = payload
        .get("settings")
        .filter(|v| v.is_object())
        .unwrap_or(payload);
    AiSettings {
        provider: src
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("anthropic")
            .trim()
            .to_ascii_lowercase(),
        api_key: src
            .get("apiKey")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        model: src
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        base_url: src
            .get("baseUrl")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        browser: src.get("browser").and_then(Value::as_bool).unwrap_or(false),
    }
}

fn parse_ai_request(payload: &Value) -> Result<AiRequest, ExecutorError> {
    let src = payload
        .get("request")
        .filter(|v| v.is_object())
        .unwrap_or(payload);
    let system = src
        .get("system")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let model = src
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let max_tokens = src
        .get("maxTokens")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .clamp(0, 200_000);
    let effort = src
        .get("effort")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let thoughts = src
        .get("thoughts")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut messages = Vec::new();
    if let Some(arr) = src.get("messages").and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            let role = item.get("role").and_then(Value::as_str).ok_or_else(|| {
                ExecutorError::invalid_payload(format!("messages[{idx}].role must be a string"))
            })?;
            let content = item
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            messages.push(AiMessage {
                role: role.to_owned(),
                content,
                ..AiMessage::default()
            });
        }
    } else if let Some(prompt) = src.get("prompt").and_then(Value::as_str) {
        messages.push(AiMessage {
            role: "user".to_owned(),
            content: prompt.to_owned(),
            ..AiMessage::default()
        });
    } else {
        return Err(ExecutorError::invalid_payload(
            "missing `messages` array or `prompt` string",
        ));
    }
    if messages.is_empty() {
        return Err(ExecutorError::invalid_payload(
            "`messages` must not be empty",
        ));
    }

    Ok(AiRequest {
        system,
        messages,
        model,
        max_tokens,
        effort,
        tools: Vec::new(),
        thoughts,
    })
}

fn ai_reply_to_json(reply: &brulion_ai::Reply) -> Value {
    let tool_calls: Vec<Value> = reply
        .tool_calls
        .iter()
        .map(|tc| {
            let input_map: Map<String, Value> = tc
                .input
                .iter()
                .map(|(k, v)| (k.clone(), variant_to_json(v)))
                .collect();
            json!({
                "id": tc.id,
                "name": tc.name,
                "input": Value::Object(input_map),
            })
        })
        .collect();
    json!({
        "ok": reply.ok,
        "text": reply.text,
        "error": reply.error,
        "model": reply.model,
        "stopReason": reply.stop_reason,
        "inputTokens": reply.input_tokens,
        "outputTokens": reply.output_tokens,
        "thoughts": reply.thoughts,
        "toolCalls": tool_calls,
        "raw": String::from_utf8_lossy(&reply.raw),
    })
}

fn exec_llm_provider(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_llm_provider_required")?;
    let op = get_required_str(payload, "op")?;
    match op {
        "ai_build_request" => exec_ai_build_request(payload),
        "ai_parse_reply" => exec_ai_parse_reply(payload),
        "ai_send_message" => exec_ai_send_message(payload),
        other => Err(ExecutorError::new(
            "unsupported_llm_op",
            format!("Unsupported LLM provider op `{other}`"),
        )),
    }
}

fn exec_ai_build_request(payload: &Value) -> Result<Value, ExecutorError> {
    let settings = parse_ai_settings(payload);
    let req = parse_ai_request(payload)?;
    let stream = payload
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let call = ai_http_request(&settings, &req, stream)
        .map_err(|e| ExecutorError::new("ai_request_error", e))?;
    let mut headers = Map::new();
    for (k, v) in &call.headers {
        headers.insert(k.clone(), Value::String(v.clone()));
    }
    let body_str = String::from_utf8_lossy(&call.body).into_owned();
    let body_json: Value = serde_json::from_str(&body_str).unwrap_or(Value::Null);
    Ok(json!({
        "ok": true,
        "provider": settings.provider,
        "method": call.method,
        "url": call.url,
        "headers": headers,
        "body": body_str,
        "bodyJson": body_json,
        "timeoutMs": call.timeout_ms,
        "timeoutWhileIdle": call.timeout_while_idle,
        "unencrypted": settings.unencrypted(),
    }))
}

fn exec_ai_parse_reply(payload: &Value) -> Result<Value, ExecutorError> {
    let settings = parse_ai_settings(payload);
    let status = payload
        .get("status")
        .and_then(Value::as_u64)
        .unwrap_or(200)
        .min(u64::from(u16::MAX)) as u16;
    let body = if let Some(b64) = get_optional_str(payload, "bodyBase64") {
        decode_b64_limited(b64, MAX_LLM_RESPONSE_BYTES as usize, "bodyBase64")?
    } else {
        get_optional_str(payload, "body")
            .unwrap_or("")
            .as_bytes()
            .to_vec()
    };
    let response = AiResponse {
        status,
        body,
        network_error: get_optional_str(payload, "networkError")
            .unwrap_or("")
            .to_owned(),
        timed_out: payload
            .get("timedOut")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };
    let reply = ai_read_reply(&settings, &response);
    Ok(ai_reply_to_json(&reply))
}

fn exec_ai_send_message(payload: &Value) -> Result<Value, ExecutorError> {
    let settings = parse_ai_settings(payload);
    if settings.provider == "local" {
        return Err(ExecutorError::new(
            "local_llm_runner_unavailable",
            "Local on-device llama.cpp runner is not attached in brulion-platform-ffi",
        ));
    }
    let req = parse_ai_request(payload)?;
    let allow_localhost = payload
        .get("allowLocalhost")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let timeout_ms = payload
        .get("timeoutMs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_LLM_TIMEOUT_MS)
        .clamp(MIN_HTTP_TIMEOUT_MS, MAX_LLM_TIMEOUT_MS);

    let call = ai_http_request(&settings, &req, false)
        .map_err(|e| ExecutorError::new("ai_request_error", e))?;
    let (target, is_loopback) = validate_llm_url(&call.url, allow_localhost)?;
    if is_loopback {
        verify_loopback_dns(&target)?;
    } else {
        verify_dns_addresses_public(&target)?;
    }

    let mut builder = ureq::http::Request::builder()
        .method(call.method.as_str())
        .uri(call.url.as_str());
    for (k, v) in &call.headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    let ureq_req = builder
        .body(call.body)
        .map_err(|e| ExecutorError::invalid_payload(mask_paths(&e.to_string())))?;

    use ureq::RequestExt;
    let agent = tls_agent();
    let mut response = ureq_req
        .with_agent(&agent)
        .configure()
        .timeout_global(Some(Duration::from_millis(timeout_ms)))
        .run()
        .map_err(|err| {
            let code = match err {
                ureq::Error::Timeout(_) => "http_timeout",
                _ => "http_transport_error",
            };
            ExecutorError::new(code, mask_paths(&err.to_string()))
        })?;

    let status = response.status().as_u16();
    let mut buf = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_LLM_RESPONSE_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| ExecutorError::new("http_read_error", mask_paths(&e.to_string())))?;
    let truncated = buf.len() as u64 > MAX_LLM_RESPONSE_BYTES;
    if truncated {
        buf.truncate(MAX_LLM_RESPONSE_BYTES as usize);
    }

    let ai_resp = AiResponse::new(status, buf);
    let reply = ai_read_reply(&settings, &ai_resp);
    let reply_json = ai_reply_to_json(&reply);

    Ok(json!({
        "ok": reply.ok,
        "provider": settings.provider,
        "url": call.url,
        "status": status,
        "transport": "ureq+rustls",
        "truncated": truncated,
        "text": reply.text,
        "error": reply.error,
        "model": reply.model,
        "stopReason": reply.stop_reason,
        "inputTokens": reply.input_tokens,
        "outputTokens": reply.output_tokens,
        "thoughts": reply.thoughts,
        "toolCalls": reply_json["toolCalls"],
        "reply": reply_json,
    }))
}

// ---- 9. Speech-to-text executor (brulion-speech + brulion-media::transcript + whisper-cli) -----

fn exec_stt_runtime(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_stt_runtime_required")?;
    let op = get_required_str(payload, "op")?;
    match op {
        "stt_models" => exec_stt_models(),
        "stt_languages" => exec_stt_languages(payload),
        "stt_status" => exec_stt_status(),
        "stt_parse_segments" => exec_stt_parse_segments(payload),
        "stt_place_transcript" => exec_stt_place_transcript(payload),
        "stt_transcribe_wav" => exec_stt_transcribe_wav(payload, ctx),
        other => Err(ExecutorError::new(
            "unsupported_stt_op",
            format!("Unsupported STT op `{other}`"),
        )),
    }
}

fn exec_stt_models() -> Result<Value, ExecutorError> {
    let models: Vec<Value> = speech_models()
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "name": m.name,
                "label": m.label,
                "maker": m.maker,
                "format": m.format,
                "license": m.license,
                "licenseUrl": m.license_url,
                "pageUrl": m.page_url,
                "file": {
                    "name": m.file.name,
                    "url": m.file.url,
                    "sha256": m.file.sha256,
                    "bytes": m.file.bytes,
                },
            })
        })
        .collect();
    Ok(json!({
        "ok": true,
        "count": models.len(),
        "models": models,
    }))
}

fn exec_stt_languages(payload: &Value) -> Result<Value, ExecutorError> {
    let requested = get_optional_str(payload, "language").unwrap_or("");
    Ok(json!({
        "ok": true,
        "languages": SPEECH_LANGUAGES,
        "default": SPEECH_LANGUAGES[0],
        "resolved": known_language(requested),
    }))
}

fn exec_stt_status() -> Result<Value, ExecutorError> {
    let cli = find_in_path("whisper-cli");
    let server = find_in_path("whisper-server");
    Ok(json!({
        "ok": true,
        "available": cli.is_some() || server.is_some(),
        "whisperCliPath": cli.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "whisperServerPath": server.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "modelsCount": speech_models().len(),
        "languages": SPEECH_LANGUAGES,
    }))
}

fn parse_speech_segments_array(arr: &[Value]) -> Result<Vec<SpeechSegment>, ExecutorError> {
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let start_ms = item
            .get("startMs")
            .or_else(|| item.get("start_ms"))
            .and_then(Value::as_i64)
            .or_else(|| {
                item.get("offsets")
                    .and_then(|o| o.get("from"))
                    .and_then(Value::as_i64)
            })
            .unwrap_or(0);
        let end_ms = item
            .get("endMs")
            .or_else(|| item.get("end_ms"))
            .and_then(Value::as_i64)
            .or_else(|| {
                item.get("offsets")
                    .and_then(|o| o.get("to"))
                    .and_then(Value::as_i64)
            })
            .unwrap_or(start_ms);
        let text = item.get("text").and_then(Value::as_str).ok_or_else(|| {
            ExecutorError::invalid_payload(format!("segments[{idx}].text must be a string"))
        })?;
        out.push(SpeechSegment::new(start_ms, end_ms, text));
    }
    Ok(out)
}

fn segments_to_json(segments: &[SpeechSegment]) -> Vec<Value> {
    segments
        .iter()
        .map(|s| {
            json!({
                "startMs": s.start_ms,
                "endMs": s.end_ms,
                "text": s.text,
            })
        })
        .collect()
}

fn exec_stt_parse_segments(payload: &Value) -> Result<Value, ExecutorError> {
    let arr = payload
        .get("segments")
        .or_else(|| payload.get("transcription"))
        .and_then(Value::as_array)
        .ok_or_else(|| {
            ExecutorError::invalid_payload("missing array `segments` or `transcription`")
        })?;
    let raw = parse_speech_segments_array(arr)?;
    let raw_count = raw.len();
    let spoken = spoken_segments(&raw);
    let texts = spoken_texts(&raw);
    let paragraphs = transcript_paragraphs(&spoken, &ParagraphRules::default());
    let text_refs: Vec<&str> = spoken.iter().map(|s| s.text.as_str()).collect();
    let joined = transcript_text(&text_refs);

    Ok(json!({
        "ok": true,
        "codec": "brulion-speech+brulion-media",
        "rawCount": raw_count,
        "droppedCount": raw_count.saturating_sub(spoken.len()),
        "segments": segments_to_json(&spoken),
        "texts": texts,
        "paragraphs": segments_to_json(&paragraphs),
        "joinedText": joined,
    }))
}

fn exec_stt_place_transcript(payload: &Value) -> Result<Value, ExecutorError> {
    let content = get_optional_str(payload, "content")
        .ok_or_else(|| ExecutorError::invalid_payload("missing string `content`"))?;
    let target = get_required_str(payload, "target")?;
    let near_line = payload
        .get("nearLine")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    let duration_ms = payload.get("durationMs").and_then(Value::as_i64);

    let placed = if let Some(arr) = payload
        .get("segments")
        .or_else(|| payload.get("paragraphs"))
        .and_then(Value::as_array)
    {
        let raw = parse_speech_segments_array(arr)?;
        let spoken = spoken_segments(&raw);
        let paragraphs = transcript_paragraphs(&spoken, &ParagraphRules::default());
        place_timed_transcript(content, target, near_line, &paragraphs, duration_ms)
    } else if let Some(text) = get_optional_str(payload, "text") {
        let escaped = transcript_text(&[text]);
        place_transcript(content, target, near_line, &escaped)
    } else {
        return Err(ExecutorError::invalid_payload(
            "missing `text`, `segments`, or `paragraphs`",
        ));
    };

    match placed {
        Some(p) => Ok(json!({
            "ok": true,
            "placed": true,
            "content": p.content,
            "line": p.line,
        })),
        None => Ok(json!({
            "ok": true,
            "placed": false,
            "reason": "embed_not_found_or_empty",
        })),
    }
}

fn exec_stt_transcribe_wav(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    let rel_wav = get_optional_str(payload, "wavRelPath")
        .or_else(|| get_optional_str(payload, "relPath"))
        .or_else(|| get_optional_str(payload, "wavPath"))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ExecutorError::invalid_payload("missing `wavRelPath` (vault-relative path to WAV file)")
        })?;
    let (raw_root, _canon_root) = resolve_vault_root_dir(payload, ctx)?;
    let (resolved_wav, exists) = validate_vault_jail_path(&raw_root, rel_wav)?;
    if !exists || !resolved_wav.abs.is_file() {
        return Err(ExecutorError::new(
            "wav_not_found",
            format!("Audio file `{}` does not exist in vault", resolved_wav.rel),
        ));
    }
    if !resolved_wav.rel.to_ascii_lowercase().ends_with(".wav") {
        return Err(ExecutorError::invalid_payload(
            "Only `.wav` files are accepted by stt_transcribe_wav",
        ));
    }
    let meta = std::fs::metadata(&resolved_wav.abs)
        .map_err(|e| ExecutorError::new("file_read_error", format!("Cannot stat WAV file: {e}")))?;
    if meta.len() > MAX_WAV_INPUT_BYTES {
        return Err(ExecutorError::invalid_payload(format!(
            "WAV file exceeds maximum size ({MAX_WAV_INPUT_BYTES} bytes)"
        )));
    }

    let language = known_language(get_optional_str(payload, "language").unwrap_or("auto"));
    let model_id = get_optional_str(payload, "modelId").unwrap_or("");
    let _known_model = if model_id.is_empty() {
        speech_model("")
    } else {
        speech_model(model_id)
    };

    let Some(whisper_cli) = find_in_path("whisper-cli") else {
        return Err(ExecutorError::new(
            "whisper_binary_not_installed",
            "whisper-cli is not installed on PATH; install whisper.cpp or attach an OS dictation engine",
        ));
    };

    let model_path_raw = get_optional_str(payload, "modelPath")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ExecutorError::new(
                "whisper_model_missing",
                "whisper-cli is installed, but no `modelPath` was provided",
            )
        })?;
    if model_path_raw.contains('\0') {
        return Err(ExecutorError::invalid_payload(
            "modelPath contains a NUL byte",
        ));
    }
    let model_path = std::fs::canonicalize(Path::new(model_path_raw)).map_err(|e| {
        ExecutorError::new(
            "whisper_model_missing",
            format!("Cannot open Whisper model `{model_path_raw}`: {e}"),
        )
    })?;
    if !model_path.is_file() {
        return Err(ExecutorError::new(
            "whisper_model_missing",
            "Whisper modelPath must point to a file",
        ));
    }

    let tmp = TempDirGuard::new("whisper")?;
    let out_prefix = tmp.path().join("transcript");
    let model_str = model_path.to_string_lossy().into_owned();
    let wav_str = resolved_wav.abs.to_string_lossy().into_owned();
    let prefix_str = out_prefix.to_string_lossy().into_owned();

    run_tool_argv(
        &whisper_cli,
        &[
            "-m",
            &model_str,
            "-f",
            &wav_str,
            "-l",
            &language,
            "-oj",
            "-of",
            &prefix_str,
            "--no-prints",
        ],
        "whisper-cli",
    )?;

    let out_json_path = tmp.path().join("transcript.json");
    let raw_json = read_file_bounded(&out_json_path, MAX_TOOL_OUTPUT_BYTES)?;
    let parsed: Value = serde_json::from_slice(&raw_json).map_err(|e| {
        ExecutorError::new(
            "whisper_output_invalid",
            format!("whisper-cli produced invalid JSON: {e}"),
        )
    })?;
    let arr = parsed
        .get("transcription")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            ExecutorError::new(
                "whisper_output_invalid",
                "whisper-cli JSON is missing `transcription` array",
            )
        })?;
    let raw = parse_speech_segments_array(arr)?;
    let spoken = spoken_segments(&raw);
    let texts = spoken_texts(&raw);
    let text_refs: Vec<&str> = spoken.iter().map(|s| s.text.as_str()).collect();
    let joined = transcript_text(&text_refs);

    Ok(json!({
        "ok": true,
        "runtime": "whisper-cli",
        "language": language,
        "wavRelPath": resolved_wav.rel,
        "segments": segments_to_json(&spoken),
        "texts": texts,
        "joinedText": joined,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unlocked_ctx() -> SessionContext {
        SessionContext {
            locked: false,
            active_vault_path: None,
            config_dir: None,
            data_dir: None,
            pty: Arc::new(PtyManager::new()),
        }
    }

    fn locked_ctx() -> SessionContext {
        SessionContext {
            locked: true,
            active_vault_path: Some("/tmp/vault".into()),
            config_dir: Some(PathBuf::from("/tmp/cfg")),
            data_dir: Some(PathBuf::from("/tmp/data")),
            pty: Arc::new(PtyManager::new()),
        }
    }

    #[test]
    fn ambiguous_and_private_hosts_are_strictly_blocked_by_ssrf_guard() {
        assert!(validate_remote_url_ssrf("http://example.com").is_err());
        assert_eq!(
            validate_remote_url_ssrf("http://example.com")
                .unwrap_err()
                .code,
            "plaintext_http_rejected"
        );
        assert_eq!(
            validate_remote_url_ssrf("file:///etc/passwd")
                .unwrap_err()
                .code,
            "invalid_scheme"
        );
        for blocked in [
            "https://127.0.0.1/hook",
            "https://localhost/hook",
            "https://[::1]/hook",
            "https://10.0.0.1/admin",
            "https://172.16.5.4/internal",
            "https://192.168.1.10/status",
            "https://169.254.169.254/latest/meta-data/",
            "https://100.64.0.1/ts",
            "https://0.0.0.0/",
            "https://2130706433/",
            "https://0x7f000001/",
            "https://0177.0.0.1/",
            "https://user:pass@example.com/hook",
            "https://nas.local/api",
            "https://svc.internal/api",
        ] {
            let err = validate_remote_url_ssrf(blocked).unwrap_err();
            assert_eq!(
                err.code, "ssrf_blocked",
                "expected ssrf_blocked for {blocked}"
            );
        }
        let ok = validate_remote_url_ssrf("https://example.com:8443/api/test").unwrap();
        assert_eq!(ok.host, "example.com");
        assert_eq!(ok.port, 8443);
    }

    #[test]
    fn llm_url_guard_allows_only_exact_loopback_when_allow_localhost_is_true() {
        // Default (allow_localhost = false) rejects loopback and plaintext http.
        assert_eq!(
            validate_llm_url("http://127.0.0.1:11434/v1/chat/completions", false)
                .unwrap_err()
                .code,
            "plaintext_http_rejected"
        );
        assert_eq!(
            validate_llm_url("https://127.0.0.1:11434/v1/messages", false)
                .unwrap_err()
                .code,
            "ssrf_blocked"
        );

        // allow_localhost = true permits ONLY 127.0.0.1, [::1], and localhost.
        for ok_url in [
            "http://127.0.0.1:11434/v1/chat/completions",
            "http://[::1]:8080/v1/messages",
            "http://localhost:11434/v1/chat/completions",
            "http://LOCALHOST:11434/v1/messages",
        ] {
            let (_, is_lb) = validate_llm_url(ok_url, true).expect(ok_url);
            assert!(is_lb, "expected loopback flag for {ok_url}");
        }

        for blocked_http in [
            "http://10.0.0.1:11434/v1/chat/completions",
            "http://192.168.1.5:11434/v1/chat/completions",
            "http://169.254.169.254/latest/meta-data/",
            "http://127.0.0.2:11434/v1/chat/completions",
            "http://example.com/v1/chat/completions",
            "http://nas.local:11434/v1/chat/completions",
        ] {
            let err = validate_llm_url(blocked_http, true).unwrap_err();
            assert_eq!(
                err.code, "plaintext_http_rejected",
                "expected plaintext_http_rejected for {blocked_http}"
            );
        }

        for blocked_ssrf in [
            "http://user:pass@127.0.0.1:11434/v1/messages",
            "http://2130706433:11434/v1/messages",
            "http://0x7f000001:11434/v1/messages",
            "http://0177.0.0.1:11434/v1/messages",
            "https://10.0.0.1:8443/v1/messages",
        ] {
            let err = validate_llm_url(blocked_ssrf, true).unwrap_err();
            assert_eq!(
                err.code, "ssrf_blocked",
                "expected ssrf_blocked for {blocked_ssrf}"
            );
        }
    }

    #[test]
    fn locked_session_refuses_all_sensitive_effects() {
        let ctx = locked_ctx();
        for (kind, payload) in [
            (
                "host_sandbox_vm_required",
                json!({"op": "luau_eval", "code": "1 + 1"}),
            ),
            (
                "host_pdf_codec_required",
                json!({"op": "pdf_outline", "pdfBase64": "JVBERi0="}),
            ),
            (
                "host_image_codec_required",
                json!({"op": "inspect_image", "imageBase64": "AAAA"}),
            ),
            (
                "host_tls_required",
                json!({"op": "validate_url", "url": "https://example.com"}),
            ),
            (
                "host_process_runtime_required",
                json!({"op": "git_status", "repoPath": "/tmp"}),
            ),
            ("host_pty_required", json!({"op": "pty_spawn"})),
            ("host_pty_required", json!({"op": "pty_list"})),
            (
                "host_llm_provider_required",
                json!({"op": "ai_send_message", "prompt": "hi"}),
            ),
            (
                "host_stt_runtime_required",
                json!({"op": "stt_transcribe_wav", "wavRelPath": "voice.wav"}),
            ),
            (
                "host_os_adapter_required",
                json!({"op": "keychain_get", "key": "api_key"}),
            ),
            (
                "host_os_adapter_required",
                json!({"op": "vault_reveal_path", "relPath": "Projekty/Żółw.md"}),
            ),
            (
                "host_os_adapter_required",
                json!({"op": "watch_dir_snapshot", "vaultRoot": "/tmp"}),
            ),
            (
                "host_os_adapter_required",
                json!({"op": "vault_list_attachments", "vaultRoot": "/tmp"}),
            ),
        ] {
            let err = execute_host_effect(kind, &payload.to_string(), &ctx).unwrap_err();
            assert_eq!(
                err.code, "app_locked",
                "expected app_locked for {kind}/{payload}"
            );
        }
        // Non-secret keychain_status and os_capabilities remain readable while locked.
        let st = execute_host_effect(
            "host_os_adapter_required",
            r#"{"op":"keychain_status"}"#,
            &ctx,
        )
        .unwrap();
        assert!(st.get("backend").and_then(Value::as_str).is_some());
        let caps = execute_host_effect(
            "host_os_adapter_required",
            r#"{"op":"os_capabilities"}"#,
            &ctx,
        )
        .unwrap();
        assert_eq!(
            caps["nativeShellRequired"]["tray"]["supportedInFfi"],
            json!(false)
        );
    }

    #[test]
    fn percent_traversal_detection_catches_single_and_double_encodings() {
        assert!(contains_percent_traversal("a/%2e%2e/secret"));
        assert!(contains_percent_traversal("a/%2E%2E/secret"));
        assert!(contains_percent_traversal("a%2fsecret"));
        assert!(contains_percent_traversal("a%5csecret"));
        assert!(contains_percent_traversal("a%252e%252e/secret"));
        assert!(contains_percent_traversal("note%00.md"));
        assert!(!contains_percent_traversal("Projekty/Żółw ąćęłńóśźż.md"));
    }

    #[test]
    fn unattached_and_missing_op_runtimes_return_honest_structured_errors() {
        let ctx = unlocked_ctx();
        for (kind, expected_code) in [
            ("host_pty_required", "invalid_payload"),
            ("host_stt_runtime_required", "invalid_payload"),
            ("host_llm_provider_required", "invalid_payload"),
            ("delegate_rust_ffi", "delegate_rust_ffi"),
            ("no_such_effect", "unknown_host_effect"),
        ] {
            let err = execute_host_effect(kind, "{}", &ctx).unwrap_err();
            assert_eq!(err.code, expected_code, "kind={kind}");
        }
    }

    #[test]
    fn attachment_classifier_recognizes_common_vault_formats() {
        assert_eq!(
            classify_attachment_kind("docs/raport.PDF"),
            Some(("pdf", "pdf".into()))
        );
        assert_eq!(
            classify_attachment_kind("img/żółw.png"),
            Some(("image", "png".into()))
        );
        assert_eq!(
            classify_attachment_kind("voice/notatka.m4a"),
            Some(("audio", "m4a".into()))
        );
        assert_eq!(
            classify_attachment_kind("clip.mp4"),
            Some(("video", "mp4".into()))
        );
        assert_eq!(
            classify_attachment_kind("plan.docx"),
            Some(("document", "docx".into()))
        );
        assert_eq!(classify_attachment_kind("notes/index.md"), None);
    }

    #[test]
    fn png_ihdr_parser_reads_dimensions_and_rejects_truncation() {
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&320u32.to_be_bytes());
        png.extend_from_slice(&240u32.to_be_bytes());
        png.push(8); // bit depth
        png.push(6); // RGBA
        png.extend_from_slice(&[0, 0, 0]);
        assert_eq!(parse_png_ihdr(&png), Some((320, 240, 8, 6)));
        assert_eq!(parse_png_ihdr(&png[..20]), None);
    }

    #[test]
    fn key_and_sandbox_validation_helpers_reject_bad_inputs() {
        let ctx = unlocked_ctx();
        assert_eq!(
            execute_host_effect("host_sandbox_vm_required", "not-json", &ctx)
                .unwrap_err()
                .code,
            "invalid_payload"
        );
        assert_eq!(
            execute_host_effect("host_sandbox_vm_required", "[]", &ctx)
                .unwrap_err()
                .code,
            "invalid_payload"
        );
        assert_eq!(
            validate_keychain_key(&json!({"key": "bad key"}))
                .unwrap_err()
                .code,
            "invalid_payload"
        );
    }
}
