//! WASM plugins stored as Markdown notes inside a special notebook folder (`Plugins/`, `Wtyczki/`,
//! or `Erweiterungen/`).
//!
//! A plugin note looks like any other Markdown page in the vault — with frontmatter properties,
//! prose documentation, links and sync history — and carries its WebAssembly payload either:
//!
//! 1. **Embedded directly in the note** inside a fenced block:
//!    - ```` ```wasm ```` or ```` ```wasm-base64 ```` — standard base64-encoded `.wasm` bytes;
//!    - ```` ```wasm+gzip ```` or ```` ```wasm-gzip ```` — gzip-compressed `.wasm` bytes in base64;
//!    - ```` ```wasm+deflate ```` — raw DEFLATE-compressed `.wasm` bytes in base64;
//! 2. **Linked as a companion `.wasm` file** in the same special folder via frontmatter/property
//!    `wasm: my-plugin.wasm` (`plik:: my-plugin.wasm`).
//!
//! Only notes residing in the special plugin folder are recognized as WASM plugin notes, keeping
//! regular notes cleanly separated from executable WebAssembly binaries. The approval hash covers
//! the decoded `.wasm` bytes and sorted permissions only, so editing documentation around the code
//! never invalidates device approval.

use std::io::Read;

use brulion_crypto::{Base64Mode, decode_base64, encode_base64};
use brulion_extensions::pageextension::{extension_id, page_tags, permissions_from};
use brulion_markdown::{ParsedNote, find_frontmatter};
use brulion_util::paths;
use flate2::Compression;
use flate2::read::{DeflateDecoder, GzDecoder};
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};

/// Maximum decompressed `.wasm` binary size accepted from a plugin note (16 MiB).
pub const MAX_WASM_BYTES: usize = 16 << 20;

/// WASM binary magic bytes (`\0asm`).
pub const WASM_MAGIC: &[u8; 4] = b"\0asm";

/// Recognized top-level special folder names (case-insensitive) for WASM plugin notes.
pub const SPECIAL_FOLDERS: [&str; 3] = ["plugins", "wtyczki", "erweiterungen"];

/// Tags that mark a plugin note (in addition to living in the special folder).
pub const PLUGIN_TAGS: [&str; 4] = ["plugin", "wtyczka", "wasm", "wasm-plugin"];

/// Returns the default special folder name for a UI language (`"pl"` -> `"Wtyczki"`, `"de"` ->
/// `"Erweiterungen"`, otherwise `"Plugins"`).
pub fn default_plugin_folder(ui_lang: &str) -> &'static str {
    match ui_lang.trim().to_ascii_lowercase().as_str() {
        "pl" => "Wtyczki",
        "de" => "Erweiterungen",
        _ => "Plugins",
    }
}

/// Returns `true` when `path` resides inside one of the special WASM plugin folders
/// (`Plugins/...`, `Wtyczki/...`, `Erweiterungen/...`, case-insensitive).
pub fn is_wasm_plugin_folder(path: &str) -> bool {
    let norm = paths::normalize(path);
    let Some((first, rest)) = norm.split_once('/') else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    let folded = brulion_text::fold_key(first);
    SPECIAL_FOLDERS.iter().any(|f| *f == folded)
}

/// Encoding of an embedded WASM block in a plugin note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmBlockEncoding {
    /// Raw `.wasm` bytes encoded as base64 (```` ```wasm ```` / ```` ```wasm-base64 ````).
    Base64,
    /// Gzip-compressed `.wasm` bytes encoded as base64 (```` ```wasm+gzip ```` / ```` ```wasm-gzip ````).
    GzipBase64,
    /// Raw DEFLATE-compressed `.wasm` bytes encoded as base64 (```` ```wasm+deflate ````).
    DeflateBase64,
}

/// Source of the `.wasm` bytes referenced by a plugin note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasmPayloadSource {
    /// Embedded directly inside a fenced block in the Markdown note.
    Embedded {
        encoding: WasmBlockEncoding,
        bytes: Vec<u8>,
    },
    /// Companion `.wasm` file path resolved relative to the plugin note's special folder.
    CompanionFile(String),
    /// Neither an embedded block nor a `wasm::` link was found.
    Missing,
}

/// Parsed WASM plugin note from the special folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmPluginPage {
    pub path: String,
    pub title: String,
    pub id: String,
    pub description: String,
    pub permissions: Vec<String>,
    pub overrides: String,
    pub payload: WasmPayloadSource,
    /// SHA-256 hex digest of the decoded `.wasm` bytes + sorted permissions (empty if missing/invalid).
    pub hash: String,
    /// Human-readable warnings/problems found while reading the note.
    pub problems: Vec<String>,
}

impl WasmPluginPage {
    /// Returns the decoded embedded WASM bytes, if present.
    pub fn embedded_bytes(&self) -> Option<&[u8]> {
        match &self.payload {
            WasmPayloadSource::Embedded { bytes, .. } if !bytes.is_empty() => Some(bytes),
            _ => None,
        }
    }

    /// Returns the companion `.wasm` vault path, if linked.
    pub fn companion_path(&self) -> Option<&str> {
        match &self.payload {
            WasmPayloadSource::CompanionFile(p) => Some(p.as_str()),
            _ => None,
        }
    }
}

/// Computes the canonical SHA-256 approval hash for a WASM plugin's bytes and permissions.
pub fn wasm_plugin_hash(wasm_bytes: &[u8], permissions: &[String]) -> String {
    let mut perms: Vec<String> = permissions
        .iter()
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty())
        .collect();
    perms.sort();
    perms.dedup();

    let mut hasher = Sha256::new();
    hasher.update(b"brulion-wasm-plugin-v1\0");
    hasher.update((perms.len() as u64).to_le_bytes());
    for p in &perms {
        hasher.update((p.len() as u64).to_le_bytes());
        hasher.update(p.as_bytes());
        hasher.update([0u8]);
    }
    hasher.update((wasm_bytes.len() as u64).to_le_bytes());
    hasher.update(wasm_bytes);
    let digest = hasher.finalize();
    hex_lower(&digest)
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// Device-state key storing the approved SHA-256 hash for a WASM plugin note path.
pub fn wasm_approved_store_key(path: &str) -> String {
    format!("wasm_plugins/approved/{}", paths::normalize(path))
}

/// Extracts a property value (case-insensitive across Polish and English keys) from a note.
fn note_prop(note: &ParsedNote, keys: &[&str]) -> Option<String> {
    for map in [&note.properties, &note.frontmatter] {
        for (k, v) in map {
            if keys
                .iter()
                .any(|wanted| brulion_qt::eq_ignoring_case(k, wanted))
            {
                let text = v.to_qstring().trim().to_string();
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
    }
    None
}

fn block_encoding(lang: &str) -> Option<WasmBlockEncoding> {
    match lang.trim().to_ascii_lowercase().as_str() {
        "wasm" | "wasm-base64" | "wasm+base64" => Some(WasmBlockEncoding::Base64),
        "wasm+gzip" | "wasm-gzip" | "wasm.gz" => Some(WasmBlockEncoding::GzipBase64),
        "wasm+deflate" | "wasm-deflate" => Some(WasmBlockEncoding::DeflateBase64),
        _ => None,
    }
}

/// Finds the first embedded WASM fenced block in `content` (skipping frontmatter).
fn extract_wasm_fence(content: &str) -> Option<(WasmBlockEncoding, String)> {
    let body_start = find_frontmatter(content).map_or(0, |f| f.body_start);
    let body = &content[body_start..];
    let mut open_ch: Option<(char, usize, WasmBlockEncoding)> = None;
    let mut buf = String::new();

    for raw_line in body.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if let Some((ch, len, enc)) = open_ch {
            let trimmed = line.trim();
            if trimmed.len() >= len && trimmed.chars().all(|c| c == ch) {
                return Some((enc, buf));
            }
            buf.push_str(trimmed);
            continue;
        }
        let trimmed = line.trim_start();
        let Some(first) = trimmed.chars().next() else {
            continue;
        };
        if first != '`' && first != '~' {
            continue;
        }
        let run = trimmed.chars().take_while(|&c| c == first).count();
        if run < 3 {
            continue;
        }
        let info = trimmed[run..].trim();
        if first == '`' && info.contains('`') {
            continue;
        }
        let lang = info.split_whitespace().next().unwrap_or("");
        if let Some(enc) = block_encoding(lang) {
            open_ch = Some((first, run, enc));
            buf.clear();
        }
    }
    None
}

fn decode_wasm_block(encoding: WasmBlockEncoding, raw_b64: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = raw_b64.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return Err("empty wasm block".into());
    }
    let decoded = decode_base64(&cleaned, Base64Mode::Forgiving)
        .ok_or_else(|| "invalid base64 in wasm block".to_string())?;
    let bytes = match encoding {
        WasmBlockEncoding::Base64 => decoded,
        WasmBlockEncoding::GzipBase64 => {
            let mut dec = GzDecoder::new(decoded.as_slice());
            read_bounded(&mut dec, MAX_WASM_BYTES)
                .map_err(|e| format!("invalid gzip payload in wasm+gzip block: {e}"))?
        }
        WasmBlockEncoding::DeflateBase64 => {
            let mut dec = DeflateDecoder::new(decoded.as_slice());
            read_bounded(&mut dec, MAX_WASM_BYTES)
                .map_err(|e| format!("invalid deflate payload in wasm+deflate block: {e}"))?
        }
    };
    if bytes.len() > MAX_WASM_BYTES {
        return Err(format!(
            "WASM binary exceeds maximum size ({} bytes)",
            MAX_WASM_BYTES
        ));
    }
    if bytes.len() < 8 || &bytes[..4] != WASM_MAGIC {
        return Err(
            "decoded payload is not a valid WebAssembly binary (missing \\0asm header)".into(),
        );
    }
    Ok(bytes)
}

fn read_bounded<R: Read>(reader: &mut R, limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = reader.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if out.len() + n > limit {
            return Err(format!("decompressed payload exceeds {limit} bytes"));
        }
        out.extend_from_slice(&chunk[..n]);
    }
    Ok(out)
}

/// Checks if a note is a WASM plugin note: must live inside the special plugin folder
/// (`Plugins/` / `Wtyczki/` / `Erweiterungen/`) AND either carry a `wasm` fenced block,
/// a `wasm::` property, or a plugin tag (`#plugin` / `#wtyczka` / `#wasm`).
pub fn is_wasm_plugin_page(path: &str, note: &ParsedNote, content: &str) -> bool {
    if !is_wasm_plugin_folder(path) {
        return false;
    }
    if extract_wasm_fence(content).is_some() {
        return true;
    }
    if note_prop(note, &["wasm", "plik"]).is_some() {
        return true;
    }
    let tags = page_tags(note);
    PLUGIN_TAGS.iter().any(|t| tags.iter().any(|n| n == t))
}

/// Reads and parses a WASM plugin note from the special folder.
pub fn read_wasm_plugin_page(path: &str, note: &ParsedNote, content: &str) -> WasmPluginPage {
    let norm_path = paths::normalize(path);
    let title = paths::page_title(&norm_path).to_string();
    let id = extension_id(&title);
    let description = note_prop(note, &["description", "opis"]).unwrap_or_default();
    let overrides = note_prop(note, &["overrides", "zastępuje", "zastepuje"])
        .map(|s| extension_id(&s))
        .unwrap_or_default();

    let mut problems = Vec::new();
    let mut permissions = Vec::new();
    for map in [&note.properties, &note.frontmatter] {
        for (k, v) in map {
            if brulion_qt::eq_ignoring_case(k, "permissions")
                || brulion_qt::eq_ignoring_case(k, "uprawnienia")
            {
                let raw_words: Vec<String> = match v {
                    brulion_markdown::Value::StringList(list) => list.clone(),
                    brulion_markdown::Value::List(list) => list
                        .iter()
                        .map(brulion_markdown::Value::to_qstring)
                        .collect(),
                    other => other
                        .to_qstring()
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect(),
                };
                let mut bad = Vec::new();
                let parsed = permissions_from(&raw_words, Some(&mut bad));
                for p in parsed {
                    if !permissions.contains(&p) {
                        permissions.push(p);
                    }
                }
                for b in bad {
                    problems.push(format!("unknown permission: {b}"));
                }
            }
        }
    }

    let mut hash = String::new();
    let payload = if let Some((enc, raw)) = extract_wasm_fence(content) {
        match decode_wasm_block(enc, &raw) {
            Ok(bytes) => {
                hash = wasm_plugin_hash(&bytes, &permissions);
                WasmPayloadSource::Embedded {
                    encoding: enc,
                    bytes,
                }
            }
            Err(err) => {
                problems.push(err);
                WasmPayloadSource::Missing
            }
        }
    } else if let Some(raw_file) = note_prop(note, &["wasm", "plik"]) {
        let cleaned = raw_file
            .trim()
            .trim_start_matches("![[")
            .trim_start_matches("[[")
            .trim_end_matches("]]")
            .trim();
        let resolved = resolve_companion_path(&norm_path, cleaned);
        match resolved {
            Ok(p) => WasmPayloadSource::CompanionFile(p),
            Err(err) => {
                problems.push(err);
                WasmPayloadSource::Missing
            }
        }
    } else {
        problems.push("no ```wasm / ```wasm+gzip block or wasm:: property".into());
        WasmPayloadSource::Missing
    };

    WasmPluginPage {
        path: norm_path,
        title,
        id,
        description,
        permissions,
        overrides,
        payload,
        hash,
        problems,
    }
}

/// Resolves a companion `.wasm` path inside the note's special folder (blocking path traversal).
fn resolve_companion_path(note_path: &str, raw_target: &str) -> Result<String, String> {
    if raw_target.is_empty() {
        return Err("empty wasm file reference".into());
    }
    if raw_target.starts_with('/') || raw_target.contains("..") || raw_target.contains('\\') {
        return Err(format!(
            "wasm file path must stay inside the plugin folder: {raw_target}"
        ));
    }
    let dir = note_path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let candidate = if raw_target.contains('/') || dir.is_empty() {
        paths::normalize(raw_target)
    } else {
        paths::normalize(&format!("{dir}/{raw_target}"))
    };
    if !is_wasm_plugin_folder(&candidate) {
        return Err(format!(
            "companion wasm file must live inside the plugin folder: {candidate}"
        ));
    }
    if !candidate.to_ascii_lowercase().ends_with(".wasm") {
        return Err(format!("companion file must end with .wasm: {candidate}"));
    }
    Ok(candidate)
}

/// Options for generating a Markdown plugin note from a compiled `.wasm` binary.
#[derive(Debug, Clone)]
pub struct PackPluginOptions {
    pub title: String,
    pub description: String,
    pub permissions: Vec<String>,
    pub overrides: String,
    /// When `true`, gzip-compresses the `.wasm` bytes and emits a ```` ```wasm+gzip ```` block.
    pub gzip: bool,
    /// Optional companion `.wasm` filename; when set, emits `wasm: <file>` instead of an inline block.
    pub companion_file: Option<String>,
    /// UI language (`"pl"`, `"de"`, `"en"`) for localized note header text.
    pub ui_lang: String,
}

impl Default for PackPluginOptions {
    fn default() -> Self {
        Self {
            title: String::new(),
            description: String::new(),
            permissions: Vec::new(),
            overrides: String::new(),
            gzip: true,
            companion_file: None,
            ui_lang: "en".into(),
        }
    }
}

/// Generates a complete Markdown plugin note ready to save into `Plugins/` (`Wtyczki/`).
pub fn pack_wasm_plugin_note(
    wasm_bytes: &[u8],
    opts: &PackPluginOptions,
) -> Result<String, String> {
    if wasm_bytes.len() < 8 || &wasm_bytes[..4] != WASM_MAGIC {
        return Err("input is not a valid WebAssembly binary (missing \\0asm header)".into());
    }
    if wasm_bytes.len() > MAX_WASM_BYTES {
        return Err(format!(
            "WASM binary exceeds maximum size ({} bytes)",
            MAX_WASM_BYTES
        ));
    }

    let hash = wasm_plugin_hash(wasm_bytes, &opts.permissions);
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str("tags: [plugin, wasm]\n");
    if !opts.description.trim().is_empty() {
        out.push_str(&format!(
            "description: {}\n",
            yaml_quote(opts.description.trim())
        ));
    }
    if !opts.permissions.is_empty() {
        out.push_str(&format!("permissions: [{}]\n", opts.permissions.join(", ")));
    }
    if !opts.overrides.trim().is_empty() {
        out.push_str(&format!("overrides: {}\n", opts.overrides.trim()));
    }
    if let Some(file) = &opts.companion_file {
        out.push_str(&format!("wasm: {}\n", file.trim()));
    }
    out.push_str(&format!("sha256: {hash}\n"));
    out.push_str("---\n\n");

    let heading = if opts.title.trim().is_empty() {
        "WASM Plugin"
    } else {
        opts.title.trim()
    };
    out.push_str(&format!("# {heading}\n\n"));

    if !opts.description.trim().is_empty() {
        out.push_str(opts.description.trim());
        out.push_str("\n\n");
    }

    if let Some(file) = &opts.companion_file {
        let intro = match opts.ui_lang.as_str() {
            "pl" => format!(
                "Wtyczka WebAssembly załadowana z pliku `{file}` ({} B).",
                wasm_bytes.len()
            ),
            _ => format!(
                "WebAssembly plugin loaded from `{file}` ({} bytes).",
                wasm_bytes.len()
            ),
        };
        out.push_str(&intro);
        out.push('\n');
        return Ok(out);
    }

    let (fence, payload_bytes) = if opts.gzip {
        let mut enc = GzEncoder::new(Vec::new(), Compression::best());
        std::io::Write::write_all(&mut enc, wasm_bytes).map_err(|e| e.to_string())?;
        let gz = enc.finish().map_err(|e| e.to_string())?;
        ("wasm+gzip", gz)
    } else {
        ("wasm", wasm_bytes.to_vec())
    };

    let b64 = encode_base64(&payload_bytes);
    out.push_str(&format!("```{fence}\n"));
    for chunk in b64.as_bytes().chunks(76) {
        if let Ok(line) = std::str::from_utf8(chunk) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str("```\n");
    Ok(out)
}

fn yaml_quote(s: &str) -> String {
    if s.chars()
        .any(|c| matches!(c, ':' | '#' | '"' | '\'' | '\n' | '[' | ']' | '{' | '}'))
    {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        s.to_string()
    }
}
