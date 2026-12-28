//! Audited pure-Rust native `HostEffect` executors for `brulion-platform-ffi`.
//!
//! Executes real sandboxed, codec, TLS/SSRF, read-only git, OS keychain, and vault-jail
//! operations behind `brulion_session_host_effect`, enforcing App Lock refusal rules and
//! returning explicit structured errors (`{"code":"...","message":"..."}`) whenever an
//! operation is disallowed or requires an unattached host runtime (PTY, STT, LLM, PDF raster).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::io::{Cursor, Read};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use brulion_app_host::{keychain, paths};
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
use brulion_pdfoutline::{Limits as PdfLimits, read_annotations, read_outline};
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
const MAX_HTTP_RESPONSE_BYTES: u64 = 256 * 1024;
const MAX_GIT_STDOUT_BYTES: usize = 512 * 1024;
const MAX_GIT_DIFF_BYTES: usize = 128 * 1024;
const MAX_DOCSCAN_PAGES: usize = 64;
const DEFAULT_HTTP_TIMEOUT_MS: u64 = 10_000;
const MIN_HTTP_TIMEOUT_MS: u64 = 100;
const MAX_HTTP_TIMEOUT_MS: u64 = 30_000;
const DEFAULT_LUAU_MEMORY_BYTES: i64 = 4 * 1024 * 1024;
const MIN_LUAU_MEMORY_BYTES: i64 = 64 * 1024;
const MAX_LUAU_MEMORY_BYTES: i64 = 16 * 1024 * 1024;
const DEFAULT_LUAU_TIMEOUT_MS: i64 = 250;
const MAX_LUAU_TIMEOUT_MS: i64 = 2_000;
const MAX_DOCSCAN_SIDE: i32 = 3_508;
const DEFAULT_DOCSCAN_SIDE: i32 = 1_600;
const MAX_IMAGE_PIXELS: usize = 4096 * 4096;

/// Snapshot of session state extracted before invoking a potentially blocking executor so the
/// session mutex is never held across TLS network calls or git subprocesses.
#[derive(Debug, Clone)]
pub struct SessionContext {
    pub locked: bool,
    pub active_vault_path: Option<String>,
    pub config_dir: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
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
        "host_pty_required" => Err(ExecutorError::new(
            "host_pty_required",
            "PTY terminal runtime is not attached in brulion-platform-ffi; attach a platform PTY host",
        )),
        "host_stt_runtime_required" => Err(ExecutorError::new(
            "host_stt_runtime_required",
            "Speech-to-text runtime is not attached in brulion-platform-ffi; attach Whisper or an OS dictation engine",
        )),
        "host_llm_provider_required" => Err(ExecutorError::new(
            "host_llm_provider_required",
            "No LLM provider runtime is configured for brulion-platform-ffi",
        )),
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

// ---- 2. PDF codec executor (brulion-pdfoutline + brulion-docscan) ------------------------------

fn exec_pdf_codec(payload: &Value, ctx: &SessionContext) -> Result<Value, ExecutorError> {
    require_unlocked(ctx, "host_pdf_codec_required")?;
    let op = get_required_str(payload, "op")?;
    match op {
        "pdf_outline" => exec_pdf_outline(payload),
        "pdf_annotations" => exec_pdf_annotations(payload),
        "docscan_to_pdf" | "docscan_save_pages_pdf" => exec_docscan_to_pdf(payload),
        "pdf_render_page" => Err(ExecutorError::new(
            "host_pdf_renderer_unavailable",
            "PDF page rasterization requires an attached platform PDF renderer (PDFKit/PdfRenderer/pdfium); outline, annotations, and raster-to-PDF are supported",
        )),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn unlocked_ctx() -> SessionContext {
        SessionContext {
            locked: false,
            active_vault_path: None,
            config_dir: None,
            data_dir: None,
        }
    }

    fn locked_ctx() -> SessionContext {
        SessionContext {
            locked: true,
            active_vault_path: Some("/tmp/vault".into()),
            config_dir: Some(PathBuf::from("/tmp/cfg")),
            data_dir: Some(PathBuf::from("/tmp/data")),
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
            (
                "host_os_adapter_required",
                json!({"op": "keychain_get", "key": "api_key"}),
            ),
            (
                "host_os_adapter_required",
                json!({"op": "vault_reveal_path", "relPath": "Projekty/Żółw.md"}),
            ),
        ] {
            let err = execute_host_effect(kind, &payload.to_string(), &ctx).unwrap_err();
            assert_eq!(
                err.code, "app_locked",
                "expected app_locked for {kind}/{payload}"
            );
        }
        // Non-secret keychain_status remains readable while locked.
        let st = execute_host_effect(
            "host_os_adapter_required",
            r#"{"op":"keychain_status"}"#,
            &ctx,
        )
        .unwrap();
        assert!(st.get("backend").and_then(Value::as_str).is_some());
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
    fn unattached_runtimes_return_honest_structured_errors() {
        let ctx = unlocked_ctx();
        for (kind, expected_code) in [
            ("host_pty_required", "host_pty_required"),
            ("host_stt_runtime_required", "host_stt_runtime_required"),
            ("host_llm_provider_required", "host_llm_provider_required"),
            ("delegate_rust_ffi", "delegate_rust_ffi"),
            ("no_such_effect", "unknown_host_effect"),
        ] {
            let err = execute_host_effect(kind, "{}", &ctx).unwrap_err();
            assert_eq!(err.code, expected_code);
        }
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
