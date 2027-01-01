//! Capability Seams (ABI v2 Stage 4): typed request/response contracts, sanitization, size caps,
//! and untrusted-data framing for `tools`, `prompt-sections`, `importer`, `exporter`, and
//! `webhook-trigger`.
//!
//! All seam calls run inside `wasmi` with `no_writes = true` (except `tools` when the tool
//! explicitly declares `mutates: true`, the caller is not `readOnly`, and the plugin holds the
//! approved `write` permission) and with suspends (`ask`/`choose`/`form`/`ai`) strictly forbidden.

#![forbid(unsafe_code)]

use brulion_crypto::{Base64Mode, decode_base64};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::abi::{
    MAX_IPC_BYTES, MAX_PROMPT_SECTION_BYTES, MAX_TOTAL_PROMPT_SECTIONS_BYTES, cut_utf8,
    strip_control_chars, wrap_untrusted_plugin_data,
};

/// Standardized Stage 4 capability seams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SeamKind {
    Tools,
    PromptSections,
    Importer,
    Exporter,
    WebhookTrigger,
}

impl SeamKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::PromptSections => "prompt-sections",
            Self::Importer => "importer",
            Self::Exporter => "exporter",
            Self::WebhookTrigger => "webhook-trigger",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "tools" => Some(Self::Tools),
            "prompt-sections" => Some(Self::PromptSections),
            "importer" => Some(Self::Importer),
            "exporter" => Some(Self::Exporter),
            "webhook-trigger" => Some(Self::WebhookTrigger),
            _ => None,
        }
    }
}

/// Execution scope handed to a plugin tool invocation (`kind: "tool"`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallScope {
    #[serde(default)]
    pub thread_id: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub notes_access: bool,
    #[serde(default)]
    pub read_only: bool,
}

/// Input payload sent to `brulion_call` with `kind: "tool"`, `action: "<toolset_id>"`,
/// `name: "<tool_name>"`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallInput {
    #[serde(default)]
    pub args: JsonValue,
    #[serde(default)]
    pub scope: ToolCallScope,
}

/// Input payload sent to a `prompt-sections` seam provider.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSectionInput {
    #[serde(default)]
    pub thread_id: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_page: Option<String>,
    #[serde(default)]
    pub notes_access: bool,
    #[serde(default)]
    pub language: String,
}

/// Raw JSON shape returned by a `prompt-sections` seam provider.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPromptSectionOutput {
    #[serde(default)]
    title: String,
    #[serde(default)]
    markdown: String,
}

/// Sanitized, byte-capped, and untrusted-fenced output of one `prompt-sections` provider.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSectionOutput {
    pub plugin_id: String,
    pub key: String,
    pub title: String,
    /// Clean, UTF-8-truncated raw markdown (`<= MAX_PROMPT_SECTION_BYTES`).
    pub markdown: String,
    /// Untrusted-data backtick-fenced prompt block ready for injection into the model prompt.
    pub fenced_markdown: String,
    pub truncated: bool,
    pub warnings: Vec<String>,
}

/// Sanitizes, truncates to `<= MAX_PROMPT_SECTION_BYTES` on a valid UTF-8 boundary, strips NUL /
/// control characters, and wraps `markdown` inside an untrusted-data backtick fence.
pub fn sanitize_prompt_section(
    plugin_id: &str,
    key: &str,
    title: &str,
    markdown: &str,
) -> PromptSectionOutput {
    let mut warnings = Vec::new();
    let clean_title = strip_control_chars(title)
        .replace(['\n', '\r'], " ")
        .trim()
        .to_string();
    let clean_body = strip_control_chars(markdown);
    let (bounded, truncated) = cut_utf8(&clean_body, MAX_PROMPT_SECTION_BYTES);
    if truncated {
        warnings.push(format!(
            "prompt-sections `{plugin_id}:{key}` exceeded {MAX_PROMPT_SECTION_BYTES} bytes and was truncated at a UTF-8 boundary"
        ));
    }
    let body_owned = bounded.to_string();
    let payload_with_title = if clean_title.is_empty() {
        body_owned.clone()
    } else {
        format!("## {clean_title}\n\n{body_owned}")
    };
    let fenced_markdown = wrap_untrusted_plugin_data(plugin_id, key, &payload_with_title);
    PromptSectionOutput {
        plugin_id: plugin_id.to_string(),
        key: key.to_string(),
        title: clean_title,
        markdown: body_owned,
        fenced_markdown,
        truncated,
        warnings,
    }
}

/// Parses and sanitizes the JSON value returned by a `prompt-sections` seam call.
pub fn parse_prompt_section_output(
    plugin_id: &str,
    key: &str,
    raw: &JsonValue,
) -> Result<PromptSectionOutput, String> {
    let parsed: RawPromptSectionOutput = serde_json::from_value(raw.clone())
        .map_err(|e| format!("invalid prompt-sections output from `{plugin_id}:{key}`: {e}"))?;
    Ok(sanitize_prompt_section(
        plugin_id,
        key,
        &parsed.title,
        &parsed.markdown,
    ))
}

/// Aggregates multiple sanitized prompt sections under the per-turn
/// [`MAX_TOTAL_PROMPT_SECTIONS_BYTES`] (32 KiB) cap.
pub fn cap_prompt_sections(
    sections: Vec<PromptSectionOutput>,
) -> (Vec<PromptSectionOutput>, Vec<String>) {
    let mut kept = Vec::new();
    let mut warnings = Vec::new();
    let mut total_bytes = 0usize;

    for mut sec in sections {
        warnings.append(&mut sec.warnings);
        if sec.markdown.trim().is_empty() {
            continue;
        }
        let remaining = MAX_TOTAL_PROMPT_SECTIONS_BYTES.saturating_sub(total_bytes);
        if remaining == 0 {
            warnings.push(format!(
                "prompt-sections `{}:{}` skipped: total prompt section budget ({MAX_TOTAL_PROMPT_SECTIONS_BYTES} bytes) exhausted",
                sec.plugin_id, sec.key
            ));
            continue;
        }
        if sec.markdown.len() > remaining {
            let (slice, _) = cut_utf8(&sec.markdown, remaining);
            let mut trimmed = sanitize_prompt_section(&sec.plugin_id, &sec.key, &sec.title, slice);
            trimmed.truncated = true;
            warnings.push(format!(
                "prompt-sections `{}:{}` truncated to fit {MAX_TOTAL_PROMPT_SECTIONS_BYTES}-byte turn budget",
                sec.plugin_id, sec.key
            ));
            total_bytes = total_bytes.saturating_add(trimmed.markdown.len());
            kept.push(trimmed);
        } else {
            total_bytes = total_bytes.saturating_add(sec.markdown.len());
            kept.push(sec);
        }
    }

    (kept, warnings)
}

/// One in-memory input file passed to a plugin `importer` seam.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeamInputFile {
    pub path: String,
    pub content_base64: String,
}

/// Input payload sent to a plugin `importer` seam.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImporterSeamInput {
    #[serde(default)]
    pub files: Vec<SeamInputFile>,
    #[serde(default)]
    pub target_folder: String,
    #[serde(default)]
    pub options: JsonValue,
}

/// One output file returned by a plugin `importer` seam (persisted strictly by trusted Rust host).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImporterOutputFile {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_base64: Option<String>,
    #[serde(default)]
    pub append: bool,
}

/// Validated output of a plugin `importer` seam.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImporterSeamOutput {
    #[serde(default)]
    pub files: Vec<ImporterOutputFile>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Decoded file entry produced by [`validate_importer_output`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImporterFile {
    pub path: String,
    pub data: Vec<u8>,
    pub append: bool,
}

/// Validates and decodes the JSON output returned by a plugin `importer` seam, enforcing the
/// [`MAX_IPC_BYTES`] cumulative decoded-size cap.
pub fn validate_importer_output(
    raw: &JsonValue,
) -> Result<(Vec<DecodedImporterFile>, Vec<String>), String> {
    let parsed: ImporterSeamOutput = serde_json::from_value(raw.clone())
        .map_err(|e| format!("invalid importer seam output JSON: {e}"))?;
    let mut out = Vec::with_capacity(parsed.files.len());
    let mut total_bytes = 0usize;
    for file in parsed.files {
        let data = if let Some(b64) = file.content_base64.as_deref() {
            decode_base64(b64.trim(), Base64Mode::Forgiving).ok_or_else(|| {
                format!("importer seam returned invalid base64 for `{}`", file.path)
            })?
        } else if let Some(text) = file.text {
            text.into_bytes()
        } else {
            Vec::new()
        };
        total_bytes = total_bytes.saturating_add(data.len());
        if total_bytes > MAX_IPC_BYTES {
            return Err(format!(
                "importer seam total decoded output exceeds {MAX_IPC_BYTES} bytes"
            ));
        }
        out.push(DecodedImporterFile {
            path: file.path,
            data,
            append: file.append,
        });
    }
    Ok((out, parsed.warnings))
}

/// Input payload sent to a plugin `exporter` seam.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExporterSeamInput {
    pub page_id: String,
    pub title: String,
    pub markdown: String,
    #[serde(default)]
    pub frontmatter: JsonValue,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub options: JsonValue,
}

/// Validated output returned by a plugin `exporter` seam.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExporterSeamOutput {
    #[serde(default)]
    pub file_name: String,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub content_base64: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Sanitizes a plugin-supplied export filename down to a safe single-segment basename (no path
/// separators, no `..`, no NUL or control characters, no leading dot).
pub fn sanitize_export_filename(raw: &str, fallback: &str) -> String {
    let cleaned = strip_control_chars(raw);
    let candidate = cleaned
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim()
        .trim_start_matches('.');
    let safe: String = candidate
        .chars()
        .map(|c| match c {
            ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ => c,
        })
        .collect();
    let trimmed = safe.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." || trimmed.contains("..") {
        let fb = fallback.trim();
        if fb.is_empty() {
            "export.txt".to_string()
        } else {
            fb.to_string()
        }
    } else {
        trimmed.chars().take(180).collect()
    }
}

/// Validates a plugin `exporter` seam output: checks base64 decoding, enforces [`MAX_IPC_BYTES`],
/// sanitizes `fileName` (basename only), and normalizes `mimeType`.
pub fn validate_exporter_output(
    raw: &JsonValue,
    fallback_file_name: &str,
) -> Result<(ExporterSeamOutput, usize), String> {
    let mut parsed: ExporterSeamOutput = serde_json::from_value(raw.clone())
        .map_err(|e| format!("invalid exporter seam output JSON: {e}"))?;
    let decoded = decode_base64(parsed.content_base64.trim(), Base64Mode::Forgiving)
        .ok_or_else(|| "exporter seam returned invalid base64 content".to_string())?;
    if decoded.len() > MAX_IPC_BYTES {
        return Err(format!(
            "exporter seam output exceeds {MAX_IPC_BYTES} bytes ({} bytes)",
            decoded.len()
        ));
    }
    parsed.file_name = sanitize_export_filename(&parsed.file_name, fallback_file_name);
    let mime = strip_control_chars(&parsed.mime_type).trim().to_string();
    parsed.mime_type = if mime.is_empty() {
        "application/octet-stream".to_string()
    } else {
        mime
    };
    Ok((parsed, decoded.len()))
}

/// Input payload sent to a plugin `webhook-trigger` seam AFTER `brulion-webhook` token auth,
/// cooldown, and body UTF-8/size validation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookTriggerInput {
    pub hook_id: String,
    pub hook_name: String,
    pub prompt: String,
    pub body_kind: String,
    pub body_text: String,
    pub body_bytes: usize,
    pub cut: bool,
}

/// Output returned by a plugin `webhook-trigger` seam (host re-frames any text as untrusted data
/// and writes strictly through the vault jail).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookTriggerOutput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default)]
    pub ignore: bool,
}

/// Validates and sanitizes a plugin `webhook-trigger` seam output.
pub fn validate_webhook_trigger_output(raw: &JsonValue) -> Result<WebhookTriggerOutput, String> {
    let mut parsed: WebhookTriggerOutput = serde_json::from_value(raw.clone())
        .map_err(|e| format!("invalid webhook-trigger seam output JSON: {e}"))?;
    if let Some(md) = parsed.markdown.take() {
        let clean = strip_control_chars(&md);
        let (bounded, _) = cut_utf8(&clean, MAX_IPC_BYTES.min(256 * 1024));
        parsed.markdown = Some(bounded.to_string());
    }
    if let Some(title) = parsed.title.take() {
        let clean = strip_control_chars(&title)
            .replace(['\n', '\r'], " ")
            .trim()
            .chars()
            .take(160)
            .collect::<String>();
        parsed.title = (!clean.is_empty()).then_some(clean);
    }
    if let Some(prompt) = parsed.prompt.take() {
        let clean = strip_control_chars(&prompt);
        let (bounded, _) = cut_utf8(&clean, 16 * 1024);
        parsed.prompt = Some(bounded.to_string());
    }
    Ok(parsed)
}
