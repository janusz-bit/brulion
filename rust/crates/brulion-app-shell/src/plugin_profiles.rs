//! 4-Layer Declarative Plugin Profiles, `switchedTools` 4-Scope Resolution, and Agent Presets
//! (Plugin Kernel Stage 4).
//!
//! Uses a small, strictly iterative (zero-recursion), `#![forbid(unsafe_code)]`, bounded
//! (`<= 64 KiB`) TOML-subset parser for `.brulion/profile.toml` and ```` ```brulion-plugins ```` /
//! `~~~brulion-plugins` fenced blocks in `Notebook settings.md` / `Ustawienia notatnika.md`.
//!
//! Security invariant: Layer 2 (notebook profile) is **DATA ONLY** — approval/trust/toolchain keys
//! (`approved`, `autoApprove`, `hash`, `sha256`, `trusted`, `permissions`, `bloodPath`,
//! `bloodToolchainPath`, `devDirs`, `devPluginDirs`) are explicitly rejected with warnings and
//! NEVER applied. Device-local SHA-256 approval in `ext-approvals.json` remains mandatory.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use brulion_wasm_plugins::{
    MAX_MIDDLEWARE_CHAIN, MAX_PRESET_ID_CHARS, MAX_PRESETS, MAX_PROFILE_BYTES,
    MiddlewareParticipant, is_valid_plugin_id, order_and_cap_middleware_chain,
};
use serde::{Deserialize, Serialize};

use crate::protocol::{
    AgentMode, AgentPresetDto, EffectivePluginEntryDto, EffectiveToolsetEntryDto,
    MiddlewareChainEntryDto, PluginManifestSeamDto, PluginManifestToolsetDto,
    PluginProfileLayerSummaryDto, RegisteredSeamDto, ResolvedPluginProfileDto,
};

/// Normalized forbidden keys that synced notebook profiles can NEVER set.
const FORBIDDEN_NOTEBOOK_KEYS: &[&str] = &[
    "approved",
    "autoapprove",
    "hash",
    "sha256",
    "trusted",
    "permissions",
    "bloodpath",
    "bloodtoolchainpath",
    "devdirs",
    "devplugindirs",
];

/// Device store key used by `AppShell` to persist device-local plugin profile overrides when no
/// external host store is attached (e.g. Browser WASM or unit tests).
pub const DEVICE_STORE_PLUGIN_PROFILE_KEY: &str = "plugin-profile/overrides";

fn normalize_policy_key(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !matches!(c, '_' | '-' | '.' | '/' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Returns `true` if `key` is a forbidden security/trust/toolchain key in a synced notebook
/// profile (`.brulion/profile.toml` or ```` ```brulion-plugins ````).
pub fn is_forbidden_notebook_profile_key(key: &str) -> bool {
    let norm = normalize_policy_key(key);
    FORBIDDEN_NOTEBOOK_KEYS.contains(&norm.as_str())
}

/// Validates a preset ID (`[a-z0-9][a-z0-9._-]{0,63}`, bounded by `MAX_PRESET_ID_CHARS`).
pub fn is_valid_preset_id(id: &str) -> bool {
    let trimmed = id.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= MAX_PRESET_ID_CHARS
        && is_valid_plugin_id(trimmed)
}

/// Validates a canonical `<plugin_id>:<toolset_id>` key.
pub fn parse_toolset_key(key: &str) -> Option<(&str, &str)> {
    let trimmed = key.trim();
    let (plugin_id, toolset_id) = trimmed.rsplit_once(':')?;
    if plugin_id.is_empty() || toolset_id.is_empty() {
        return None;
    }
    Some((plugin_id, toolset_id))
}

/// Extracts the text of the first ```` ```brulion-plugins ```` or `~~~brulion-plugins` fenced
/// block in a settings note (`""` if absent or unclosed), mirroring `brulion_uilayout::block_of`.
pub fn extract_plugins_block(note: &str) -> String {
    let normalized = note.replace('\r', "");
    let lines: Vec<&str> = normalized.split('\n').collect();
    for (i, raw_line) in lines.iter().enumerate() {
        let trimmed = raw_line.trim_start_matches([' ', '\t']);
        let fence = if let Some(rest) = trimmed.strip_prefix("```") {
            if rest.trim() == "brulion-plugins" {
                "```"
            } else {
                continue;
            }
        } else if let Some(rest) = trimmed.strip_prefix("~~~") {
            if rest.trim() == "brulion-plugins" {
                "~~~"
            } else {
                continue;
            }
        } else {
            continue;
        };
        let mut body = String::new();
        for next in &lines[i + 1..] {
            if next.trim() == fence {
                return body;
            }
            body.push_str(next);
            body.push('\n');
        }
        return String::new();
    }
    String::new()
}

/// Parsed notebook profile data (Layer 2: `.brulion/profile.toml` and/or ```` ```brulion-plugins ````).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookProfileData {
    #[serde(default)]
    pub plugins: BTreeMap<String, bool>,
    #[serde(default)]
    pub toolsets: BTreeMap<String, bool>,
    #[serde(default)]
    pub presets: BTreeMap<String, AgentPresetDto>,
}

/// Result of parsing a notebook profile source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedNotebookProfile {
    pub data: NotebookProfileData,
    pub warnings: Vec<String>,
    pub source_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TomlSection {
    Root,
    Plugins,
    Toolsets,
    Preset(String),
    PresetToolsets(String),
    Ignored,
}

/// Strips a `#` comment outside single or double quotes (strictly iterative).
fn strip_toml_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_double {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
        } else if in_single {
            if b == b'\'' {
                in_single = false;
            }
        } else {
            match b {
                b'"' => in_double = true,
                b'\'' => in_single = true,
                b'#' => return &line[..i],
                _ => {}
            }
        }
        i += 1;
    }
    line
}

/// Parses a single TOML key (bare, `"quoted"`, or `'literal'`) starting at byte index 0 of `input`,
/// returning `(key, rest_after_key)`.
fn parse_toml_key(input: &str) -> Result<(String, &str), String> {
    let s = input.trim_start();
    if let Some(rest) = s.strip_prefix('"') {
        let (val, after) = parse_basic_string_tail(rest)?;
        Ok((val, after))
    } else if let Some(rest) = s.strip_prefix('\'') {
        let Some(end) = rest.find('\'') else {
            return Err("unterminated single-quoted key".to_string());
        };
        Ok((rest[..end].to_string(), &rest[end + 1..]))
    } else {
        let mut end = 0usize;
        for (idx, ch) in s.char_indices() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | ':') {
                end = idx + ch.len_utf8();
            } else {
                break;
            }
        }
        if end == 0 {
            return Err("expected key".to_string());
        }
        Ok((s[..end].to_string(), &s[end..]))
    }
}

/// Parses the remainder of a `"`-delimited TOML basic string (after the opening quote).
fn parse_basic_string_tail(rest: &str) -> Result<(String, &str), String> {
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((idx, ch)) = chars.next() {
        match ch {
            '"' => return Ok((out, &rest[idx + 1..])),
            '\\' => {
                let Some((_, esc)) = chars.next() else {
                    return Err("unterminated escape in string".to_string());
                };
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => {
                        return Err(format!("unsupported escape sequence `\\{other}`"));
                    }
                }
            }
            c if c.is_control() && c != '\t' => {
                return Err("control character in string literal".to_string());
            }
            other => out.push(other),
        }
    }
    Err("unterminated double-quoted string".to_string())
}

fn parse_toml_string(input: &str) -> Result<String, String> {
    let s = input.trim();
    if let Some(rest) = s.strip_prefix('"') {
        let (val, after) = parse_basic_string_tail(rest)?;
        if !after.trim().is_empty() {
            return Err("trailing characters after string".to_string());
        }
        Ok(val)
    } else if let Some(rest) = s.strip_prefix('\'') {
        let Some(end) = rest.find('\'') else {
            return Err("unterminated literal string".to_string());
        };
        if !rest[end + 1..].trim().is_empty() {
            return Err("trailing characters after literal string".to_string());
        }
        Ok(rest[..end].to_string())
    } else {
        Err("expected quoted string".to_string())
    }
}

fn parse_toml_bool(input: &str) -> Result<bool, String> {
    match input.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!("expected boolean true/false, got `{other}`")),
    }
}

/// Parses a single-line TOML array of strings (`["a", "b"]`), strictly iterative.
fn parse_toml_string_array(input: &str) -> Result<Vec<String>, String> {
    let s = input.trim();
    let inner = s
        .strip_prefix('[')
        .and_then(|t| t.strip_suffix(']'))
        .ok_or_else(|| "expected `[...]` array".to_string())?
        .trim();
    let mut out = Vec::new();
    let mut rest = inner;
    while !rest.is_empty() {
        let (val, after) = if let Some(r) = rest.strip_prefix('"') {
            parse_basic_string_tail(r)?
        } else if let Some(r) = rest.strip_prefix('\'') {
            let Some(end) = r.find('\'') else {
                return Err("unterminated literal string in array".to_string());
            };
            (r[..end].to_string(), &r[end + 1..])
        } else {
            return Err("array elements must be quoted strings".to_string());
        };
        out.push(val);
        let after = after.trim_start();
        if after.is_empty() {
            break;
        }
        if let Some(next) = after.strip_prefix(',') {
            rest = next.trim_start();
        } else {
            return Err("expected `,` between array elements".to_string());
        }
    }
    Ok(out)
}

/// Parses a single-line TOML inline table of booleans (`{ "plugin:ts" = true, ... }`).
fn parse_toml_bool_inline_table(input: &str) -> Result<BTreeMap<String, bool>, String> {
    let s = input.trim();
    let inner = s
        .strip_prefix('{')
        .and_then(|t| t.strip_suffix('}'))
        .ok_or_else(|| "expected `{ ... }` inline table".to_string())?
        .trim();
    let mut out = BTreeMap::new();
    let mut rest = inner;
    while !rest.is_empty() {
        let (k, after_key) = parse_toml_key(rest)?;
        let after_eq = after_key
            .trim_start()
            .strip_prefix('=')
            .ok_or_else(|| format!("expected `=` after key `{k}` in inline table"))?
            .trim_start();
        let val_end = after_eq.find(',').unwrap_or(after_eq.len());
        let b = parse_toml_bool(&after_eq[..val_end])?;
        out.insert(k, b);
        if val_end == after_eq.len() {
            break;
        }
        rest = after_eq[val_end + 1..].trim_start();
    }
    Ok(out)
}

fn parse_section_header(
    raw_header: &str,
    line_no: usize,
    source: &str,
) -> Result<TomlSection, String> {
    let header = raw_header.trim();
    if header.is_empty() {
        return Err(format!("{source} line {line_no}: empty table header"));
    }
    if header == "plugins" {
        return Ok(TomlSection::Plugins);
    }
    if header == "toolsets" {
        return Ok(TomlSection::Toolsets);
    }
    if let Some(rest) = header.strip_prefix("presets.") {
        // Support `[presets.<id>]` and `[presets.<id>.toolsets]`.
        let (id, tail) = parse_toml_key(rest)
            .map_err(|e| format!("{source} line {line_no}: invalid preset header: {e}"))?;
        let id = id.trim().to_string();
        if !is_valid_preset_id(&id) {
            return Err(format!("{source} line {line_no}: invalid preset id `{id}`"));
        }
        let tail = tail.trim();
        if tail.is_empty() {
            return Ok(TomlSection::Preset(id));
        }
        if tail == ".toolsets" {
            return Ok(TomlSection::PresetToolsets(id));
        }
        return Err(format!(
            "{source} line {line_no}: unknown preset sub-table `presets.{id}{tail}`"
        ));
    }
    if is_forbidden_notebook_profile_key(header) {
        return Err(format!(
            "{source} line {line_no}: security-sensitive table `[{header}]` is forbidden in synced notebook profiles"
        ));
    }
    Err(format!(
        "{source} line {line_no}: unknown table `[{header}]`"
    ))
}

/// Parses a Layer 2 notebook plugin profile (`.brulion/profile.toml` or ```` ```brulion-plugins ````)
/// using a strictly iterative, bounded (`<= MAX_PROFILE_BYTES`) TOML-subset parser.
pub fn parse_notebook_profile_toml(raw: &str, source_label: &str) -> ParsedNotebookProfile {
    let mut out = ParsedNotebookProfile {
        data: NotebookProfileData::default(),
        warnings: Vec::new(),
        source_path: Some(source_label.to_string()),
    };

    if raw.len() > MAX_PROFILE_BYTES {
        out.warnings.push(format!(
            "{source_label}: profile exceeds {MAX_PROFILE_BYTES} bytes ({} bytes) and was ignored",
            raw.len()
        ));
        return out;
    }

    let mut section = TomlSection::Root;

    for (idx, raw_line) in raw.replace('\r', "").split('\n').enumerate() {
        let line_no = idx + 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }

        if let Some(inner) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if inner.starts_with('[') {
                out.warnings.push(format!(
                    "{source_label} line {line_no}: array-of-tables syntax is not supported"
                ));
                section = TomlSection::Ignored;
                continue;
            }
            match parse_section_header(inner, line_no, source_label) {
                Ok(sec) => {
                    if let TomlSection::Preset(ref pid) | TomlSection::PresetToolsets(ref pid) = sec
                        && !out.data.presets.contains_key(pid)
                    {
                        if out.data.presets.len() >= MAX_PRESETS {
                            out.warnings.push(format!(
                                "{source_label} line {line_no}: preset `{pid}` skipped (max {MAX_PRESETS} presets)"
                            ));
                            section = TomlSection::Ignored;
                            continue;
                        }
                        out.data.presets.insert(
                            pid.clone(),
                            AgentPresetDto {
                                id: pid.clone(),
                                label: pid.clone(),
                                source: "notebook".to_string(),
                                ..AgentPresetDto::default()
                            },
                        );
                    }
                    section = sec;
                }
                Err(warn) => {
                    out.warnings.push(warn);
                    section = TomlSection::Ignored;
                }
            }
            continue;
        }

        if matches!(section, TomlSection::Ignored) {
            continue;
        }

        let (key, after_key) = match parse_toml_key(line) {
            Ok(pair) => pair,
            Err(e) => {
                out.warnings
                    .push(format!("{source_label} line {line_no}: {e}"));
                continue;
            }
        };
        let Some(val_raw) = after_key.trim_start().strip_prefix('=') else {
            out.warnings.push(format!(
                "{source_label} line {line_no}: expected `=` after key `{key}`"
            ));
            continue;
        };
        let val_str = val_raw.trim();

        // Security guard: reject approval/hash/permission/toolchain keys in ANY section!
        if is_forbidden_notebook_profile_key(&key) {
            out.warnings.push(format!(
                "{source_label} line {line_no}: key `{key}` is forbidden in synced notebook profiles (device-local trust cannot be granted by notebook data)"
            ));
            continue;
        }

        match &section {
            TomlSection::Root => {
                out.warnings.push(format!(
                    "{source_label} line {line_no}: top-level key `{key}` ignored (use [plugins], [toolsets], or [presets.<id>])"
                ));
            }
            TomlSection::Plugins => match parse_toml_bool(val_str) {
                Ok(enabled) => {
                    out.data.plugins.insert(key, enabled);
                }
                Err(e) => out.warnings.push(format!(
                    "{source_label} line {line_no}: `[plugins]` `{key}`: {e}"
                )),
            },
            TomlSection::Toolsets => {
                if parse_toolset_key(&key).is_none() {
                    out.warnings.push(format!(
                        "{source_label} line {line_no}: invalid toolset key `{key}` (expected `<plugin_id>:<toolset_id>`)"
                    ));
                    continue;
                }
                match parse_toml_bool(val_str) {
                    Ok(enabled) => {
                        out.data.toolsets.insert(key, enabled);
                    }
                    Err(e) => out.warnings.push(format!(
                        "{source_label} line {line_no}: `[toolsets]` `{key}`: {e}"
                    )),
                }
            }
            TomlSection::Preset(pid) => {
                let Some(preset) = out.data.presets.get_mut(pid) else {
                    continue;
                };
                match key.as_str() {
                    "label" => match parse_toml_string(val_str) {
                        Ok(s) => preset.label = s,
                        Err(e) => out.warnings.push(format!(
                            "{source_label} line {line_no}: `[presets.{pid}]` label: {e}"
                        )),
                    },
                    "description" => match parse_toml_string(val_str) {
                        Ok(s) => preset.description = s,
                        Err(e) => out.warnings.push(format!(
                            "{source_label} line {line_no}: `[presets.{pid}]` description: {e}"
                        )),
                    },
                    "mode" => match parse_toml_string(val_str) {
                        Ok(s) => match s.trim().to_ascii_lowercase().as_str() {
                            "notes" => preset.mode = Some(AgentMode::Notes),
                            "plan" => preset.mode = Some(AgentMode::Plan),
                            "build" => preset.mode = Some(AgentMode::Build),
                            other => out.warnings.push(format!(
                                "{source_label} line {line_no}: `[presets.{pid}]` unknown mode `{other}`"
                            )),
                        },
                        Err(e) => out.warnings.push(format!(
                            "{source_label} line {line_no}: `[presets.{pid}]` mode: {e}"
                        )),
                    },
                    "model" => match parse_toml_string(val_str) {
                        Ok(s) => {
                            let t = s.trim();
                            preset.model = (!t.is_empty()).then(|| t.to_string());
                        }
                        Err(e) => out.warnings.push(format!(
                            "{source_label} line {line_no}: `[presets.{pid}]` model: {e}"
                        )),
                    },
                    "notesAccess" | "notes_access" => match parse_toml_bool(val_str) {
                        Ok(b) => preset.notes_access = Some(b),
                        Err(e) => out.warnings.push(format!(
                            "{source_label} line {line_no}: `[presets.{pid}]` notesAccess: {e}"
                        )),
                    },
                    "toolsets" => match parse_toml_bool_inline_table(val_str) {
                        Ok(map) => {
                            for (tk, tv) in map {
                                if parse_toolset_key(&tk).is_some() {
                                    preset.toolsets.insert(tk, tv);
                                } else {
                                    out.warnings.push(format!(
                                        "{source_label} line {line_no}: `[presets.{pid}]` invalid toolset key `{tk}`"
                                    ));
                                }
                            }
                        }
                        Err(e) => out.warnings.push(format!(
                            "{source_label} line {line_no}: `[presets.{pid}]` toolsets: {e}"
                        )),
                    },
                    "promptSections" | "prompt_sections" => match parse_toml_string_array(val_str) {
                        Ok(list) => preset.prompt_sections = list,
                        Err(e) => out.warnings.push(format!(
                            "{source_label} line {line_no}: `[presets.{pid}]` promptSections: {e}"
                        )),
                    },
                    "middleware" => match parse_toml_string_array(val_str) {
                        Ok(list) => preset.middleware = list,
                        Err(e) => out.warnings.push(format!(
                            "{source_label} line {line_no}: `[presets.{pid}]` middleware: {e}"
                        )),
                    },
                    other => out.warnings.push(format!(
                        "{source_label} line {line_no}: `[presets.{pid}]` unknown key `{other}`"
                    )),
                }
            }
            TomlSection::PresetToolsets(pid) => {
                if parse_toolset_key(&key).is_none() {
                    out.warnings.push(format!(
                        "{source_label} line {line_no}: invalid toolset key `{key}` in `[presets.{pid}.toolsets]`"
                    ));
                    continue;
                }
                match parse_toml_bool(val_str) {
                    Ok(enabled) => {
                        if let Some(preset) = out.data.presets.get_mut(pid) {
                            preset.toolsets.insert(key, enabled);
                        }
                    }
                    Err(e) => out.warnings.push(format!(
                        "{source_label} line {line_no}: `[presets.{pid}.toolsets]` `{key}`: {e}"
                    )),
                }
            }
            TomlSection::Ignored => {}
        }
    }

    out
}

fn escape_toml_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Deterministically serializes [`NotebookProfileData`] to clean TOML suitable for
/// `.brulion/profile.toml`.
pub fn serialize_notebook_profile_toml(data: &NotebookProfileData) -> String {
    let mut out = String::new();
    out.push_str("# Brulion notebook plugin profile (data only — never grants code approvals)\n");
    if !data.plugins.is_empty() {
        out.push_str("\n[plugins]\n");
        for (k, v) in &data.plugins {
            out.push_str(&format!("{} = {v}\n", escape_toml_str(k)));
        }
    }
    if !data.toolsets.is_empty() {
        out.push_str("\n[toolsets]\n");
        for (k, v) in &data.toolsets {
            out.push_str(&format!("{} = {v}\n", escape_toml_str(k)));
        }
    }
    for (id, preset) in &data.presets {
        out.push_str(&format!("\n[presets.{id}]\n"));
        if !preset.label.is_empty() {
            out.push_str(&format!("label = {}\n", escape_toml_str(&preset.label)));
        }
        if !preset.description.is_empty() {
            out.push_str(&format!(
                "description = {}\n",
                escape_toml_str(&preset.description)
            ));
        }
        if let Some(mode) = preset.mode {
            let mode_str = match mode {
                AgentMode::Notes => "notes",
                AgentMode::Plan => "plan",
                AgentMode::Build => "build",
            };
            out.push_str(&format!("mode = {}\n", escape_toml_str(mode_str)));
        }
        if let Some(model) = preset.model.as_deref().filter(|s| !s.trim().is_empty()) {
            out.push_str(&format!("model = {}\n", escape_toml_str(model)));
        }
        if let Some(na) = preset.notes_access {
            out.push_str(&format!("notesAccess = {na}\n"));
        }
        if !preset.toolsets.is_empty() {
            let pairs: Vec<String> = preset
                .toolsets
                .iter()
                .map(|(tk, tv)| format!("{} = {tv}", escape_toml_str(tk)))
                .collect();
            out.push_str(&format!("toolsets = {{ {} }}\n", pairs.join(", ")));
        }
        if !preset.prompt_sections.is_empty() {
            let items: Vec<String> = preset
                .prompt_sections
                .iter()
                .map(|s| escape_toml_str(s))
                .collect();
            out.push_str(&format!("promptSections = [{}]\n", items.join(", ")));
        }
        if !preset.middleware.is_empty() {
            let items: Vec<String> = preset
                .middleware
                .iter()
                .map(|s| escape_toml_str(s))
                .collect();
            out.push_str(&format!("middleware = [{}]\n", items.join(", ")));
        }
    }
    out
}

/// Overlays a settings note's ```` ```brulion-plugins ```` block onto `.brulion/profile.toml`
/// (Layer 2 merge: file first, note block overrides per key/preset).
pub fn merge_notebook_profiles(
    file_profile: Option<ParsedNotebookProfile>,
    note_profile: Option<ParsedNotebookProfile>,
) -> ParsedNotebookProfile {
    let mut merged = ParsedNotebookProfile::default();
    if let Some(fp) = file_profile {
        merged.source_path = fp.source_path;
        merged.data = fp.data;
        merged.warnings.extend(fp.warnings);
    }
    if let Some(np) = note_profile {
        if merged.source_path.is_none() {
            merged.source_path = np.source_path;
        }
        for (k, v) in np.data.plugins {
            merged.data.plugins.insert(k, v);
        }
        for (k, v) in np.data.toolsets {
            merged.data.toolsets.insert(k, v);
        }
        for (k, v) in np.data.presets {
            merged.data.presets.insert(k, v);
        }
        merged.warnings.extend(np.warnings);
    }
    merged
}

/// Built-in Layer 1 agent presets (`notes-writer`, `researcher`, `gym-coach`, `code-focused`).
pub fn builtin_presets() -> Vec<AgentPresetDto> {
    vec![
        AgentPresetDto {
            id: "notes-writer".to_string(),
            label: "Notes writer".to_string(),
            description: "Writing and organizing personal Markdown notes and journals.".to_string(),
            mode: Some(AgentMode::Notes),
            model: None,
            notes_access: Some(true),
            toolsets: BTreeMap::new(),
            prompt_sections: Vec::new(),
            middleware: Vec::new(),
            source: "builtin".to_string(),
        },
        AgentPresetDto {
            id: "researcher".to_string(),
            label: "Researcher".to_string(),
            description: "Cross-referencing notes, flashcards, and structured knowledge."
                .to_string(),
            mode: Some(AgentMode::Plan),
            model: None,
            notes_access: Some(true),
            toolsets: BTreeMap::new(),
            prompt_sections: Vec::new(),
            middleware: Vec::new(),
            source: "builtin".to_string(),
        },
        AgentPresetDto {
            id: "gym-coach".to_string(),
            label: "Gym & habits coach".to_string(),
            description: "Workout planning, progression tracking, and daily habit reviews."
                .to_string(),
            mode: Some(AgentMode::Notes),
            model: None,
            notes_access: Some(true),
            toolsets: BTreeMap::new(),
            prompt_sections: Vec::new(),
            middleware: Vec::new(),
            source: "builtin".to_string(),
        },
        AgentPresetDto {
            id: "code-focused".to_string(),
            label: "Code focused".to_string(),
            description: "Code Mode sessions isolated from personal notes by default.".to_string(),
            mode: Some(AgentMode::Build),
            model: None,
            notes_access: Some(false),
            toolsets: BTreeMap::new(),
            prompt_sections: Vec::new(),
            middleware: Vec::new(),
            source: "builtin".to_string(),
        },
    ]
}

/// Device-local Layer 3 overrides (never synced in vault files; stored in `shell-state.json` /
/// device store).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicePluginProfileState {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub toolsets: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_toolsets: BTreeMap<String, BTreeMap<String, bool>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<AgentPresetDto>,
}

impl DevicePluginProfileState {
    pub fn normalize(&mut self) {
        self.plugins.retain(|k, _| !k.trim().is_empty());
        self.toolsets.retain(|k, _| parse_toolset_key(k).is_some());
        for map in self.project_toolsets.values_mut() {
            map.retain(|k, _| parse_toolset_key(k).is_some());
        }
        self.project_toolsets
            .retain(|proj, map| !proj.trim().is_empty() && !map.is_empty());
        let mut deduped = Vec::new();
        for mut preset in self.presets.drain(..) {
            preset.id = preset.id.trim().to_string();
            if !is_valid_preset_id(&preset.id) {
                continue;
            }
            preset.source = "device".to_string();
            if !deduped.iter().any(|p: &AgentPresetDto| p.id == preset.id) {
                deduped.push(preset);
            }
            if deduped.len() >= MAX_PRESETS {
                break;
            }
        }
        self.presets = deduped;
    }
}

/// Ephemeral Layer 4 session overrides (CLI `--preset`/`--toolset`, `app load --wasm`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionPluginProfileState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub toolsets: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<AgentPresetDto>,
}

/// Discovered plugin metadata fed into [`resolve_plugin_profile`].
#[derive(Debug, Clone, Default)]
pub struct DiscoveredPluginRecord {
    pub id: String,
    pub name: String,
    pub built_in: bool,
    pub approved: bool,
    pub ephemeral: bool,
    pub default_enabled: bool,
    pub generation: u64,
    pub toolsets: Vec<PluginManifestToolsetDto>,
    pub seams: Vec<PluginManifestSeamDto>,
    pub middleware: Vec<String>,
    pub middleware_priority: i32,
}

/// Scope context for resolving effective toolsets, presets, seams, and middleware.
#[derive(Debug, Clone, Default)]
pub struct ProfileResolveContext {
    pub project_id: Option<String>,
    pub thread_preset_id: Option<String>,
    pub explicit_preset_id: Option<String>,
    pub thread_switched_tools: BTreeMap<String, bool>,
    pub notes_access: bool,
    pub read_only: bool,
    pub restricted_mode: bool,
}

/// Deterministically resolves all 4 layers (`builtin` -> `notebook` -> `device` -> `session`)
/// and the 4-scope `switchedTools` cascade (`global -> notebook -> preset -> project -> thread`)
/// with strict security/device vetoes and "explicit disable wins".
pub fn resolve_plugin_profile(
    discovered: &[DiscoveredPluginRecord],
    notebook: &ParsedNotebookProfile,
    device: &DevicePluginProfileState,
    extension_enabled: &BTreeMap<String, bool>,
    session: &SessionPluginProfileState,
    ctx: &ProfileResolveContext,
) -> ResolvedPluginProfileDto {
    let mut warnings = notebook.warnings.clone();

    // Merge device plugin switches (explicit `device.plugins` + existing `extension_enabled` toggles).
    let mut device_plugins = extension_enabled.clone();
    for (k, v) in &device.plugins {
        device_plugins.insert(k.clone(), *v);
    }

    // ---- 1. Resolve Presets across 4 layers -----------------------------------------------------
    let mut presets_map: BTreeMap<String, AgentPresetDto> = BTreeMap::new();
    let mut builtin_preset_ids = Vec::new();
    for p in builtin_presets() {
        builtin_preset_ids.push(p.id.clone());
        presets_map.insert(p.id.clone(), p);
    }
    let mut notebook_preset_ids = Vec::new();
    for (id, p) in &notebook.data.presets {
        notebook_preset_ids.push(id.clone());
        let mut entry = p.clone();
        entry.source = "notebook".to_string();
        presets_map.insert(id.clone(), entry);
    }
    let mut device_preset_ids = Vec::new();
    for p in &device.presets {
        device_preset_ids.push(p.id.clone());
        let mut entry = p.clone();
        entry.source = "device".to_string();
        presets_map.insert(p.id.clone(), entry);
    }
    let mut session_preset_ids = Vec::new();
    for p in &session.presets {
        session_preset_ids.push(p.id.clone());
        let mut entry = p.clone();
        entry.source = "session".to_string();
        presets_map.insert(p.id.clone(), entry);
    }

    let active_preset_id = ctx
        .explicit_preset_id
        .as_deref()
        .or(session.preset_id.as_deref())
        .or(ctx.thread_preset_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let active_preset = active_preset_id
        .as_deref()
        .and_then(|id| presets_map.get(id));
    if let Some(pid) = active_preset_id.as_deref()
        && active_preset.is_none()
    {
        warnings.push(format!(
            "active preset `{pid}` not found in any profile layer"
        ));
    }

    // ---- 2. Resolve Plugins across 4 layers -----------------------------------------------------
    let mut builtin_plugins_map = BTreeMap::new();
    let mut builtin_toolsets_map = BTreeMap::new();
    let mut effective_plugins = Vec::with_capacity(discovered.len());
    let mut plugin_enabled_map: BTreeMap<String, (bool, Option<String>)> = BTreeMap::new();

    for rec in discovered {
        if rec.built_in {
            builtin_plugins_map.insert(rec.id.clone(), rec.default_enabled);
        }
        for ts in &rec.toolsets {
            builtin_toolsets_map.insert(format!("{}:{}", rec.id, ts.id), ts.default_enabled);
        }

        // Hard security / device vetoes first
        let (enabled, source, locked_reason) = if ctx.restricted_mode && !rec.built_in {
            (false, "veto", Some("restricted_mode".to_string()))
        } else if !rec.built_in && !rec.ephemeral && !rec.approved {
            (false, "veto", Some("unapproved".to_string()))
        } else if device_plugins.get(&rec.id) == Some(&false) {
            (false, "device", Some("device_disabled".to_string()))
        } else {
            let mut en = rec.default_enabled;
            let mut src = "builtin";
            if let Some(&nb_en) = notebook.data.plugins.get(&rec.id) {
                en = nb_en;
                src = "notebook";
            }
            if let Some(&dev_en) = device_plugins.get(&rec.id) {
                en = dev_en;
                src = "device";
            }
            if let Some(&ses_en) = session.plugins.get(&rec.id) {
                en = ses_en;
                src = "session";
            }
            (en, src, None)
        };

        plugin_enabled_map.insert(rec.id.clone(), (enabled, locked_reason.clone()));
        effective_plugins.push(EffectivePluginEntryDto {
            id: rec.id.clone(),
            name: rec.name.clone(),
            enabled,
            built_in: rec.built_in,
            approved: rec.built_in || rec.ephemeral || rec.approved,
            source: source.to_string(),
            locked_reason,
        });
    }

    // ---- 3. Resolve `switchedTools` across 4 scopes ---------------------------------------------
    let project_overrides = ctx
        .project_id
        .as_deref()
        .and_then(|pid| device.project_toolsets.get(pid));

    let mut effective_toolsets = Vec::new();
    for rec in discovered {
        let (plugin_enabled, plugin_lock) = plugin_enabled_map
            .get(&rec.id)
            .cloned()
            .unwrap_or((false, Some("plugin_disabled".to_string())));

        for ts in &rec.toolsets {
            let key = format!("{}:{}", rec.id, ts.id);
            let label = if ts.label.trim().is_empty() {
                ts.id.clone()
            } else {
                ts.label.clone()
            };

            let exposed_tools = if ctx.read_only {
                ts.tools
                    .iter()
                    .filter(|t| !t.mutates)
                    .cloned()
                    .collect::<Vec<_>>()
            } else {
                ts.tools.clone()
            };
            let all_mutating_blocked =
                ctx.read_only && !ts.tools.is_empty() && exposed_tools.is_empty();

            // Precedence rule 1: hard security / device vetoes cannot be bypassed.
            let (enabled, source, locked_reason) = if !plugin_enabled {
                (
                    false,
                    "veto",
                    Some(
                        plugin_lock
                            .clone()
                            .unwrap_or_else(|| "plugin_disabled".to_string()),
                    ),
                )
            } else if !ctx.notes_access {
                (false, "veto", Some("notes_access_disabled".to_string()))
            } else if all_mutating_blocked {
                (false, "veto", Some("read_only".to_string()))
            } else if device.toolsets.get(&key) == Some(&false) {
                (false, "device", Some("device_disabled".to_string()))
            } else {
                // Precedence rule 2: scoped cascade (`global -> notebook -> preset -> project -> thread -> session`)
                // with explicit disable winning over inherited enable.
                let mut en = ts.default_enabled;
                let mut src = "builtin";

                if device.toolsets.get(&key) == Some(&true) {
                    en = true;
                    src = "device";
                }

                let notebook_explicit = notebook.data.toolsets.get(&key).copied();
                if let Some(nb_val) = notebook_explicit {
                    en = nb_val;
                    src = "notebook";
                }

                if let Some(preset) = active_preset
                    && let Some(&pr_val) = preset.toolsets.get(&key)
                {
                    if !pr_val {
                        en = false;
                        src = "preset";
                    } else if notebook_explicit != Some(false) {
                        // Explicit notebook disable beats preset enable.
                        en = true;
                        src = "preset";
                    }
                }

                if let Some(proj_map) = project_overrides
                    && let Some(&proj_val) = proj_map.get(&key)
                {
                    en = proj_val;
                    src = "project";
                }

                if let Some(&thr_val) = ctx.thread_switched_tools.get(&key) {
                    en = thr_val;
                    src = "thread";
                }

                if let Some(&ses_val) = session.toolsets.get(&key) {
                    en = ses_val;
                    src = "session";
                }

                (en, src, None)
            };

            effective_toolsets.push(EffectiveToolsetEntryDto {
                key,
                plugin_id: rec.id.clone(),
                toolset_id: ts.id.clone(),
                label,
                enabled,
                source: source.to_string(),
                locked_reason,
                tools: exposed_tools,
            });
        }
    }

    // ---- 4. Collect Registered Seams & Bounded Middleware Chains --------------------------------
    let mut seams = Vec::new();
    let mut stage_participants: BTreeMap<String, Vec<(MiddlewareParticipant, String)>> =
        BTreeMap::new();

    for rec in discovered {
        let plugin_enabled = plugin_enabled_map
            .get(&rec.id)
            .map(|(en, _)| *en)
            .unwrap_or(false);
        for s in &rec.seams {
            seams.push(RegisteredSeamDto {
                plugin_id: rec.id.clone(),
                plugin_name: rec.name.clone(),
                generation: rec.generation,
                seam: s.seam.clone(),
                key: s.key.clone(),
                label: if s.label.trim().is_empty() {
                    s.key.clone()
                } else {
                    s.label.clone()
                },
                enabled: plugin_enabled,
            });
        }
        if plugin_enabled {
            for stage in &rec.middleware {
                stage_participants.entry(stage.clone()).or_default().push((
                    MiddlewareParticipant {
                        plugin_id: rec.id.clone(),
                        generation: rec.generation,
                        priority: rec.middleware_priority,
                    },
                    rec.name.clone(),
                ));
            }
        }
    }

    let mut middleware = Vec::new();
    for (stage, entries) in stage_participants {
        let name_by_id: BTreeMap<String, String> = entries
            .iter()
            .map(|(p, n)| (p.plugin_id.clone(), n.clone()))
            .collect();
        let mut sorted: Vec<MiddlewareParticipant> = entries.into_iter().map(|(p, _)| p).collect();
        sorted.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| a.plugin_id.cmp(&b.plugin_id))
        });
        let (active_chain, cap_warnings) = order_and_cap_middleware_chain(&stage, sorted.clone());
        warnings.extend(cap_warnings);

        let active_count = active_chain.len().min(MAX_MIDDLEWARE_CHAIN);
        for (idx, p) in sorted.into_iter().enumerate() {
            let capped = idx >= active_count;
            let plugin_name = name_by_id
                .get(&p.plugin_id)
                .cloned()
                .unwrap_or_else(|| p.plugin_id.clone());
            middleware.push(MiddlewareChainEntryDto {
                stage: stage.clone(),
                plugin_id: p.plugin_id,
                plugin_name,
                generation: p.generation,
                priority: p.priority,
                active: !capped,
                capped,
            });
        }
    }

    // ---- 5. Build 4 Layer Summaries -------------------------------------------------------------
    let mut session_toolsets_summary = session.toolsets.clone();
    for (k, v) in &ctx.thread_switched_tools {
        session_toolsets_summary.entry(k.clone()).or_insert(*v);
    }

    let layers = vec![
        PluginProfileLayerSummaryDto {
            layer: "builtin".to_string(),
            label: "Built-in defaults".to_string(),
            source_path: None,
            plugin_overrides: builtin_plugins_map,
            toolset_overrides: builtin_toolsets_map,
            preset_ids: builtin_preset_ids,
            warnings: Vec::new(),
        },
        PluginProfileLayerSummaryDto {
            layer: "notebook".to_string(),
            label: "Notebook profile".to_string(),
            source_path: notebook.source_path.clone(),
            plugin_overrides: notebook.data.plugins.clone(),
            toolset_overrides: notebook.data.toolsets.clone(),
            preset_ids: notebook_preset_ids,
            warnings: notebook.warnings.clone(),
        },
        PluginProfileLayerSummaryDto {
            layer: "device".to_string(),
            label: "Device overrides".to_string(),
            source_path: None,
            plugin_overrides: device_plugins,
            toolset_overrides: device.toolsets.clone(),
            preset_ids: device_preset_ids,
            warnings: Vec::new(),
        },
        PluginProfileLayerSummaryDto {
            layer: "session".to_string(),
            label: "Session & thread overrides".to_string(),
            source_path: None,
            plugin_overrides: session.plugins.clone(),
            toolset_overrides: session_toolsets_summary,
            preset_ids: session_preset_ids,
            warnings: Vec::new(),
        },
    ];

    ResolvedPluginProfileDto {
        layers,
        effective_plugins,
        effective_toolsets,
        presets: presets_map.into_values().collect(),
        seams,
        middleware,
        active_preset_id,
        warnings,
    }
}
