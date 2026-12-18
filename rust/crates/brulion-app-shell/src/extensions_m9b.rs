//! Milestone 9B pure-Rust User Macros & Plugin/Extension UX runtime shared across Desktop,
//! Android, and WebAssembly (`src-wasm`).
//!
//! Zero `unsafe`, zero `std::fs`, zero native C dependencies — every file access goes through
//! `brulion_vault::VaultFs`.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;

use brulion_dates::iso_date;
use brulion_extensions::builtin::{builtin_extension, builtin_extensions};
use brulion_index::VaultIndex;
use brulion_markdown::macro_arguments;
use brulion_util::paths;
use brulion_vault::{Vault, VaultFs};
use brulion_wasm_plugins::{WasmPayloadSource, is_wasm_plugin_page, read_wasm_plugin_page};
use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue, json};

use crate::ext_registry::builtin_extension_title;
use crate::protocol::{
    ExtensionActivateContributionParams, ExtensionActivateContributionResult,
    ExtensionAnswerQuestionParams, ExtensionAnswerQuestionResult, ExtensionApprovalReviewParams,
    ExtensionApprovalReviewResult, ExtensionApproveVersionParams, ExtensionApproveVersionResult,
    ExtensionContributionDto, ExtensionContributionsParams, ExtensionContributionsResult,
    ExtensionDiffLineDto, ExtensionQuestionDto, ExtensionQuestionFieldDto,
    ExtensionSandboxEvalConsoleParams, ExtensionSandboxEvalConsoleResult,
    ExtensionSandboxRenderViewParams, ExtensionSandboxRenderViewResult, ExtensionSetSettingParams,
    ExtensionSettingChoiceDto, ExtensionSettingRowDto, ExtensionSettingsParams,
    ExtensionSettingsResult, MacrosDeleteParams, MacrosDeleteResult, MacrosExpandParams,
    MacrosExpandResult, MacrosListResult, MacrosSaveParams, MacrosSaveResult, RpcError, UiLanguage,
    UserMacroEntry,
};

const MACROS_FILE_PATH: &str = ".brulion/macros.json";
const EXT_APPROVALS_PATH: &str = ".brulion/ext-approvals.json";
const EXT_SETTINGS_PATH: &str = ".brulion/ext-settings.json";
const EXTENSIONS_OVERRIDE_DIR: &str = ".brulion/extensions";

// ---- VaultFs JSON helpers ----------------------------------------------------------------------

fn read_vault_json<T: for<'de> Deserialize<'de>>(
    fs: &dyn VaultFs,
    vault_root: &str,
    rel: &str,
) -> Option<T> {
    let full = format!("{}/{}", vault_root.trim_end_matches('/'), rel);
    let bytes = fs.read(&full, 2 * 1024 * 1024).ok().flatten()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_vault_json<T: Serialize>(
    fs: &dyn VaultFs,
    vault_root: &str,
    rel: &str,
    val: &T,
) -> Result<(), RpcError> {
    let root = vault_root.trim_end_matches('/');
    let full = format!("{root}/{rel}");
    if let Some((parent, _)) = full.rsplit_once('/') {
        let _ = fs.create_dir_all(parent);
    }
    let bytes = serde_json::to_vec_pretty(val)
        .map_err(|e| RpcError::new("serialize_error", e.to_string()))?;
    let mut writer = fs
        .create_truncate(&full)
        .map_err(|e| RpcError::new("io_error", format!("Cannot write {rel}: {e}")))?;
    writer
        .write_all(&bytes)
        .map_err(|e| RpcError::new("io_error", format!("Cannot write {rel}: {e}")))?;
    Ok(())
}

/// Cryptographic SHA-256 hex digest for approval version tracking (pure Rust, WASM-safe).
pub fn source_fingerprint(source: &str) -> String {
    approval_fingerprint_bytes(source, None)
}

/// Computes the cryptographic SHA-256 approval digest for an extension source plus an optional
/// companion `.wasm` binary.
/// When `companion_wasm` is `None`, the digest is identical to [`source_fingerprint`].
/// When a WASM plugin note references a companion `.wasm` file (`wasm:: foo.wasm`), hashing both
/// prevents swapping the binary after approval without re-review.
pub fn approval_fingerprint_bytes(source: &str, companion_wasm: Option<&[u8]>) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    let mut hasher = Sha256::new();
    hasher.update(source.as_bytes());
    if let Some(wasm_bytes) = companion_wasm {
        hasher.update(b"\0brulion-companion-wasm\0");
        hasher.update(wasm_bytes);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// Reads companion `.wasm` bytes referenced by a WASM plugin note, if any.
pub(crate) fn resolve_companion_wasm_bytes(
    fs: &dyn VaultFs,
    vault_root: &str,
    rel_path: &str,
    text: &str,
    index: Option<&VaultIndex>,
) -> Option<Vec<u8>> {
    if !rel_path.to_ascii_lowercase().ends_with(".md") {
        return None;
    }
    let parsed_owned;
    let note = if let Some(existing) = index.and_then(|idx| idx.note(rel_path)) {
        existing
    } else {
        parsed_owned = brulion_markdown::parse_note(
            rel_path,
            text,
            &brulion_markdown::VaultConfig::default(),
            &jiff::tz::TimeZone::UTC,
        );
        &parsed_owned
    };
    if !is_wasm_plugin_page(rel_path, note, text) {
        return None;
    }
    let wp = read_wasm_plugin_page(rel_path, note, text);
    match wp.payload {
        WasmPayloadSource::CompanionFile(companion) => {
            let full = format!("{}/{}", vault_root.trim_end_matches('/'), companion);
            fs.read(&full, 16 * 1024 * 1024).ok().flatten()
        }
        _ => None,
    }
}

/// Records an explicit approval snapshot on this device (used after local `extensions.saveSource`),
/// hashing both the source text and any referenced companion `.wasm` binary identically to
/// [`is_extension_approved`].
pub(crate) fn record_device_approval(
    fs: &dyn VaultFs,
    vault_root: &str,
    rel_path: &str,
    id: &str,
    source: &str,
    index: Option<&VaultIndex>,
    now_ms: i64,
) -> Result<(), RpcError> {
    let companion_bytes = resolve_companion_wasm_bytes(fs, vault_root, rel_path, source, index);
    let digest = approval_fingerprint_bytes(source, companion_bytes.as_deref());
    let mut file = read_vault_json::<PersistedApprovalsFile>(fs, vault_root, EXT_APPROVALS_PATH)
        .unwrap_or_default();
    let snap = ApprovedSnapshot {
        hash: digest,
        source: source.to_owned(),
        permissions: parse_declared_permissions(source),
        approved_at_ms: now_ms,
    };
    file.approvals.insert(rel_path.to_owned(), snap.clone());
    file.approvals.insert(id.to_owned(), snap);
    write_vault_json(fs, vault_root, EXT_APPROVALS_PATH, &file)
}

fn normalize_macro_slug(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() || lower == '_' {
            out.push(lower);
            prev_dash = false;
        } else if (lower.is_whitespace() || lower == '-' || lower == '/')
            && !prev_dash
            && !out.is_empty()
        {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

// ---- 1. User Macros (`macros.*`) ---------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedMacrosFile {
    #[serde(default)]
    macros: Vec<UserMacroEntry>,
}

fn builtin_user_macros(lang: UiLanguage) -> Vec<UserMacroEntry> {
    match lang {
        UiLanguage::Pl => vec![
            UserMacroEntry {
                id: "builtin-today".into(),
                name: "Dzisiejsza data".into(),
                trigger: "today".into(),
                body: "{{date}}".into(),
                description: "Wstawia bieżącą datę ISO (RRRR-MM-DD)".into(),
                built_in: true,
                updated_at_ms: 0,
            },
            UserMacroEntry {
                id: "builtin-now".into(),
                name: "Data i godzina".into(),
                trigger: "now".into(),
                body: "{{date}} {{time}}".into(),
                description: "Wstawia bieżący znacznik czasu".into(),
                built_in: true,
                updated_at_ms: 0,
            },
            UserMacroEntry {
                id: "builtin-meeting".into(),
                name: "Notatka ze spotkania".into(),
                trigger: "meeting".into(),
                body: "## Spotkanie: {{args}} ({{date}})\n- Uczestnicy: \n- Ustalenia:\n  - \n- [ ] Kolejne kroki".into(),
                description: "Szybki szablon sekcji spotkania z argumentem tematu".into(),
                built_in: true,
                updated_at_ms: 0,
            },
            UserMacroEntry {
                id: "builtin-review".into(),
                name: "Podsumowanie dnia".into(),
                trigger: "daily-review".into(),
                body: "### Podsumowanie {{date}}\n- Najważniejsze osiągnięcie: {{arg1}}\n- Czego się nauczyłem: \n- Priorytet na jutro: ".into(),
                description: "Krótka refleksja dzienna do dziennika".into(),
                built_in: true,
                updated_at_ms: 0,
            },
        ],
        UiLanguage::De => vec![
            UserMacroEntry {
                id: "builtin-today".into(),
                name: "Heutiges Datum".into(),
                trigger: "today".into(),
                body: "{{date}}".into(),
                description: "Fügt das aktuelle ISO-Datum (JJJJ-MM-TT) ein".into(),
                built_in: true,
                updated_at_ms: 0,
            },
            UserMacroEntry {
                id: "builtin-now".into(),
                name: "Datum & Uhrzeit".into(),
                trigger: "now".into(),
                body: "{{date}} {{time}}".into(),
                description: "Fügt den aktuellen Zeitstempel ein".into(),
                built_in: true,
                updated_at_ms: 0,
            },
            UserMacroEntry {
                id: "builtin-meeting".into(),
                name: "Besprechungsnotiz".into(),
                trigger: "meeting".into(),
                body: "## Besprechung: {{args}} ({{date}})\n- Teilnehmer: \n- Ergebnisse:\n  - \n- [ ] Nächste Schritte".into(),
                description: "Schnelle Vorlage für Besprechungen mit Thema".into(),
                built_in: true,
                updated_at_ms: 0,
            },
            UserMacroEntry {
                id: "builtin-review".into(),
                name: "Tagesrückblick".into(),
                trigger: "daily-review".into(),
                body: "### Rückblick {{date}}\n- Wichtigster Erfolg: {{arg1}}\n- Gelernt: \n- Fokus morgen: ".into(),
                description: "Kurzer Tagesrückblick für das Journal".into(),
                built_in: true,
                updated_at_ms: 0,
            },
        ],
        UiLanguage::En => vec![
            UserMacroEntry {
                id: "builtin-today".into(),
                name: "Today's date".into(),
                trigger: "today".into(),
                body: "{{date}}".into(),
                description: "Inserts the current ISO date (YYYY-MM-DD)".into(),
                built_in: true,
                updated_at_ms: 0,
            },
            UserMacroEntry {
                id: "builtin-now".into(),
                name: "Date & time".into(),
                trigger: "now".into(),
                body: "{{date}} {{time}}".into(),
                description: "Inserts the current timestamp".into(),
                built_in: true,
                updated_at_ms: 0,
            },
            UserMacroEntry {
                id: "builtin-meeting".into(),
                name: "Meeting notes".into(),
                trigger: "meeting".into(),
                body: "## Meeting: {{args}} ({{date}})\n- Attendees: \n- Decisions:\n  - \n- [ ] Follow-up".into(),
                description: "Quick meeting section template with topic argument".into(),
                built_in: true,
                updated_at_ms: 0,
            },
            UserMacroEntry {
                id: "builtin-review".into(),
                name: "Daily review".into(),
                trigger: "daily-review".into(),
                body: "### Review {{date}}\n- Key win: {{arg1}}\n- Learned: \n- Tomorrow's priority: ".into(),
                description: "Short end-of-day reflection for your journal".into(),
                built_in: true,
                updated_at_ms: 0,
            },
        ],
    }
}

pub fn load_all_macros(
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    lang: UiLanguage,
) -> Vec<UserMacroEntry> {
    let mut custom = vault_root
        .and_then(|root| read_vault_json::<PersistedMacrosFile>(fs, root, MACROS_FILE_PATH))
        .map(|f| f.macros)
        .unwrap_or_default();
    let custom_triggers: HashSet<String> = custom.iter().map(|m| m.trigger.clone()).collect();
    for preset in builtin_user_macros(lang) {
        if !custom_triggers.contains(&preset.trigger) {
            custom.push(preset);
        }
    }
    custom
}

pub fn macros_list(
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    lang: UiLanguage,
) -> MacrosListResult {
    MacrosListResult {
        macros: load_all_macros(fs, vault_root, lang),
    }
}

pub fn macros_save(
    fs: &dyn VaultFs,
    vault_root: &str,
    params: &MacrosSaveParams,
    lang: UiLanguage,
    now_ms: i64,
) -> Result<MacrosSaveResult, RpcError> {
    let name = params.name.trim();
    if name.is_empty() {
        return Err(RpcError::invalid_params("Macro name is required"));
    }
    let trigger_raw = params.trigger.as_deref().unwrap_or(name);
    let trigger = normalize_macro_slug(trigger_raw);
    if trigger.is_empty() {
        return Err(RpcError::invalid_params(
            "Macro trigger must contain letters or digits",
        ));
    }
    if params.body.trim().is_empty() {
        return Err(RpcError::invalid_params("Macro template body is required"));
    }

    let mut file = read_vault_json::<PersistedMacrosFile>(fs, vault_root, MACROS_FILE_PATH)
        .unwrap_or_default();
    let existing_idx = params
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("builtin-"))
        .and_then(|id| file.macros.iter().position(|m| m.id == id))
        .or_else(|| file.macros.iter().position(|m| m.trigger == trigger));

    let entry = UserMacroEntry {
        id: existing_idx
            .map(|i| file.macros[i].id.clone())
            .unwrap_or_else(|| format!("macro-{trigger}-{now_ms}")),
        name: name.to_owned(),
        trigger,
        body: params.body.clone(),
        description: params.description.trim().to_owned(),
        built_in: false,
        updated_at_ms: now_ms,
    };

    if let Some(idx) = existing_idx {
        file.macros[idx] = entry.clone();
    } else {
        file.macros.insert(0, entry.clone());
    }
    write_vault_json(fs, vault_root, MACROS_FILE_PATH, &file)?;
    Ok(MacrosSaveResult {
        entry,
        macros: load_all_macros(fs, Some(vault_root), lang),
    })
}

pub fn macros_delete(
    fs: &dyn VaultFs,
    vault_root: &str,
    params: &MacrosDeleteParams,
    lang: UiLanguage,
) -> Result<MacrosDeleteResult, RpcError> {
    let mut file = read_vault_json::<PersistedMacrosFile>(fs, vault_root, MACROS_FILE_PATH)
        .unwrap_or_default();
    let before = file.macros.len();
    file.macros
        .retain(|m| m.id != params.id && m.trigger != params.id);
    let deleted = file.macros.len() != before;
    if deleted {
        write_vault_json(fs, vault_root, MACROS_FILE_PATH, &file)?;
    }
    Ok(MacrosDeleteResult {
        deleted,
        id: params.id.clone(),
        macros: load_all_macros(fs, Some(vault_root), lang),
    })
}

fn expand_template_vars(
    body: &str,
    args_str: &str,
    page_title: &str,
    selection: &str,
    date: Date,
    time: Time,
) -> String {
    let args = macro_arguments(args_str);
    let date_iso = iso_date(date);
    let time_hm = format!("{:02}:{:02}", time.hour(), time.minute());
    let mut out = body
        .replace("{{date}}", &date_iso)
        .replace("{{time}}", &time_hm)
        .replace("{{title}}", page_title)
        .replace("{{args}}", args_str.trim())
        .replace("{{selection}}", selection);
    for (idx, val) in args.iter().enumerate() {
        out = out.replace(&format!("{{{{arg{}}}}}", idx + 1), val);
    }
    for idx in (args.len() + 1)..=5 {
        out = out.replace(&format!("{{{{arg{idx}}}}}"), "");
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn macros_expand(
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    index: Option<&VaultIndex>,
    extension_enabled: &HashMap<String, bool>,
    params: &MacrosExpandParams,
    lang: UiLanguage,
    date: Date,
    time: Time,
) -> MacrosExpandResult {
    let raw = params.source.trim();
    let inner = raw
        .strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .unwrap_or(raw)
        .trim();
    let page_title = params
        .page_title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| params.page_path.as_deref().map(paths::page_title))
        .unwrap_or("");
    let selection = params.selection.as_deref().unwrap_or("");

    // Extension macro: `{{ext:id/name args}}`
    if let Some(ext_rest) = inner.strip_prefix("ext:") {
        let mut split = ext_rest.trim().splitn(2, char::is_whitespace);
        let target = split.next().unwrap_or("");
        let args = split.next().unwrap_or("").trim();
        let (ext_id, macro_name) = target.split_once('/').unwrap_or((target, ""));
        let ext_id = ext_id.trim();
        let macro_name = macro_name.trim();
        let builtin = builtin_extension(ext_id);
        let is_builtin = !builtin.id.is_empty();
        let ext_title = if is_builtin {
            builtin_extension_title(&builtin.id, lang)
        } else {
            ext_id.to_owned()
        };

        let is_enabled = crate::ext_registry::is_extension_enabled_for_vault(
            extension_enabled,
            vault_root,
            ext_id,
            index,
        );
        if !is_builtin && find_extension_note_path(index, ext_id).is_none() {
            return MacrosExpandResult {
                ok: false,
                expanded: raw.to_owned(),
                state: "unknown".into(),
                extension_id: Some(ext_id.to_owned()),
                extension_title: Some(ext_title),
                extension_path: None,
                built_in: false,
                message: Some(format!(
                    "No extension '{ext_id}' is installed on this device."
                )),
            };
        }
        if !is_enabled {
            return MacrosExpandResult {
                ok: false,
                expanded: raw.to_owned(),
                state: "off".into(),
                extension_id: Some(ext_id.to_owned()),
                extension_title: Some(ext_title),
                extension_path: find_extension_note_path(index, ext_id),
                built_in: is_builtin,
                message: Some(format!(
                    "Extension '{ext_id}' is switched off on this device."
                )),
            };
        }
        // Check approval for custom vault extensions
        if !is_builtin
            && let (Some(root), Some(note_path)) =
                (vault_root, find_extension_note_path(index, ext_id))
            && !is_extension_approved(fs, root, &note_path, index)
        {
            return MacrosExpandResult {
                ok: false,
                expanded: raw.to_owned(),
                state: "approval".into(),
                extension_id: Some(ext_id.to_owned()),
                extension_title: Some(ext_title),
                extension_path: Some(note_path),
                built_in: false,
                message: Some("Extension code requires approval before running.".into()),
            };
        }

        // Evaluate built-in extension macros directly in pure Rust (works in WASM too!).
        let expanded = eval_builtin_extension_macro(ext_id, macro_name, args, index, date);
        return MacrosExpandResult {
            ok: true,
            expanded,
            state: "ok".into(),
            extension_id: Some(ext_id.to_owned()),
            extension_title: Some(ext_title),
            extension_path: find_extension_note_path(index, ext_id),
            built_in: is_builtin,
            message: None,
        };
    }

    // User macro: `{{name args}}`
    let mut split = inner.splitn(2, char::is_whitespace);
    let head = split.next().unwrap_or("").trim();
    let args_str = split.next().unwrap_or("").trim();
    let slug = normalize_macro_slug(head);

    let all = load_all_macros(fs, vault_root, lang);
    if let Some(found) = all
        .iter()
        .find(|m| m.trigger == slug || m.name.eq_ignore_ascii_case(head))
    {
        let expanded =
            expand_template_vars(&found.body, args_str, page_title, selection, date, time);
        return MacrosExpandResult {
            ok: true,
            expanded,
            state: "ok".into(),
            extension_id: None,
            extension_title: None,
            extension_path: None,
            built_in: found.built_in,
            message: None,
        };
    }

    MacrosExpandResult {
        ok: false,
        expanded: raw.to_owned(),
        state: "unknown".into(),
        extension_id: None,
        extension_title: None,
        extension_path: None,
        built_in: false,
        message: Some(format!("Unknown macro '{head}'")),
    }
}

fn eval_builtin_extension_macro(
    ext_id: &str,
    macro_name: &str,
    args: &str,
    index: Option<&VaultIndex>,
    date: Date,
) -> String {
    let note_count = index.map_or(0, |i| i.paths().len());
    let task_count = index.map_or(0, |i| i.tasks().len());
    match (ext_id, macro_name) {
        ("silownia", "rekord" | "pr") => {
            if args.is_empty() {
                "PR · —".into()
            } else {
                format!("PR {args} · logged ({})", iso_date(date))
            }
        }
        ("nawyki", "seria" | "streak") => {
            if args.is_empty() {
                "Streak · 0d".into()
            } else {
                format!("{args} · active streak")
            }
        }
        ("fiszki", "due" | "do-powtorki") => format!("Due cards · {note_count} pages indexed"),
        ("asystent", "stats" | "summary") => {
            format!("{note_count} notes · {task_count} tasks")
        }
        _ => {
            if args.is_empty() {
                format!("{ext_id}/{macro_name}")
            } else {
                format!("{ext_id}/{macro_name}: {args}")
            }
        }
    }
}

// ---- 2. Extension Approval Review (`extensions.approvalReview`, `approveVersion`) --------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApprovedSnapshot {
    hash: String,
    source: String,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    approved_at_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedApprovalsFile {
    #[serde(default)]
    approvals: BTreeMap<String, ApprovedSnapshot>,
}

fn find_extension_note_path(index: Option<&VaultIndex>, id: &str) -> Option<String> {
    let idx = index?;
    let wanted = normalize_macro_slug(id);
    for path in idx.paths().iter() {
        let path_str: &str = path.as_ref();
        if path_str == id {
            return Some(path_str.to_owned());
        }
        let stem = paths::page_title(path_str);
        if normalize_macro_slug(stem) == wanted {
            return Some(path_str.to_owned());
        }
    }
    None
}

fn read_extension_source_and_meta(
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    index: Option<&VaultIndex>,
    id: &str,
    path_hint: Option<&str>,
    lang: UiLanguage,
) -> Option<(String, String, String, String, String)> {
    // Returns (resolved_id, resolved_path, title, current_source, builtin_source_or_empty)
    let builtin = builtin_extension(id);
    if !builtin.id.is_empty() {
        let override_rel = format!("{EXTENSIONS_OVERRIDE_DIR}/{}.luau", builtin.id);
        let override_src = vault_root.and_then(|root| {
            let full = format!("{}/{}", root.trim_end_matches('/'), override_rel);
            fs.read(&full, 2 * 1024 * 1024)
                .ok()
                .flatten()
                .and_then(|b| String::from_utf8(b).ok())
        });
        let title = builtin_extension_title(&builtin.id, lang);
        let default_src = builtin.embedded_source.unwrap_or_default().to_owned();
        let src = override_src.unwrap_or_else(|| default_src.clone());
        return Some((builtin.id.to_owned(), override_rel, title, src, default_src));
    }

    let stripped_id = id
        .trim()
        .strip_prefix("wasm:")
        .or_else(|| id.trim().strip_prefix("page:"))
        .or_else(|| id.trim().strip_prefix("file:"))
        .unwrap_or_else(|| id.trim());
    let resolved_path = path_hint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| find_extension_note_path(index, stripped_id))
        .or_else(|| {
            let root = vault_root?;
            let full = format!("{}/{}", root.trim_end_matches('/'), stripped_id);
            fs.metadata(&full).is_some().then(|| stripped_id.to_owned())
        })?;
    let root = vault_root?;
    let full = format!("{}/{}", root.trim_end_matches('/'), resolved_path);
    let src = fs
        .read(&full, 16 * 1024 * 1024)
        .ok()
        .flatten()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let title = paths::page_title(&resolved_path).to_owned();
    Some((id.to_owned(), resolved_path, title, src, String::new()))
}

fn normalize_permission_token(raw: &str) -> Option<&'static str> {
    match raw.trim().to_lowercase().as_str() {
        "read" | "odczyt" => Some("read"),
        "write" | "zapis" => Some("write"),
        "network" | "siec" | "sieć" => Some("network"),
        "ai" => Some("ai"),
        "app" | "aplikacja" => Some("app"),
        _ => None,
    }
}

fn push_declared_permission_list(perms: &mut Vec<String>, raw: &str) {
    for part in raw
        .trim()
        .trim_matches(|c| c == '[' || c == ']')
        .split([',', ';'])
    {
        let clean = part.trim().trim_matches(|c| c == '"' || c == '\'').trim();
        if clean.is_empty() {
            continue;
        }
        if let Some(canonical) = normalize_permission_token(clean) {
            push_unique(perms, canonical);
        } else {
            push_unique(perms, &clean.to_lowercase());
        }
    }
}

fn strip_lua_line_comment(line: &str, in_block_comment: &mut bool) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    let mut in_quote: Option<u8> = None;

    while i < bytes.len() {
        if *in_block_comment {
            if bytes[i..].starts_with(b"]]") {
                *in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' && i + 1 < bytes.len() {
                if let Some(ch) = line[i..].chars().next() {
                    out.push(ch);
                    i += ch.len_utf8();
                }
                if i < bytes.len()
                    && let Some(ch) = line[i..].chars().next()
                {
                    out.push(ch);
                    i += ch.len_utf8();
                }
                continue;
            }
            if b == q {
                in_quote = None;
            }
            if let Some(ch) = line[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            }
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"--[[") {
            *in_block_comment = true;
            i += 4;
            continue;
        }
        if bytes[i..].starts_with(b"--") {
            break;
        }
        if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn parse_declared_permissions(source: &str) -> Vec<String> {
    let mut perms = Vec::new();
    let mut in_yaml_perm_list = false;
    let mut in_block_comment = false;
    let lines: Vec<&str> = source.lines().collect();
    let mut in_frontmatter = lines.first().is_some_and(|l| l.trim() == "---");

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if idx > 0 && in_frontmatter && (trimmed == "---" || trimmed == "...") {
            in_frontmatter = false;
            in_yaml_perm_list = false;
            continue;
        }

        // Handle YAML multi-line permission list (`- write`, `- zapis`, `- aplikacja`).
        if in_yaml_perm_list {
            if let Some(item) = trimmed.strip_prefix("- ") {
                push_declared_permission_list(&mut perms, item);
                continue;
            } else if !trimmed.is_empty() {
                in_yaml_perm_list = false;
            }
        }

        // Strip comments before checking declarations / API calls.
        let code_line = if in_frontmatter {
            if trimmed.starts_with('#') {
                String::new()
            } else {
                (*line).to_owned()
            }
        } else {
            strip_lua_line_comment(line, &mut in_block_comment)
        };
        let code_trimmed = code_line.trim();
        if code_trimmed.is_empty() {
            continue;
        }
        let lower = code_trimmed.to_lowercase();

        // Parse both English (`permissions:` / `permissions::`) and Polish (`uprawnienia:` / `uprawnienia::`).
        let decl_rest = lower
            .strip_prefix("permissions::")
            .or_else(|| lower.strip_prefix("permissions:"))
            .or_else(|| lower.strip_prefix("uprawnienia::"))
            .or_else(|| lower.strip_prefix("uprawnienia:"));
        if let Some(rest) = decl_rest {
            if rest.trim().is_empty() {
                in_yaml_perm_list = true;
            } else {
                push_declared_permission_list(&mut perms, rest);
            }
            continue;
        }

        if in_frontmatter {
            continue;
        }

        if lower.contains("brulion.write") || lower.contains("brulion.append") {
            push_unique(&mut perms, "write");
        }
        if lower.contains("brulion.pages")
            || lower.contains("brulion.read")
            || lower.contains("brulion.search")
        {
            push_unique(&mut perms, "read");
        }
        if lower.contains("brulion.ai") {
            push_unique(&mut perms, "ai");
        }
        if lower.contains("brulion.http") || lower.contains("brulion.fetch") {
            push_unique(&mut perms, "network");
        }
        if lower.contains("brulion.app") {
            push_unique(&mut perms, "app");
        }
    }
    if perms.is_empty() {
        perms.push("read".to_owned());
    }
    perms
}

fn push_unique(vec: &mut Vec<String>, item: &str) {
    if !vec.iter().any(|x| x == item) {
        vec.push(item.to_owned());
    }
}

fn compute_line_diff(old_src: &str, new_src: &str) -> (Vec<ExtensionDiffLineDto>, usize, usize) {
    if old_src.is_empty() {
        let mut lines = Vec::new();
        for (idx, text) in new_src.lines().enumerate() {
            lines.push(ExtensionDiffLineDto {
                kind: "add".into(),
                old_line: None,
                new_line: Some(idx + 1),
                text: text.to_owned(),
            });
        }
        let added = lines.len();
        return (lines, added, 0);
    }

    let old_lines: Vec<&str> = old_src.lines().collect();
    let new_lines: Vec<&str> = new_src.lines().collect();

    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while old_lines.len() - suffix > prefix
        && new_lines.len() - suffix > prefix
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut diff = Vec::with_capacity(old_lines.len().max(new_lines.len()));
    let mut added = 0usize;
    let mut removed = 0usize;

    for (idx, text) in old_lines.iter().take(prefix).enumerate() {
        diff.push(ExtensionDiffLineDto {
            kind: "context".into(),
            old_line: Some(idx + 1),
            new_line: Some(idx + 1),
            text: (*text).to_owned(),
        });
    }

    let old_end = old_lines.len() - suffix;
    let new_end = new_lines.len() - suffix;
    let old_mid = &old_lines[prefix..old_end];
    let new_mid = &new_lines[prefix..new_end];
    let m = old_mid.len();
    let n = new_mid.len();
    const MAX_LCS_CELLS: usize = 250_000;

    if m > 0 && n > 0 && m.saturating_mul(n) <= MAX_LCS_CELLS {
        let stride = n + 1;
        let mut dp = vec![0u32; (m + 1) * stride];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * stride + j] = if old_mid[i] == new_mid[j] {
                    dp[(i + 1) * stride + (j + 1)] + 1
                } else {
                    dp[(i + 1) * stride + j].max(dp[i * stride + (j + 1)])
                };
            }
        }

        let mut i = 0usize;
        let mut j = 0usize;
        while i < m && j < n {
            if old_mid[i] == new_mid[j] {
                diff.push(ExtensionDiffLineDto {
                    kind: "context".into(),
                    old_line: Some(prefix + i + 1),
                    new_line: Some(prefix + j + 1),
                    text: old_mid[i].to_owned(),
                });
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
                diff.push(ExtensionDiffLineDto {
                    kind: "remove".into(),
                    old_line: Some(prefix + i + 1),
                    new_line: None,
                    text: old_mid[i].to_owned(),
                });
                removed += 1;
                i += 1;
            } else {
                diff.push(ExtensionDiffLineDto {
                    kind: "add".into(),
                    old_line: None,
                    new_line: Some(prefix + j + 1),
                    text: new_mid[j].to_owned(),
                });
                added += 1;
                j += 1;
            }
        }
        while i < m {
            diff.push(ExtensionDiffLineDto {
                kind: "remove".into(),
                old_line: Some(prefix + i + 1),
                new_line: None,
                text: old_mid[i].to_owned(),
            });
            removed += 1;
            i += 1;
        }
        while j < n {
            diff.push(ExtensionDiffLineDto {
                kind: "add".into(),
                old_line: None,
                new_line: Some(prefix + j + 1),
                text: new_mid[j].to_owned(),
            });
            added += 1;
            j += 1;
        }
    } else {
        for (i, text) in old_mid.iter().enumerate() {
            diff.push(ExtensionDiffLineDto {
                kind: "remove".into(),
                old_line: Some(prefix + i + 1),
                new_line: None,
                text: (*text).to_owned(),
            });
            removed += 1;
        }
        for (j, text) in new_mid.iter().enumerate() {
            diff.push(ExtensionDiffLineDto {
                kind: "add".into(),
                old_line: None,
                new_line: Some(prefix + j + 1),
                text: (*text).to_owned(),
            });
            added += 1;
        }
    }

    for (k, text) in old_lines[old_end..].iter().enumerate() {
        diff.push(ExtensionDiffLineDto {
            kind: "context".into(),
            old_line: Some(old_end + k + 1),
            new_line: Some(new_end + k + 1),
            text: (*text).to_owned(),
        });
    }

    (diff, added, removed)
}

pub(crate) fn is_extension_approved(
    fs: &dyn VaultFs,
    vault_root: &str,
    path: &str,
    index: Option<&VaultIndex>,
) -> bool {
    let rel = path
        .trim()
        .strip_prefix("wasm:")
        .or_else(|| path.trim().strip_prefix("page:"))
        .or_else(|| path.trim().strip_prefix("file:"))
        .unwrap_or_else(|| path.trim());
    let full = format!("{}/{}", vault_root.trim_end_matches('/'), rel);
    let Some(bytes) = fs.read(&full, 16 * 1024 * 1024).ok().flatten() else {
        return false;
    };
    let src = String::from_utf8_lossy(&bytes);
    let companion_bytes = resolve_companion_wasm_bytes(fs, vault_root, rel, &src, index);
    let current_hash = approval_fingerprint_bytes(&src, companion_bytes.as_deref());
    let file = read_vault_json::<PersistedApprovalsFile>(fs, vault_root, EXT_APPROVALS_PATH)
        .unwrap_or_default();
    let candidates = [
        rel.to_string(),
        format!("wasm:{rel}"),
        format!("page:{rel}"),
        format!("file:{rel}"),
    ];
    candidates.iter().any(|key| {
        file.approvals
            .get(key)
            .is_some_and(|snap| snap.hash == current_hash)
    })
}

pub fn extensions_approval_review(
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    index: Option<&VaultIndex>,
    params: &ExtensionApprovalReviewParams,
    lang: UiLanguage,
) -> Result<ExtensionApprovalReviewResult, RpcError> {
    let Some((resolved_id, resolved_path, title, current_src, builtin_src)) =
        read_extension_source_and_meta(
            fs,
            vault_root,
            index,
            &params.id,
            params.path.as_deref(),
            lang,
        )
    else {
        return Err(RpcError::new(
            "not_found",
            format!("Extension '{}' not found", params.id),
        ));
    };

    let companion_bytes = vault_root.and_then(|root| {
        resolve_companion_wasm_bytes(fs, root, &resolved_path, &current_src, index)
    });
    let current_hash = approval_fingerprint_bytes(&current_src, companion_bytes.as_deref());
    let current_perms = parse_declared_permissions(&current_src);
    let approvals = vault_root
        .and_then(|root| read_vault_json::<PersistedApprovalsFile>(fs, root, EXT_APPROVALS_PATH))
        .unwrap_or_default();
    let prev = approvals
        .approvals
        .get(&resolved_path)
        .or_else(|| approvals.approvals.get(&resolved_id));

    let (base_src, before, prev_perms, approved) = match prev {
        Some(snap) => (
            snap.source.as_str(),
            true,
            snap.permissions.as_slice(),
            snap.hash == current_hash,
        ),
        None if !builtin_src.is_empty() && builtin_src != current_src => {
            (builtin_src.as_str(), true, &[][..], false)
        }
        None => ("", false, &[][..], !builtin_src.is_empty()),
    };

    let (diff_lines, added, removed) = compute_line_diff(base_src, &current_src);
    let new_permissions: Vec<String> = current_perms
        .iter()
        .filter(|p| !prev_perms.iter().any(|old| old == *p))
        .cloned()
        .collect();

    Ok(ExtensionApprovalReviewResult {
        id: resolved_id,
        path: resolved_path,
        title: title.clone(),
        hash: current_hash,
        before,
        builtin: if !builtin_src.is_empty() && builtin_src != current_src {
            title
        } else {
            String::new()
        },
        added,
        removed,
        permissions: current_perms,
        new_permissions,
        diff_lines,
        approved,
    })
}

pub fn extensions_approve_version(
    fs: &dyn VaultFs,
    vault_root: &str,
    index: Option<&VaultIndex>,
    params: &ExtensionApproveVersionParams,
    lang: UiLanguage,
    now_ms: i64,
) -> Result<ExtensionApproveVersionResult, RpcError> {
    let Some((resolved_id, resolved_path, title, current_src, _builtin_src)) =
        read_extension_source_and_meta(
            fs,
            Some(vault_root),
            index,
            &params.id,
            params.path.as_deref(),
            lang,
        )
    else {
        return Ok(ExtensionApproveVersionResult {
            outcome: "not_found".into(),
            hash: String::new(),
            state: "unknown".into(),
            message: format!("Extension '{}' was not found.", params.id),
        });
    };

    let companion_bytes =
        resolve_companion_wasm_bytes(fs, vault_root, &resolved_path, &current_src, index);
    let live_hash = approval_fingerprint_bytes(&current_src, companion_bytes.as_deref());
    if !params.expected_hash.trim().is_empty() && params.expected_hash.trim() != live_hash {
        return Ok(ExtensionApproveVersionResult {
            outcome: "changed".into(),
            hash: live_hash,
            state: "approval".into(),
            message: "Code changed while reviewing — inspect the new version first.".into(),
        });
    }

    let mut file = read_vault_json::<PersistedApprovalsFile>(fs, vault_root, EXT_APPROVALS_PATH)
        .unwrap_or_default();
    let snap = ApprovedSnapshot {
        hash: live_hash.clone(),
        source: current_src.clone(),
        permissions: parse_declared_permissions(&current_src),
        approved_at_ms: now_ms,
    };
    file.approvals.insert(resolved_path, snap.clone());
    file.approvals.insert(resolved_id, snap);
    write_vault_json(fs, vault_root, EXT_APPROVALS_PATH, &file)?;

    let message = match lang {
        UiLanguage::Pl => format!("Zatwierdzono „{title}” na tym urządzeniu."),
        UiLanguage::De => format!("„{title}“ auf diesem Gerät freigegeben."),
        UiLanguage::En => format!("Approved “{title}” on this device."),
    };

    Ok(ExtensionApproveVersionResult {
        outcome: "ok".into(),
        hash: live_hash,
        state: "running".into(),
        message,
    })
}

// ---- 3. Declarative Extension Settings (`extensions.getSettings/setSetting/resetSettings`) -----

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedExtSettingsFile {
    #[serde(default)]
    values: BTreeMap<String, BTreeMap<String, JsonValue>>,
}

fn canonical_ext_id(raw: &str) -> &str {
    crate::ext_registry::canonical_extension_id(raw)
}

fn is_extension_enabled(
    extension_enabled: &HashMap<String, bool>,
    raw_id: &str,
    index: Option<&VaultIndex>,
) -> bool {
    crate::ext_registry::is_extension_enabled_for_vault(extension_enabled, None, raw_id, index)
}

fn extension_disabled_message(ext_id: &str, lang: UiLanguage) -> String {
    let cid = canonical_ext_id(ext_id.trim());
    let title = if !builtin_extension(cid).id.is_empty() {
        builtin_extension_title(cid, lang)
    } else {
        cid.to_owned()
    };
    match lang {
        UiLanguage::Pl => format!("Rozszerzenie {title} jest wyłączone."),
        UiLanguage::De => format!("Erweiterung {title} ist deaktiviert."),
        UiLanguage::En => format!("Extension {title} is disabled."),
    }
}

fn loc_setting(lang: UiLanguage, en: &'static str, pl: &'static str, de: &'static str) -> String {
    match lang {
        UiLanguage::En => en,
        UiLanguage::Pl => pl,
        UiLanguage::De => de,
    }
    .to_owned()
}

fn declared_settings_schema(
    ext_id: &str,
    lang: UiLanguage,
) -> (String, Vec<ExtensionSettingRowDto>) {
    let cid = canonical_ext_id(ext_id);
    let builtin = builtin_extension(cid);
    let title = if !builtin.id.is_empty() {
        builtin_extension_title(&builtin.id, lang)
    } else {
        cid.to_owned()
    };

    let rows = match cid {
        "silownia" => vec![
            ExtensionSettingRowDto {
                key: "h-units".into(),
                kind: "heading".into(),
                label: loc_setting(
                    lang,
                    "Training preferences",
                    "Preferencje treningowe",
                    "Trainingseinstellungen",
                ),
                description: String::new(),
                placeholder: String::new(),
                unit: String::new(),
                value: JsonValue::Null,
                default_value: JsonValue::Null,
                min: None,
                max: None,
                step: None,
                choices: Vec::new(),
            },
            ExtensionSettingRowDto {
                key: "weightUnit".into(),
                kind: "choice".into(),
                label: loc_setting(lang, "Weight unit", "Jednostka ciężaru", "Gewichtseinheit"),
                description: loc_setting(
                    lang,
                    "Used for workout sets, personal records, and body weight logs.",
                    "Używana dla serii treningowych, rekordów życiowych i zapisów wagi.",
                    "Wird für Trainingssätze, persönliche Rekorde und Körpergewichts-Einträge verwendet.",
                ),
                placeholder: String::new(),
                unit: String::new(),
                value: json!("kg"),
                default_value: json!("kg"),
                min: None,
                max: None,
                step: None,
                choices: vec![
                    ExtensionSettingChoiceDto {
                        value: "kg".into(),
                        label: loc_setting(lang, "kg", "kg", "kg"),
                    },
                    ExtensionSettingChoiceDto {
                        value: "lb".into(),
                        label: loc_setting(lang, "lb", "lb", "lb"),
                    },
                ],
            },
            ExtensionSettingRowDto {
                key: "restSeconds".into(),
                kind: "number".into(),
                label: loc_setting(
                    lang,
                    "Default rest timer",
                    "Domyślny timer przerwy",
                    "Standard-Pausentimer",
                ),
                description: loc_setting(
                    lang,
                    "Countdown started after logging a working set.",
                    "Odliczanie uruchamiane po zapisaniu serii roboczej.",
                    "Countdown, der nach dem Eintragen eines Arbeitssatzes startet.",
                ),
                placeholder: String::new(),
                unit: "s".into(),
                value: json!(90),
                default_value: json!(90),
                min: Some(15.0),
                max: Some(600.0),
                step: Some(15.0),
                choices: Vec::new(),
            },
            ExtensionSettingRowDto {
                key: "trackRpe".into(),
                kind: "toggle".into(),
                label: loc_setting(
                    lang,
                    "Show RPE / RIR column",
                    "Pokaż kolumnę RPE / RIR",
                    "RPE- / RIR-Spalte anzeigen",
                ),
                description: loc_setting(
                    lang,
                    "Display effort rating next to weight and reps.",
                    "Wyświetlaj ocenę wysiłku obok ciężaru i powtórzeń.",
                    "Belastungsbewertung neben Gewicht und Wiederholungen anzeigen.",
                ),
                placeholder: String::new(),
                unit: String::new(),
                value: json!(true),
                default_value: json!(true),
                min: None,
                max: None,
                step: None,
                choices: Vec::new(),
            },
            ExtensionSettingRowDto {
                key: "workoutFolder".into(),
                kind: "text".into(),
                label: loc_setting(
                    lang,
                    "Workout notes folder",
                    "Folder notatek treningowych",
                    "Ordner für Trainingsnotizen",
                ),
                description: loc_setting(
                    lang,
                    "Relative folder inside your notebook for workout logs.",
                    "Względny folder w notatniku na dzienniki treningowe.",
                    "Relativer Ordner im Notizbuch für Trainingsprotokolle.",
                ),
                placeholder: loc_setting(lang, "Gym", "Siłownia", "Training"),
                unit: String::new(),
                value: json!("Gym"),
                default_value: json!("Gym"),
                min: None,
                max: None,
                step: None,
                choices: Vec::new(),
            },
        ],
        "nawyki" => vec![
            ExtensionSettingRowDto {
                key: "h-habits".into(),
                kind: "heading".into(),
                label: loc_setting(
                    lang,
                    "Habit tracker",
                    "Śledzenie nawyków",
                    "Gewohnheitstracker",
                ),
                description: String::new(),
                placeholder: String::new(),
                unit: String::new(),
                value: JsonValue::Null,
                default_value: JsonValue::Null,
                min: None,
                max: None,
                step: None,
                choices: Vec::new(),
            },
            ExtensionSettingRowDto {
                key: "showStreaks".into(),
                kind: "toggle".into(),
                label: loc_setting(
                    lang,
                    "Highlight active streaks",
                    "Wyróżniaj aktywne serie",
                    "Aktive Serien hervorheben",
                ),
                description: loc_setting(
                    lang,
                    "Show current and longest streaks on the dashboard.",
                    "Pokazuj bieżącą i najdłuższą serię na ekranie głównym.",
                    "Aktuelle und längste Serien in der Übersicht anzeigen.",
                ),
                placeholder: String::new(),
                unit: String::new(),
                value: json!(true),
                default_value: json!(true),
                min: None,
                max: None,
                step: None,
                choices: Vec::new(),
            },
            ExtensionSettingRowDto {
                key: "weeklyTarget".into(),
                kind: "number".into(),
                label: loc_setting(
                    lang,
                    "Default weekly target",
                    "Domyślny cel tygodniowy",
                    "Standard-Wochenziel",
                ),
                description: loc_setting(
                    lang,
                    "Default number of days per week for newly created habits.",
                    "Domyślna liczba dni w tygodniu dla nowo tworzonych nawyków.",
                    "Standardanzahl der Tage pro Woche für neue Gewohnheiten.",
                ),
                placeholder: String::new(),
                unit: loc_setting(lang, "d/wk", "dni/tydz.", "T./W."),
                value: json!(5),
                default_value: json!(5),
                min: Some(1.0),
                max: Some(7.0),
                step: Some(1.0),
                choices: Vec::new(),
            },
        ],
        "fiszki" => vec![
            ExtensionSettingRowDto {
                key: "h-fsrs".into(),
                kind: "heading".into(),
                label: loc_setting(
                    lang,
                    "Spaced repetition",
                    "Powtórki rozłożone w czasie",
                    "Verteiltes Wiederholen",
                ),
                description: String::new(),
                placeholder: String::new(),
                unit: String::new(),
                value: JsonValue::Null,
                default_value: JsonValue::Null,
                min: None,
                max: None,
                step: None,
                choices: Vec::new(),
            },
            ExtensionSettingRowDto {
                key: "dailyNewLimit".into(),
                kind: "number".into(),
                label: loc_setting(
                    lang,
                    "New cards per day",
                    "Nowe fiszki dziennie",
                    "Neue Lernkarten pro Tag",
                ),
                description: loc_setting(
                    lang,
                    "Maximum unseen cards introduced each day.",
                    "Maksymalna liczba nowych fiszek wprowadzanych każdego dnia.",
                    "Maximale Anzahl neuer Lernkarten pro Tag.",
                ),
                placeholder: String::new(),
                unit: loc_setting(lang, "cards", "fiszek", "Karten"),
                value: json!(20),
                default_value: json!(20),
                min: Some(0.0),
                max: Some(200.0),
                step: Some(5.0),
                choices: Vec::new(),
            },
            ExtensionSettingRowDto {
                key: "targetRetention".into(),
                kind: "number".into(),
                label: loc_setting(
                    lang,
                    "Target retention",
                    "Docelowa zapamiętywalność",
                    "Ziel-Erinnerungsrate",
                ),
                description: loc_setting(
                    lang,
                    "Desired recall probability for FSRS scheduling.",
                    "Docelowe prawdopodobieństwo przypomnienia dla harmonogramu FSRS.",
                    "Gewünschte Erinnerungswahrscheinlichkeit für die FSRS-Planung.",
                ),
                placeholder: String::new(),
                unit: "%".into(),
                value: json!(90),
                default_value: json!(90),
                min: Some(75.0),
                max: Some(98.0),
                step: Some(1.0),
                choices: Vec::new(),
            },
            ExtensionSettingRowDto {
                key: "showTimer".into(),
                kind: "toggle".into(),
                label: loc_setting(
                    lang,
                    "Show card response timer",
                    "Pokaż stoper odpowiedzi",
                    "Antwortzeit-Timer anzeigen",
                ),
                description: loc_setting(
                    lang,
                    "Display elapsed seconds while reviewing a flashcard.",
                    "Wyświetlaj upływające sekundy podczas powtórki fiszki.",
                    "Verstrichene Sekunden beim Wiederholen einer Lernkarte anzeigen.",
                ),
                placeholder: String::new(),
                unit: String::new(),
                value: json!(false),
                default_value: json!(false),
                min: None,
                max: None,
                step: None,
                choices: Vec::new(),
            },
        ],
        "asystent" => vec![
            ExtensionSettingRowDto {
                key: "h-ai".into(),
                kind: "heading".into(),
                label: loc_setting(
                    lang,
                    "Notebook assistant",
                    "Asystent notatnika",
                    "Notizbuch-Assistent",
                ),
                description: String::new(),
                placeholder: String::new(),
                unit: String::new(),
                value: JsonValue::Null,
                default_value: JsonValue::Null,
                min: None,
                max: None,
                step: None,
                choices: Vec::new(),
            },
            ExtensionSettingRowDto {
                key: "contextNotes".into(),
                kind: "number".into(),
                label: loc_setting(
                    lang,
                    "Context notes per query",
                    "Notatki kontekstowe na zapytanie",
                    "Kontextnotizen pro Anfrage",
                ),
                description: loc_setting(
                    lang,
                    "How many top-matching notes are attached automatically.",
                    "Ile najlepiej dopasowanych notatek jest dołączanych automatycznie.",
                    "Wie viele am besten passende Notizen automatisch angehängt werden.",
                ),
                placeholder: String::new(),
                unit: loc_setting(lang, "notes", "notatek", "Notizen"),
                value: json!(6),
                default_value: json!(6),
                min: Some(1.0),
                max: Some(20.0),
                step: Some(1.0),
                choices: Vec::new(),
            },
            ExtensionSettingRowDto {
                key: "confirmEdits".into(),
                kind: "toggle".into(),
                label: loc_setting(
                    lang,
                    "Always review proposed edits",
                    "Zawsze przeglądaj proponowane zmiany",
                    "Vorgeschlagene Änderungen immer prüfen",
                ),
                description: loc_setting(
                    lang,
                    "Show diff cards before applying AI edits to notebook pages.",
                    "Pokazuj karty różnic przed zastosowaniem zmian AI na stronach notatnika.",
                    "Diff-Karten vor dem Anwenden von KI-Änderungen auf Notizbuchseiten anzeigen.",
                ),
                placeholder: String::new(),
                unit: String::new(),
                value: json!(true),
                default_value: json!(true),
                min: None,
                max: None,
                step: None,
                choices: Vec::new(),
            },
        ],
        _ => Vec::new(),
    };
    (title, rows)
}

pub fn extensions_get_settings(
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    params: &ExtensionSettingsParams,
    lang: UiLanguage,
) -> ExtensionSettingsResult {
    let cid = canonical_ext_id(&params.extension_id);
    let (title, mut rows) = declared_settings_schema(cid, lang);
    let saved = vault_root
        .and_then(|root| read_vault_json::<PersistedExtSettingsFile>(fs, root, EXT_SETTINGS_PATH))
        .unwrap_or_default();
    if let Some(ext_vals) = saved.values.get(cid) {
        for row in &mut rows {
            if let Some(v) = ext_vals.get(&row.key) {
                row.value = v.clone();
            }
        }
    }
    ExtensionSettingsResult {
        extension_id: cid.to_owned(),
        title,
        rows,
    }
}

pub fn extensions_set_setting(
    fs: &dyn VaultFs,
    vault_root: &str,
    params: &ExtensionSetSettingParams,
    lang: UiLanguage,
) -> Result<ExtensionSettingsResult, RpcError> {
    let cid = canonical_ext_id(&params.extension_id);
    let mut file = read_vault_json::<PersistedExtSettingsFile>(fs, vault_root, EXT_SETTINGS_PATH)
        .unwrap_or_default();
    file.values
        .entry(cid.to_owned())
        .or_default()
        .insert(params.key.trim().to_owned(), params.value.clone());
    write_vault_json(fs, vault_root, EXT_SETTINGS_PATH, &file)?;
    Ok(extensions_get_settings(
        fs,
        Some(vault_root),
        &ExtensionSettingsParams {
            extension_id: cid.to_owned(),
        },
        lang,
    ))
}

pub fn extensions_reset_settings(
    fs: &dyn VaultFs,
    vault_root: &str,
    params: &ExtensionSettingsParams,
    lang: UiLanguage,
) -> Result<ExtensionSettingsResult, RpcError> {
    let cid = canonical_ext_id(&params.extension_id);
    let mut file = read_vault_json::<PersistedExtSettingsFile>(fs, vault_root, EXT_SETTINGS_PATH)
        .unwrap_or_default();
    file.values.remove(cid);
    write_vault_json(fs, vault_root, EXT_SETTINGS_PATH, &file)?;
    Ok(extensions_get_settings(fs, Some(vault_root), params, lang))
}

// ---- 4. Extension UI Contributions & Interactive Questions -------------------------------------

pub fn extensions_contributions(
    extension_enabled: &HashMap<String, bool>,
    vault_root: Option<&str>,
    overlay_contributions: &[ExtensionContributionDto],
    params: &ExtensionContributionsParams,
    lang: UiLanguage,
    revision: u64,
) -> ExtensionContributionsResult {
    let is_on = |id: &str| {
        crate::ext_registry::is_extension_enabled_for_vault(extension_enabled, vault_root, id, None)
    };
    let mut items = Vec::new();
    if is_on("silownia") {
        let ext_title = builtin_extension_title("silownia", lang);
        items.push(ExtensionContributionDto {
            extension: "silownia".into(),
            extension_title: ext_title.clone(),
            id: "quick-log-set".into(),
            slot: "sidebar".into(),
            label: if lang == UiLanguage::Pl {
                "Zapisz serię"
            } else if lang == UiLanguage::De {
                "Satz loggen"
            } else {
                "Log workout set"
            }
            .into(),
            icon: "dumbbell".into(),
            title: ext_title.clone(),
            action_kind: Some("command".into()),
            target: Some("quick-log-set".into()),
            tone: None,
            order: Some(10),
        });
        items.push(ExtensionContributionDto {
            extension: "silownia".into(),
            extension_title: ext_title.clone(),
            id: "insert-workout-set".into(),
            slot: "mobileBar".into(),
            label: if lang == UiLanguage::Pl {
                "Seria"
            } else {
                "Set"
            }
            .into(),
            icon: "dumbbell".into(),
            title: ext_title,
            action_kind: Some("insert".into()),
            target: None,
            tone: None,
            order: Some(10),
        });
    }
    if is_on("nawyki") {
        let ext_title = builtin_extension_title("nawyki", lang);
        items.push(ExtensionContributionDto {
            extension: "nawyki".into(),
            extension_title: ext_title.clone(),
            id: "quick-checkin".into(),
            slot: "pageMenu".into(),
            label: if lang == UiLanguage::Pl {
                "Odznacz nawyk"
            } else if lang == UiLanguage::De {
                "Gewohnheit abhaken"
            } else {
                "Check in habit"
            }
            .into(),
            icon: "flame".into(),
            title: ext_title,
            action_kind: Some("command".into()),
            target: Some("quick-checkin".into()),
            tone: None,
            order: Some(20),
        });
    }
    if is_on("fiszki") {
        let ext_title = builtin_extension_title("fiszki", lang);
        items.push(ExtensionContributionDto {
            extension: "fiszki".into(),
            extension_title: ext_title.clone(),
            id: "make-flashcard".into(),
            slot: "blockMenu".into(),
            label: if lang == UiLanguage::Pl {
                "Utwórz fiszkę z bloku"
            } else if lang == UiLanguage::De {
                "Lernkarte erstellen"
            } else {
                "Make flashcard"
            }
            .into(),
            icon: "layers".into(),
            title: ext_title.clone(),
            action_kind: Some("command".into()),
            target: Some("make-flashcard".into()),
            tone: None,
            order: Some(30),
        });
        items.push(ExtensionContributionDto {
            extension: "fiszki".into(),
            extension_title: ext_title.clone(),
            id: "insert-cloze".into(),
            slot: "mobileBar".into(),
            label: "Cloze".into(),
            icon: "layers".into(),
            title: ext_title,
            action_kind: Some("insert".into()),
            target: None,
            tone: None,
            order: Some(30),
        });
    }
    if is_on("asystent") {
        let ext_title = builtin_extension_title("asystent", lang);
        items.push(ExtensionContributionDto {
            extension: "asystent".into(),
            extension_title: ext_title.clone(),
            id: "summarize-page".into(),
            slot: "pageMenu".into(),
            label: if lang == UiLanguage::Pl {
                "Streść stronę (AI)"
            } else if lang == UiLanguage::De {
                "Seite zusammenfassen"
            } else {
                "Summarize page"
            }
            .into(),
            icon: "sparkles".into(),
            title: ext_title.clone(),
            action_kind: Some("command".into()),
            target: Some("summarize-page".into()),
            tone: None,
            order: Some(40),
        });
        items.push(ExtensionContributionDto {
            extension: "asystent".into(),
            extension_title: ext_title.clone(),
            id: "ask-block".into(),
            slot: "blockMenu".into(),
            label: if lang == UiLanguage::Pl {
                "Zapytaj AI o blok"
            } else if lang == UiLanguage::De {
                "KI zum Block fragen"
            } else {
                "Ask AI about block"
            }
            .into(),
            icon: "sparkles".into(),
            title: ext_title,
            action_kind: Some("command".into()),
            target: Some("ask-block".into()),
            tone: None,
            order: Some(40),
        });
    }

    // Append real declarative `brulion.app.contribute(...)` entries from enabled & approved plugins.
    items.extend(overlay_contributions.iter().cloned());

    if let Some(slot_filter) = params
        .slot
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        items.retain(|it| it.slot == slot_filter);
    }

    ExtensionContributionsResult { revision, items }
}

pub fn extensions_activate_contribution(
    extension_enabled: &HashMap<String, bool>,
    vault_root: Option<&str>,
    index: Option<&VaultIndex>,
    params: &ExtensionActivateContributionParams,
    next_serial: u64,
    lang: UiLanguage,
) -> ExtensionActivateContributionResult {
    let cid = canonical_ext_id(&params.extension);
    if !crate::ext_registry::is_extension_enabled_for_vault(
        extension_enabled,
        vault_root,
        &params.extension,
        index,
    ) {
        return ExtensionActivateContributionResult {
            ok: false,
            message: extension_disabled_message(&params.extension, lang),
            open_destination: None,
            open_page_id: None,
            insert_text: None,
            question: None,
        };
    }
    match (cid, params.id.as_str()) {
        ("silownia", "quick-log-set") => ExtensionActivateContributionResult {
            ok: true,
            message: "Opened workout set form".into(),
            open_destination: None,
            open_page_id: None,
            insert_text: None,
            question: Some(ExtensionQuestionDto {
                serial: next_serial,
                extension_id: "silownia".into(),
                extension_title: if lang == UiLanguage::Pl {
                    "Siłownia"
                } else {
                    "Gym"
                }
                .into(),
                kind: "form".into(),
                title: if lang == UiLanguage::Pl {
                    "Zapisz serię treningową"
                } else {
                    "Log workout set"
                }
                .into(),
                details: String::new(),
                placeholder: String::new(),
                options: Vec::new(),
                fields: vec![
                    ExtensionQuestionFieldDto {
                        key: "exercise".into(),
                        kind: "text".into(),
                        label: if lang == UiLanguage::Pl {
                            "Ćwiczenie"
                        } else {
                            "Exercise"
                        }
                        .into(),
                        placeholder: "Squat / Przysiad".into(),
                        unit: String::new(),
                        text_value: String::new(),
                        number_value: 0.0,
                        step: 1.0,
                        min: None,
                        max: None,
                    },
                    ExtensionQuestionFieldDto {
                        key: "weight".into(),
                        kind: "number".into(),
                        label: if lang == UiLanguage::Pl {
                            "Ciężar"
                        } else {
                            "Weight"
                        }
                        .into(),
                        placeholder: String::new(),
                        unit: "kg".into(),
                        text_value: String::new(),
                        number_value: 60.0,
                        step: 2.5,
                        min: Some(0.0),
                        max: Some(500.0),
                    },
                    ExtensionQuestionFieldDto {
                        key: "reps".into(),
                        kind: "number".into(),
                        label: if lang == UiLanguage::Pl {
                            "Powtórzenia"
                        } else {
                            "Reps"
                        }
                        .into(),
                        placeholder: String::new(),
                        unit: "×".into(),
                        text_value: String::new(),
                        number_value: 8.0,
                        step: 1.0,
                        min: Some(1.0),
                        max: Some(100.0),
                    },
                ],
            }),
        },
        ("silownia", "insert-workout-set") => ExtensionActivateContributionResult {
            ok: true,
            message: "Inserted workout set snippet".into(),
            open_destination: None,
            open_page_id: None,
            insert_text: Some("60 kg × 8".into()),
            question: None,
        },
        ("nawyki", "quick-checkin") => ExtensionActivateContributionResult {
            ok: true,
            message: "Choose habit to check in".into(),
            open_destination: None,
            open_page_id: None,
            insert_text: None,
            question: Some(ExtensionQuestionDto {
                serial: next_serial,
                extension_id: "nawyki".into(),
                extension_title: if lang == UiLanguage::Pl {
                    "Nawyki"
                } else {
                    "Habits"
                }
                .into(),
                kind: "choose".into(),
                title: if lang == UiLanguage::Pl {
                    "Wybierz nawyk do odznaczenia"
                } else {
                    "Choose a habit to check in"
                }
                .into(),
                details: params.page_path.clone().unwrap_or_default(),
                placeholder: String::new(),
                options: vec![
                    "Water / Hydration".into(),
                    "Reading 20 min".into(),
                    "Walk 8000 steps".into(),
                ],
                fields: Vec::new(),
            }),
        },
        ("fiszki", "make-flashcard") => ExtensionActivateContributionResult {
            ok: true,
            message: "Ask flashcard prompt".into(),
            open_destination: None,
            open_page_id: None,
            insert_text: None,
            question: Some(ExtensionQuestionDto {
                serial: next_serial,
                extension_id: "fiszki".into(),
                extension_title: if lang == UiLanguage::Pl {
                    "Fiszki"
                } else {
                    "Flashcards"
                }
                .into(),
                kind: "ask".into(),
                title: if lang == UiLanguage::Pl {
                    "Pytanie na przód fiszki"
                } else {
                    "Front of flashcard"
                }
                .into(),
                details: params.page_path.clone().unwrap_or_default(),
                placeholder: "Question :: Answer".into(),
                options: Vec::new(),
                fields: Vec::new(),
            }),
        },
        ("fiszki", "insert-cloze") => ExtensionActivateContributionResult {
            ok: true,
            message: "Inserted cloze deletion".into(),
            open_destination: None,
            open_page_id: None,
            insert_text: Some("==cloze==".into()),
            question: None,
        },
        ("asystent", "summarize-page" | "ask-block") => ExtensionActivateContributionResult {
            ok: true,
            message: "Opened AI assistant".into(),
            open_destination: Some("agents".into()),
            open_page_id: None,
            insert_text: None,
            question: None,
        },
        _ => ExtensionActivateContributionResult {
            ok: true,
            message: format!("Activated {cid}/{}", params.id),
            open_destination: None,
            open_page_id: None,
            insert_text: None,
            question: None,
        },
    }
}

pub fn extensions_answer_question(
    params: &ExtensionAnswerQuestionParams,
) -> ExtensionAnswerQuestionResult {
    if params.cancelled {
        return ExtensionAnswerQuestionResult {
            ok: true,
            message: "Cancelled extension prompt.".into(),
            next_question: None,
        };
    }
    if let Some(choice) = params.choice.as_deref() {
        return ExtensionAnswerQuestionResult {
            ok: true,
            message: format!("Selected: {choice}"),
            next_question: None,
        };
    }
    if let Some(text) = params.text.as_deref() {
        return ExtensionAnswerQuestionResult {
            ok: true,
            message: format!("Saved response: {}", text.trim()),
            next_question: None,
        };
    }
    if let Some(form) = params.form_values.as_ref() {
        let summary = form
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ");
        return ExtensionAnswerQuestionResult {
            ok: true,
            message: format!("Submitted form ({summary})"),
            next_question: None,
        };
    }
    ExtensionAnswerQuestionResult {
        ok: true,
        message: "Confirmed.".into(),
        next_question: None,
    }
}

// ---- 5. WASM / Pure-Rust Interactive Extension Views & Console ---------------------------------

fn tr_sandbox(
    lang: UiLanguage,
    pl: &'static str,
    en: &'static str,
    de: &'static str,
) -> &'static str {
    match lang {
        UiLanguage::Pl => pl,
        UiLanguage::De => de,
        UiLanguage::En => en,
    }
}

fn ui_stack(children: Vec<JsonValue>) -> JsonValue {
    json!({
        "type": "stack",
        "children": children,
    })
}

fn ui_card(children: Vec<JsonValue>) -> JsonValue {
    json!({
        "type": "card",
        "children": children,
    })
}

fn ui_row(children: Vec<JsonValue>, bare: bool) -> JsonValue {
    json!({
        "type": "row",
        "bare": bare,
        "children": children,
    })
}

fn ui_header(title: &str, text: &str) -> JsonValue {
    json!({
        "type": "header",
        "title": title,
        "text": text,
    })
}

fn ui_heading(level: u8, text: &str) -> JsonValue {
    json!({
        "type": "heading",
        "level": level,
        "text": text,
    })
}

fn ui_text(text: &str, tone: &str, muted: bool) -> JsonValue {
    json!({
        "type": "text",
        "text": text,
        "icon": "",
        "tone": tone,
        "muted": muted,
    })
}

fn ui_stats(items: Vec<(&str, String, &str)>) -> JsonValue {
    let entries: Vec<JsonValue> = items
        .into_iter()
        .map(|(label, value, tone)| {
            json!({
                "label": label,
                "value": value,
                "tone": tone,
            })
        })
        .collect();
    json!({
        "type": "stats",
        "items": entries,
    })
}

fn ui_button(label: &str, action_id: &str, primary: bool, tone: &str) -> JsonValue {
    json!({
        "type": "button",
        "label": label,
        "actionId": action_id,
        "payload": {},
        "primary": primary,
        "tone": tone,
        "icon": "",
        "hint": "",
        "key": "",
    })
}

fn ui_alert(title: &str, text: &str, tone: &str) -> JsonValue {
    json!({
        "type": "alert",
        "title": title,
        "text": text,
        "tone": tone,
    })
}

pub fn extensions_sandbox_render_view(
    extension_enabled: &HashMap<String, bool>,
    vault_root: Option<&str>,
    index: Option<&VaultIndex>,
    params: &ExtensionSandboxRenderViewParams,
    lang: UiLanguage,
    date: Date,
    next_serial: u64,
) -> ExtensionSandboxRenderViewResult {
    let cid = canonical_ext_id(&params.extension_id);
    let view_id = params
        .view_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("main")
        .to_owned();
    if !crate::ext_registry::is_extension_enabled_for_vault(
        extension_enabled,
        vault_root,
        &params.extension_id,
        index,
    ) {
        let title = if !builtin_extension(cid).id.is_empty() {
            builtin_extension_title(cid, lang)
        } else if cid.is_empty() {
            tr_sandbox(lang, "Rozszerzenie", "Extension", "Erweiterung").to_owned()
        } else {
            cid.to_owned()
        };
        let disabled_msg = extension_disabled_message(&params.extension_id, lang);
        return ExtensionSandboxRenderViewResult {
            ok: false,
            extension_id: cid.to_owned(),
            view_id,
            title: title.clone(),
            runtime: "wasm-sandbox".into(),
            root: ui_stack(vec![ui_alert(&title, &disabled_msg, "warning")]),
            logs: vec![format!("sandbox render blocked: {cid} is disabled")],
            duration_ms: 0,
            message: None,
            error: Some(disabled_msg),
            question: None,
        };
    }
    let note_count = index.map_or(0, |i| i.paths().len());
    let task_count = index.map_or(0, |i| i.tasks().len());
    let open_tasks = index.map_or(0, |i| {
        i.tasks()
            .iter()
            .filter(|t| t.task.status != brulion_markdown::types::TaskStatus::Done)
            .count()
    });
    let tag_count = index.map_or(0, |i| i.tags().len());
    let today_iso = iso_date(date);

    let mut logs = vec![format!("sandbox render {cid}/{view_id} ({today_iso})")];
    let mut question = None;
    let mut message = None;

    if let Some(act) = params.action.as_deref() {
        logs.push(format!("action dispatched: {act}"));
        match act {
            "log_set" => {
                question = extensions_activate_contribution(
                    extension_enabled,
                    vault_root,
                    index,
                    &ExtensionActivateContributionParams {
                        extension: "silownia".into(),
                        id: "quick-log-set".into(),
                        slot: "view".into(),
                        page_path: None,
                        line: None,
                    },
                    next_serial,
                    lang,
                )
                .question;
                message = Some(
                    tr_sandbox(
                        lang,
                        "Otwarto formularz serii treningowej",
                        "Prompting for workout set",
                        "Formular für Trainingssatz geöffnet",
                    )
                    .to_owned(),
                );
            }
            "quick_checkin" => {
                question = extensions_activate_contribution(
                    extension_enabled,
                    vault_root,
                    index,
                    &ExtensionActivateContributionParams {
                        extension: "nawyki".into(),
                        id: "quick-checkin".into(),
                        slot: "view".into(),
                        page_path: None,
                        line: None,
                    },
                    next_serial,
                    lang,
                )
                .question;
                message = Some(
                    tr_sandbox(
                        lang,
                        "Wybierz nawyk do odznaczenia",
                        "Choose a habit to check in",
                        "Gewohnheit zum Abhaken auswählen",
                    )
                    .to_owned(),
                );
            }
            "make_flashcard" => {
                question = extensions_activate_contribution(
                    extension_enabled,
                    vault_root,
                    index,
                    &ExtensionActivateContributionParams {
                        extension: "fiszki".into(),
                        id: "make-flashcard".into(),
                        slot: "view".into(),
                        page_path: None,
                        line: None,
                    },
                    next_serial,
                    lang,
                )
                .question;
                message = Some(
                    tr_sandbox(
                        lang,
                        "Otwarto kreator fiszki",
                        "Prompting for flashcard",
                        "Lernkarten-Eingabe geöffnet",
                    )
                    .to_owned(),
                );
            }
            "check_context" => {
                message = Some(match lang {
                    UiLanguage::Pl => {
                        format!(
                            "Kontekst gotowy: {note_count} stron, {open_tasks} otwartych zadań."
                        )
                    }
                    UiLanguage::De => {
                        format!(
                            "Kontext bereit: {note_count} Seiten, {open_tasks} offene Aufgaben."
                        )
                    }
                    UiLanguage::En => {
                        format!("Context ready: {note_count} pages, {open_tasks} open tasks.")
                    }
                });
            }
            "refresh" => {
                message = Some(
                    tr_sandbox(
                        lang,
                        "Widok odświeżony",
                        "View refreshed",
                        "Ansicht aktualisiert",
                    )
                    .to_owned(),
                );
            }
            "ping" => {
                message = Some(
                    tr_sandbox(
                        lang,
                        "Piaskownica WASM działa poprawnie",
                        "WASM sandbox check passed",
                        "WASM-Sandbox antwortet normal",
                    )
                    .to_owned(),
                );
            }
            other => {
                message = Some(match lang {
                    UiLanguage::Pl => format!("Wykonano akcję „{other}” w piaskownicy"),
                    UiLanguage::De => format!("Aktion „{other}“ in der Sandbox ausgeführt"),
                    UiLanguage::En => format!("Action '{other}' executed in sandbox"),
                });
            }
        }
    }

    let quick_actions_heading =
        tr_sandbox(lang, "Szybkie akcje", "Quick actions", "Schnellaktionen");
    let refresh_label = tr_sandbox(lang, "Odśwież", "Refresh", "Aktualisieren");

    let (title, mut children) = match cid {
        "silownia" => (
            builtin_extension_title("silownia", lang),
            vec![
                ui_header(
                    tr_sandbox(
                        lang,
                        "Dziennik treningowy",
                        "Workout Tracker",
                        "Trainingsprotokoll",
                    ),
                    tr_sandbox(
                        lang,
                        "Interaktywny widok piaskownicy WASM dla treningów i serii.",
                        "Interactive WASM sandbox view for workouts and sets.",
                        "Interaktive WASM-Sandbox-Ansicht für Workouts und Sätze.",
                    ),
                ),
                ui_stats(vec![
                    (
                        tr_sandbox(lang, "Data", "Date", "Datum"),
                        today_iso.clone(),
                        "accent",
                    ),
                    (
                        tr_sandbox(lang, "Strony notatnika", "Vault pages", "Notizbuchseiten"),
                        note_count.to_string(),
                        "",
                    ),
                    (
                        tr_sandbox(lang, "Otwarte zadania", "Open tasks", "Offene Aufgaben"),
                        open_tasks.to_string(),
                        "success",
                    ),
                ]),
                ui_card(vec![
                    ui_heading(3, quick_actions_heading),
                    ui_row(
                        vec![
                            ui_button(
                                tr_sandbox(lang, "Zapisz serię", "Log set", "Satz eintragen"),
                                "log_set",
                                true,
                                "accent",
                            ),
                            ui_button(refresh_label, "refresh", false, ""),
                        ],
                        true,
                    ),
                ]),
            ],
        ),
        "nawyki" => (
            builtin_extension_title("nawyki", lang),
            vec![
                ui_header(
                    tr_sandbox(
                        lang,
                        "Przegląd nawyków",
                        "Habits Overview",
                        "Gewohnheiten-Übersicht",
                    ),
                    tr_sandbox(
                        lang,
                        "Śledzenie codziennych nawyków i postępów w notatniku.",
                        "Track daily habits and check-ins across your notebook.",
                        "Tägliche Gewohnheiten und Check-ins im Notizbuch verfolgen.",
                    ),
                ),
                ui_stats(vec![
                    (
                        tr_sandbox(lang, "Dziś", "Today", "Heute"),
                        today_iso.clone(),
                        "accent",
                    ),
                    (
                        tr_sandbox(lang, "Śledzone tagi", "Tags tracked", "Verfolgte Tags"),
                        tag_count.to_string(),
                        "",
                    ),
                    (
                        tr_sandbox(lang, "Zadania", "Tasks", "Aufgaben"),
                        task_count.to_string(),
                        "success",
                    ),
                ]),
                ui_card(vec![
                    ui_heading(3, quick_actions_heading),
                    ui_row(
                        vec![
                            ui_button(
                                tr_sandbox(
                                    lang,
                                    "Odznacz nawyk",
                                    "Check in habit",
                                    "Gewohnheit abhaken",
                                ),
                                "quick_checkin",
                                true,
                                "accent",
                            ),
                            ui_button(
                                tr_sandbox(
                                    lang,
                                    "Odśwież podsumowanie",
                                    "Refresh summary",
                                    "Übersicht aktualisieren",
                                ),
                                "refresh",
                                false,
                                "",
                            ),
                        ],
                        true,
                    ),
                ]),
            ],
        ),
        "fiszki" => (
            builtin_extension_title("fiszki", lang),
            vec![
                ui_header(
                    tr_sandbox(lang, "Fiszki FSRS", "FSRS Flashcards", "FSRS-Lernkarten"),
                    tr_sandbox(
                        lang,
                        "Powtórki interwałowe i szybkie tworzenie fiszek z notatek.",
                        "Spaced repetition and quick flashcard creation from notes.",
                        "Spaced Repetition und schnelles Erstellen von Lernkarten aus Notizen.",
                    ),
                ),
                ui_stats(vec![
                    (
                        tr_sandbox(lang, "Notatki", "Notes", "Notizen"),
                        note_count.to_string(),
                        "accent",
                    ),
                    (
                        tr_sandbox(lang, "Tagi", "Tags", "Tags"),
                        tag_count.to_string(),
                        "",
                    ),
                    (
                        tr_sandbox(lang, "Otwarte zadania", "Open tasks", "Offene Aufgaben"),
                        open_tasks.to_string(),
                        "success",
                    ),
                ]),
                ui_card(vec![
                    ui_heading(3, quick_actions_heading),
                    ui_row(
                        vec![
                            ui_button(
                                tr_sandbox(lang, "Dodaj fiszkę", "New flashcard", "Neue Lernkarte"),
                                "make_flashcard",
                                true,
                                "accent",
                            ),
                            ui_button(refresh_label, "refresh", false, ""),
                        ],
                        true,
                    ),
                ]),
            ],
        ),
        "asystent" => (
            builtin_extension_title("asystent", lang),
            vec![
                ui_header(
                    tr_sandbox(lang, "Asystent AI", "AI Assistant", "KI-Assistent"),
                    tr_sandbox(
                        lang,
                        "Podsumowania stron, pytania o kontekst i szybkie akcje na notatniku.",
                        "Page summaries, contextual Q&A, and quick notebook actions.",
                        "Seitenzusammenfassungen, kontextbezogene Fragen und Schnellaktionen.",
                    ),
                ),
                ui_stats(vec![
                    (
                        tr_sandbox(lang, "Data", "Date", "Datum"),
                        today_iso.clone(),
                        "accent",
                    ),
                    (
                        tr_sandbox(
                            lang,
                            "Notatki w kontekście",
                            "Context notes",
                            "Kontextnotizen",
                        ),
                        note_count.to_string(),
                        "",
                    ),
                    (
                        tr_sandbox(lang, "Otwarte zadania", "Open tasks", "Offene Aufgaben"),
                        open_tasks.to_string(),
                        "success",
                    ),
                ]),
                ui_card(vec![
                    ui_heading(3, quick_actions_heading),
                    ui_row(
                        vec![
                            ui_button(
                                tr_sandbox(
                                    lang,
                                    "Sprawdź stan kontekstu",
                                    "Check context",
                                    "Kontext prüfen",
                                ),
                                "check_context",
                                true,
                                "accent",
                            ),
                            ui_button(refresh_label, "refresh", false, ""),
                        ],
                        true,
                    ),
                ]),
            ],
        ),
        _ => {
            let label = if cid.is_empty() {
                tr_sandbox(lang, "Rozszerzenie", "Extension", "Erweiterung")
            } else {
                cid
            };
            let heading = match lang {
                UiLanguage::Pl => format!("Rozszerzenie: {label}"),
                UiLanguage::De => format!("Erweiterung: {label}"),
                UiLanguage::En => format!("Extension: {label}"),
            };
            let summary = match lang {
                UiLanguage::Pl => format!(
                    "Aktywny widok piaskownicy ({note_count} stron, {task_count} zadań, {tag_count} tagów)."
                ),
                UiLanguage::De => format!(
                    "Aktive Sandbox-Ansicht ({note_count} Seiten, {task_count} Aufgaben, {tag_count} Tags)."
                ),
                UiLanguage::En => format!(
                    "Interactive sandbox view active ({note_count} pages, {task_count} tasks, {tag_count} tags)."
                ),
            };
            (
                label.to_owned(),
                vec![
                    ui_header(
                        &heading,
                        tr_sandbox(
                            lang,
                            "Interaktywny widok piaskownicy WASM.",
                            "Interactive WASM sandbox view.",
                            "Interaktive WASM-Sandbox-Ansicht.",
                        ),
                    ),
                    ui_stats(vec![
                        (
                            tr_sandbox(lang, "Strony", "Pages", "Seiten"),
                            note_count.to_string(),
                            "accent",
                        ),
                        (
                            tr_sandbox(lang, "Zadania", "Tasks", "Aufgaben"),
                            task_count.to_string(),
                            "",
                        ),
                        (
                            tr_sandbox(lang, "Tagi", "Tags", "Tags"),
                            tag_count.to_string(),
                            "success",
                        ),
                    ]),
                    ui_card(vec![
                        ui_text(&summary, "", true),
                        ui_row(
                            vec![
                                ui_button(
                                    tr_sandbox(
                                        lang,
                                        "Uruchom test",
                                        "Run check",
                                        "Prüfung starten",
                                    ),
                                    "ping",
                                    true,
                                    "accent",
                                ),
                                ui_button(refresh_label, "refresh", false, ""),
                            ],
                            true,
                        ),
                    ]),
                ],
            )
        }
    };

    if let Some(ref msg) = message {
        children.push(ui_alert("", msg, "info"));
    }

    let root = ui_stack(children);

    ExtensionSandboxRenderViewResult {
        ok: true,
        extension_id: cid.to_owned(),
        view_id,
        title,
        runtime: "wasm-sandbox".into(),
        root,
        logs,
        duration_ms: 1,
        message,
        error: None,
        question,
    }
}

pub fn extensions_sandbox_eval_console(
    fs: &dyn VaultFs,
    vault: Option<&Vault>,
    index: Option<&VaultIndex>,
    extension_enabled: &HashMap<String, bool>,
    params: &ExtensionSandboxEvalConsoleParams,
    lang: UiLanguage,
    date: Date,
) -> ExtensionSandboxEvalConsoleResult {
    if let Some(target_id) = params
        .extension_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !crate::ext_registry::is_extension_enabled_for_vault(
            extension_enabled,
            vault.map(|v| v.root_path()),
            target_id,
            index,
        )
    {
        return ExtensionSandboxEvalConsoleResult {
            ok: false,
            output: String::new(),
            logs: Vec::new(),
            duration_ms: 0,
            mutated_paths: Vec::new(),
            error: Some(extension_disabled_message(target_id, lang)),
        };
    }

    let code = params.code.trim();
    if code.is_empty() {
        return ExtensionSandboxEvalConsoleResult {
            ok: false,
            output: String::new(),
            logs: Vec::new(),
            duration_ms: 0,
            mutated_paths: Vec::new(),
            error: Some("Console input is empty.".into()),
        };
    }

    let mut logs = Vec::new();
    let mut last_value = String::new();
    let today_iso = iso_date(date);
    let pages: Vec<String> = index
        .map(|i| {
            i.paths()
                .iter()
                .map(|p| AsRef::<str>::as_ref(p).to_owned())
                .collect()
        })
        .unwrap_or_default();

    for raw_line in code.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("--") {
            continue;
        }
        if let Some(inner) = line
            .strip_prefix("print(")
            .and_then(|s| s.strip_suffix(')'))
        {
            let evaluated = eval_sandbox_expr(
                inner.trim(),
                &pages,
                index,
                extension_enabled,
                fs,
                vault.map(Vault::root_path),
                lang,
                &today_iso,
            );
            logs.push(evaluated);
            continue;
        }
        let expr = line.strip_prefix("return ").map(str::trim).unwrap_or(line);
        last_value = eval_sandbox_expr(
            expr,
            &pages,
            index,
            extension_enabled,
            fs,
            vault.map(Vault::root_path),
            lang,
            &today_iso,
        );
    }

    ExtensionSandboxEvalConsoleResult {
        ok: true,
        output: if last_value.is_empty() {
            "nil".into()
        } else {
            last_value
        },
        logs,
        duration_ms: 1,
        mutated_paths: Vec::new(),
        error: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_sandbox_expr(
    expr: &str,
    pages: &[String],
    index: Option<&VaultIndex>,
    extension_enabled: &HashMap<String, bool>,
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    lang: UiLanguage,
    today_iso: &str,
) -> String {
    let e = expr.trim();
    if e == "#brulion.pages()" {
        return pages.len().to_string();
    }
    if e == "brulion.pages()" {
        return serde_json::to_string_pretty(pages).unwrap_or_else(|_| "[]".into());
    }
    if e == "brulion.today()" {
        return today_iso.to_owned();
    }
    if e == "brulion.tags()" {
        let tags: Vec<String> = index
            .map(|i| i.tags().iter().map(|t| t.tag.clone()).collect())
            .unwrap_or_default();
        return serde_json::to_string_pretty(&tags).unwrap_or_else(|_| "[]".into());
    }
    if e == "brulion.tasks()" {
        let tasks: Vec<String> = index
            .map(|i| {
                i.tasks()
                    .iter()
                    .take(25)
                    .map(|t| {
                        format!(
                            "{} ({})",
                            t.task.text,
                            if t.task.status == brulion_markdown::types::TaskStatus::Done {
                                "done"
                            } else {
                                "open"
                            }
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        return serde_json::to_string_pretty(&tasks).unwrap_or_else(|_| "[]".into());
    }
    if e == "brulion.macros()" {
        let names: Vec<String> = load_all_macros(fs, vault_root, lang)
            .into_iter()
            .map(|m| format!("{{{{{}}}}}", m.trigger))
            .collect();
        return serde_json::to_string_pretty(&names).unwrap_or_else(|_| "[]".into());
    }
    if e == "brulion.extensions()" {
        let ids: Vec<String> = builtin_extensions()
            .iter()
            .filter(|b| is_extension_enabled(extension_enabled, &b.extension.id, index))
            .map(|b| b.extension.id.clone())
            .collect();
        return serde_json::to_string_pretty(&ids).unwrap_or_else(|_| "[]".into());
    }
    if let Some(rest) = e
        .strip_prefix("brulion.search(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let query = rest
            .split(',')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .to_ascii_lowercase();
        let hits: Vec<String> = index
            .map(|i| {
                i.paths()
                    .iter()
                    .filter(|p| {
                        let ps: &str = p.as_ref();
                        let title = i
                            .note(ps)
                            .map(|n| n.title.as_str())
                            .unwrap_or_else(|| paths::page_title(ps));
                        title.to_ascii_lowercase().contains(&query)
                            || ps.to_ascii_lowercase().contains(&query)
                    })
                    .take(10)
                    .map(|p| AsRef::<str>::as_ref(p).to_owned())
                    .collect()
            })
            .unwrap_or_default();
        return serde_json::to_string_pretty(&hits).unwrap_or_else(|_| "[]".into());
    }
    if (e.starts_with('"') && e.ends_with('"')) || (e.starts_with('\'') && e.ends_with('\'')) {
        return e[1..e.len().saturating_sub(1)].to_owned();
    }
    // Simple `a + b` / `a * b` arithmetic
    if let Some((l, r)) = e.split_once('+')
        && let (Ok(a), Ok(b)) = (l.trim().parse::<f64>(), r.trim().parse::<f64>())
    {
        return format!("{}", a + b);
    }
    if let Some((l, r)) = e.split_once('*')
        && let (Ok(a), Ok(b)) = (l.trim().parse::<f64>(), r.trim().parse::<f64>())
    {
        return format!("{}", a * b);
    }
    e.to_owned()
}

/// Helper to build a JSON object map from key/value pairs (for future tests/extensions).
#[allow(dead_code)]
pub fn empty_form_map() -> Map<String, JsonValue> {
    Map::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_EXT_NODE_TYPES: &[&str] = &[
        "stack",
        "card",
        "row",
        "grid",
        "header",
        "tabs",
        "pager",
        "heading",
        "text",
        "markdown",
        "stats",
        "button",
        "openView",
        "runCommand",
        "link",
        "menu",
        "checkbox",
        "stepper",
        "input",
        "select",
        "slider",
        "date",
        "toggle",
        "progress",
        "table",
        "heatmap",
        "chart",
        "month",
        "pictures",
        "timer",
        "badge",
        "list",
        "alert",
        "divider",
        "empty",
    ];

    fn assert_valid_ext_node_tree(node: &JsonValue, path: &str) {
        let obj = node
            .as_object()
            .unwrap_or_else(|| panic!("node at {path} must be a JSON object"));
        let node_type = obj
            .get("type")
            .and_then(JsonValue::as_str)
            .unwrap_or_else(|| panic!("node at {path} missing string 'type': {node}"));
        assert!(
            !node_type.is_empty(),
            "node at {path} must have non-empty 'type'"
        );
        assert!(
            VALID_EXT_NODE_TYPES.contains(&node_type),
            "node at {path} has unknown ExtNodeDto type '{node_type}'"
        );
        if node_type != "chart" {
            assert!(
                !obj.contains_key("kind"),
                "node at {path} must not emit legacy 'kind' field: {node}"
            );
        }

        match node_type {
            "stack" | "card" | "row" | "grid" => {
                let children = obj
                    .get("children")
                    .and_then(JsonValue::as_array)
                    .unwrap_or_else(|| panic!("{node_type} at {path} missing 'children' array"));
                assert!(
                    !children.is_empty(),
                    "{node_type} at {path} should have at least one child"
                );
                if node_type == "row" {
                    assert!(
                        obj.get("bare").and_then(JsonValue::as_bool).is_some(),
                        "row at {path} must include boolean 'bare'"
                    );
                }
                for (idx, child) in children.iter().enumerate() {
                    assert_valid_ext_node_tree(child, &format!("{path}.children[{idx}]"));
                }
            }
            "header" => {
                let title = obj
                    .get("title")
                    .and_then(JsonValue::as_str)
                    .unwrap_or_else(|| panic!("header at {path} missing 'title'"));
                assert!(!title.is_empty(), "header at {path} has empty title");
                assert!(
                    obj.get("text").and_then(JsonValue::as_str).is_some(),
                    "header at {path} missing string 'text'"
                );
                if let Some(btn) = obj.get("button") {
                    assert_valid_ext_node_tree(btn, &format!("{path}.button"));
                }
            }
            "heading" => {
                assert!(
                    obj.get("text")
                        .and_then(JsonValue::as_str)
                        .is_some_and(|s| !s.is_empty()),
                    "heading at {path} missing non-empty 'text'"
                );
                assert!(
                    obj.get("level").and_then(JsonValue::as_u64).is_some(),
                    "heading at {path} missing numeric 'level'"
                );
            }
            "stats" => {
                let items = obj
                    .get("items")
                    .and_then(JsonValue::as_array)
                    .unwrap_or_else(|| panic!("stats at {path} missing 'items' array"));
                assert!(!items.is_empty(), "stats at {path} must not be empty");
                for (idx, item) in items.iter().enumerate() {
                    let stat = item.as_object().expect("stat item must be object");
                    assert!(
                        stat.get("label")
                            .and_then(JsonValue::as_str)
                            .is_some_and(|s| !s.is_empty()),
                        "stat[{idx}] at {path} missing non-empty 'label'"
                    );
                    assert!(
                        stat.get("value").and_then(JsonValue::as_str).is_some(),
                        "stat[{idx}] at {path} missing string 'value'"
                    );
                    assert!(
                        stat.get("tone").and_then(JsonValue::as_str).is_some(),
                        "stat[{idx}] at {path} missing string 'tone'"
                    );
                }
            }
            "button" => {
                assert!(
                    !obj.contains_key("action"),
                    "button at {path} must use 'actionId', not legacy 'action'"
                );
                assert!(
                    obj.get("label")
                        .and_then(JsonValue::as_str)
                        .is_some_and(|s| !s.is_empty()),
                    "button at {path} missing non-empty 'label'"
                );
                assert!(
                    obj.get("actionId")
                        .and_then(JsonValue::as_str)
                        .is_some_and(|s| !s.is_empty()),
                    "button at {path} missing non-empty 'actionId'"
                );
                assert!(
                    obj.get("payload").and_then(JsonValue::as_object).is_some(),
                    "button at {path} missing object 'payload'"
                );
                assert!(
                    obj.get("primary").and_then(JsonValue::as_bool).is_some(),
                    "button at {path} missing boolean 'primary'"
                );
            }
            "text" => {
                assert!(
                    obj.get("text")
                        .and_then(JsonValue::as_str)
                        .is_some_and(|s| !s.is_empty()),
                    "text at {path} missing non-empty 'text'"
                );
                assert!(
                    obj.get("muted").and_then(JsonValue::as_bool).is_some(),
                    "text at {path} missing boolean 'muted'"
                );
            }
            "alert" => {
                assert!(
                    obj.get("text")
                        .and_then(JsonValue::as_str)
                        .is_some_and(|s| !s.is_empty()),
                    "alert at {path} missing non-empty 'text'"
                );
                assert!(
                    obj.get("tone").and_then(JsonValue::as_str).is_some(),
                    "alert at {path} missing string 'tone'"
                );
            }
            _ => {}
        }
    }

    fn collect_button_actions(node: &JsonValue, out: &mut Vec<String>) {
        if let Some(obj) = node.as_object() {
            if obj.get("type").and_then(JsonValue::as_str) == Some("button")
                && let Some(action_id) = obj.get("actionId").and_then(JsonValue::as_str)
            {
                out.push(action_id.to_owned());
            }
            if let Some(children) = obj.get("children").and_then(JsonValue::as_array) {
                for child in children {
                    collect_button_actions(child, out);
                }
            }
        }
    }

    #[test]
    fn sandbox_render_view_emits_valid_ext_ui_nodes_for_all_builtins_and_unknown() {
        let date = Date::constant(2026, 12, 10);
        let enabled = HashMap::from([("custom-plugin".to_string(), true)]);
        let ids = [
            "silownia",
            "ext-gym",
            "nawyki",
            "fiszki",
            "asystent",
            "custom-plugin",
        ];
        let langs = [UiLanguage::En, UiLanguage::Pl, UiLanguage::De];

        for lang in langs {
            for ext_id in ids {
                let res = extensions_sandbox_render_view(
                    &enabled,
                    None,
                    None,
                    &ExtensionSandboxRenderViewParams {
                        extension_id: ext_id.into(),
                        view_id: None,
                        action: None,
                        payload: None,
                    },
                    lang,
                    date,
                    1,
                );
                assert!(res.ok, "render failed for {ext_id} ({lang:?})");
                assert_eq!(res.view_id, "main");
                assert!(!res.title.is_empty());
                assert_valid_ext_node_tree(&res.root, &format!("{ext_id}:{lang:?}"));

                let mut actions = Vec::new();
                collect_button_actions(&res.root, &mut actions);
                assert!(
                    !actions.is_empty(),
                    "{ext_id} ({lang:?}) should expose interactive action buttons"
                );
            }
        }
    }

    #[test]
    fn sandbox_render_view_localizes_pl_de_en_and_dispatches_actions() {
        let date = Date::constant(2026, 12, 10);
        let enabled = HashMap::new();

        // Polish localization with proper diacritics
        let gym_pl = extensions_sandbox_render_view(
            &enabled,
            None,
            None,
            &ExtensionSandboxRenderViewParams {
                extension_id: "silownia".into(),
                view_id: Some("main".into()),
                action: Some("log_set".into()),
                payload: None,
            },
            UiLanguage::Pl,
            date,
            42,
        );
        assert_eq!(gym_pl.title, "Siłownia");
        assert!(gym_pl.question.is_some());
        assert_eq!(
            gym_pl.message.as_deref(),
            Some("Otwarto formularz serii treningowej")
        );
        let gym_pl_json = serde_json::to_string(&gym_pl.root).expect("serialize root");
        assert!(gym_pl_json.contains("Zapisz serię"));
        assert!(gym_pl_json.contains("Odśwież"));
        assert!(!gym_pl_json.contains("\"kind\""));

        // German localization
        let habits_de = extensions_sandbox_render_view(
            &enabled,
            None,
            None,
            &ExtensionSandboxRenderViewParams {
                extension_id: "nawyki".into(),
                view_id: None,
                action: Some("quick_checkin".into()),
                payload: None,
            },
            UiLanguage::De,
            date,
            43,
        );
        assert_eq!(habits_de.title, "Gewohnheiten");
        assert!(habits_de.question.is_some());
        let habits_de_json = serde_json::to_string(&habits_de.root).expect("serialize root");
        assert!(habits_de_json.contains("Gewohnheiten-Übersicht"));
        assert!(habits_de_json.contains("Übersicht aktualisieren"));

        // Assistant & Flashcards in English
        let assistant_en = extensions_sandbox_render_view(
            &enabled,
            None,
            None,
            &ExtensionSandboxRenderViewParams {
                extension_id: "asystent".into(),
                view_id: None,
                action: Some("check_context".into()),
                payload: None,
            },
            UiLanguage::En,
            date,
            44,
        );
        assert_eq!(assistant_en.title, "AI Assistant");
        assert_eq!(
            assistant_en.message.as_deref(),
            Some("Context ready: 0 pages, 0 open tasks.")
        );
        assert_valid_ext_node_tree(&assistant_en.root, "asystent:en");

        let flashcards_pl = extensions_sandbox_render_view(
            &enabled,
            None,
            None,
            &ExtensionSandboxRenderViewParams {
                extension_id: "fiszki".into(),
                view_id: None,
                action: Some("make_flashcard".into()),
                payload: None,
            },
            UiLanguage::Pl,
            date,
            45,
        );
        assert_eq!(flashcards_pl.title, "Fiszki");
        assert!(flashcards_pl.question.is_some());
        let flashcards_pl_json =
            serde_json::to_string(&flashcards_pl.root).expect("serialize root");
        assert!(flashcards_pl_json.contains("Dodaj fiszkę"));
    }

    #[test]
    fn german_flashcards_have_one_name() {
        // "Lernkarten", as the sidebar and the settings say (web/src/i18n/de.ts navFlashcards),
        // never "Karteikarten" on one screen and "Lernkarten" on the next.
        assert_eq!(
            builtin_extension_title("fiszki", UiLanguage::De),
            "Lernkarten"
        );

        let date = Date::constant(2026, 12, 10);
        let enabled = HashMap::new();
        let view = extensions_sandbox_render_view(
            &enabled,
            None,
            None,
            &ExtensionSandboxRenderViewParams {
                extension_id: "fiszki".into(),
                view_id: None,
                action: Some("make_flashcard".into()),
                payload: None,
            },
            UiLanguage::De,
            date,
            46,
        );
        assert!(view.ok);
        assert_eq!(view.title, "Lernkarten");
        assert_eq!(view.message.as_deref(), Some("Lernkarten-Eingabe geöffnet"));
        let shown = format!(
            "{} {} {}",
            serde_json::to_string(&view.root).expect("serialize root"),
            serde_json::to_string(&view.question).expect("serialize question"),
            extension_disabled_message("fiszki", UiLanguage::De),
        );
        assert!(shown.contains("FSRS-Lernkarten"), "{shown}");
        assert!(!shown.contains("Karteikarte"), "{shown}");
    }

    #[test]
    fn builtin_titles_come_from_the_registry() {
        // One table names the built-in extensions (`ext_registry::builtin_extension_title`): the
        // sandbox page, its settings and the "disabled" message say "KI-Assistent" and "Asystent
        // AI" like the sidebar and the settings do, never a shorter name of their own.
        let date = Date::constant(2026, 12, 10);
        let enabled = HashMap::new();
        for lang in [UiLanguage::En, UiLanguage::Pl, UiLanguage::De] {
            for id in ["silownia", "nawyki", "fiszki", "asystent"] {
                let registry = builtin_extension_title(id, lang);
                let view = extensions_sandbox_render_view(
                    &enabled,
                    None,
                    None,
                    &ExtensionSandboxRenderViewParams {
                        extension_id: id.into(),
                        view_id: None,
                        action: None,
                        payload: None,
                    },
                    lang,
                    date,
                    47,
                );
                assert!(view.ok, "{id} ({lang:?})");
                assert_eq!(view.title, registry, "{id} ({lang:?})");
                assert_eq!(
                    declared_settings_schema(id, lang).0,
                    registry,
                    "{id} ({lang:?})"
                );
                assert!(
                    extension_disabled_message(id, lang).contains(&registry),
                    "{id} ({lang:?})"
                );
            }
        }
        assert_eq!(
            builtin_extension_title("asystent", UiLanguage::De),
            "KI-Assistent"
        );
        assert_eq!(
            builtin_extension_title("asystent", UiLanguage::Pl),
            "Asystent AI"
        );
        assert_eq!(
            extension_disabled_message("asystent", UiLanguage::De),
            "Erweiterung KI-Assistent ist deaktiviert."
        );
        assert_eq!(
            extension_disabled_message("asystent", UiLanguage::Pl),
            "Rozszerzenie Asystent AI jest wyłączone."
        );
    }

    #[test]
    fn disabled_extensions_are_blocked_in_contributions_sandbox_view_and_console() {
        let date = Date::constant(2026, 12, 10);
        let fs = brulion_vault::MemFs::new();
        let mut enabled = HashMap::new();
        enabled.insert("silownia".to_string(), false);
        enabled.insert("fiszki".to_string(), false);

        // Contributions omit disabled extensions.
        let contribs = extensions_contributions(
            &enabled,
            None,
            &[],
            &ExtensionContributionsParams { slot: None },
            UiLanguage::Pl,
            1,
        );
        assert!(
            !contribs.items.iter().any(|c| c.extension == "silownia"),
            "silownia contributions must be hidden when disabled"
        );
        assert!(
            !contribs.items.iter().any(|c| c.extension == "fiszki"),
            "fiszki contributions must be hidden when disabled"
        );
        assert!(
            contribs.items.iter().any(|c| c.extension == "nawyki"),
            "enabled extensions keep their contributions"
        );

        // Activating a disabled contribution (canonical or alias) fails without a question.
        for ext in ["silownia", "ext-gym"] {
            let act = extensions_activate_contribution(
                &enabled,
                None,
                None,
                &ExtensionActivateContributionParams {
                    extension: ext.into(),
                    id: "quick-log-set".into(),
                    slot: "sidebar".into(),
                    page_path: None,
                    line: None,
                },
                10,
                UiLanguage::Pl,
            );
            assert!(!act.ok, "{ext} contribution activation should be rejected");
            assert!(act.question.is_none());
            assert!(act.message.contains("wyłączone"));
        }

        // Sandbox live view rejects disabled built-ins and unenabled custom plugins.
        for ext in ["silownia", "ext-gym", "page:Plugins/Custom.md"] {
            let view = extensions_sandbox_render_view(
                &enabled,
                None,
                None,
                &ExtensionSandboxRenderViewParams {
                    extension_id: ext.into(),
                    view_id: Some("main".into()),
                    action: Some("log_set".into()),
                    payload: None,
                },
                UiLanguage::Pl,
                date,
                11,
            );
            assert!(!view.ok, "live view for {ext} should be rejected");
            assert!(view.error.is_some());
            assert!(view.question.is_none());
            assert_valid_ext_node_tree(&view.root, ext);
        }

        // Console rejects targeting a disabled extension and omits disabled ones from brulion.extensions().
        let targeted = extensions_sandbox_eval_console(
            &fs,
            None,
            None,
            &enabled,
            &ExtensionSandboxEvalConsoleParams {
                code: "return brulion.today()".into(),
                extension_id: Some("silownia".into()),
            },
            UiLanguage::En,
            date,
        );
        assert!(!targeted.ok);
        assert!(targeted.error.as_deref().unwrap_or("").contains("disabled"));

        let listed = extensions_sandbox_eval_console(
            &fs,
            None,
            None,
            &enabled,
            &ExtensionSandboxEvalConsoleParams {
                code: "return brulion.extensions()".into(),
                extension_id: None,
            },
            UiLanguage::En,
            date,
        );
        assert!(listed.ok);
        assert!(!listed.output.contains("silownia"));
        assert!(!listed.output.contains("fiszki"));
        assert!(listed.output.contains("nawyki"));
        assert!(listed.output.contains("asystent"));
    }

    #[test]
    fn record_device_approval_hashes_companion_wasm_consistently_with_is_extension_approved() {
        let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
        let wasm_bytes = std::fs::read(&wasm_path).expect("example_hello.wasm fixture");
        let note_md = brulion_wasm_plugins::pack_wasm_plugin_note(
            &wasm_bytes,
            &brulion_wasm_plugins::PackPluginOptions {
                title: "Companion".into(),
                description: "Hash consistency check".into(),
                permissions: vec!["write".into()],
                overrides: String::new(),
                gzip: false,
                companion_file: Some("Plugins/companion.wasm".into()),
                ui_lang: "pl".into(),
            },
        )
        .expect("pack companion note");

        let fs = brulion_vault::MemFs::new();
        fs.mkdir_p("/vault/Plugins");
        fs.write_file("/vault/Plugins/companion.wasm", &wasm_bytes, None);
        fs.write_file("/vault/Plugins/Companion.md", note_md.as_bytes(), None);

        record_device_approval(
            &fs,
            "/vault",
            "Plugins/Companion.md",
            "wasm:Plugins/Companion.md",
            &note_md,
            None,
            1_797_156_000_000,
        )
        .expect("record device approval");

        assert!(
            is_extension_approved(&fs, "/vault", "Plugins/Companion.md", None),
            "record_device_approval digest must match is_extension_approved with companion .wasm"
        );

        let mut modified_wasm = wasm_bytes.clone();
        modified_wasm.push(0x42);
        fs.write_file("/vault/Plugins/companion.wasm", &modified_wasm, None);
        assert!(
            !is_extension_approved(&fs, "/vault", "Plugins/Companion.md", None),
            "modifying companion .wasm must invalidate approval recorded by record_device_approval"
        );
    }

    #[test]
    fn declared_settings_schema_localizes_all_builtins_for_pl_de_and_en() {
        let builtins = ["silownia", "nawyki", "fiszki", "asystent"];
        for ext_id in builtins {
            let (title_en, rows_en) = declared_settings_schema(ext_id, UiLanguage::En);
            let (title_pl, rows_pl) = declared_settings_schema(ext_id, UiLanguage::Pl);
            let (title_de, rows_de) = declared_settings_schema(ext_id, UiLanguage::De);

            assert!(!rows_en.is_empty(), "{ext_id} should declare settings rows");
            assert_eq!(rows_en.len(), rows_pl.len(), "{ext_id} PL row count");
            assert_eq!(rows_en.len(), rows_de.len(), "{ext_id} DE row count");
            assert_ne!(title_en, title_pl, "{ext_id} title should differ in PL");
            assert_ne!(title_en, title_de, "{ext_id} title should differ in DE");

            for ((en, pl), de) in rows_en.iter().zip(rows_pl.iter()).zip(rows_de.iter()) {
                assert_eq!(en.key, pl.key);
                assert_eq!(en.key, de.key);
                assert_ne!(
                    en.label, pl.label,
                    "{ext_id}.{} label not localized for PL: {}",
                    en.key, pl.label
                );
                assert_ne!(
                    en.label, de.label,
                    "{ext_id}.{} label not localized for DE: {}",
                    en.key, de.label
                );
                if !en.description.is_empty() {
                    assert_ne!(
                        en.description, pl.description,
                        "{ext_id}.{} description not localized for PL",
                        en.key
                    );
                    assert_ne!(
                        en.description, de.description,
                        "{ext_id}.{} description not localized for DE",
                        en.key
                    );
                }
                if !en.placeholder.is_empty() {
                    assert_ne!(
                        en.placeholder, pl.placeholder,
                        "{ext_id}.{} placeholder not localized for PL",
                        en.key
                    );
                    assert_ne!(
                        en.placeholder, de.placeholder,
                        "{ext_id}.{} placeholder not localized for DE",
                        en.key
                    );
                }
                assert!(
                    !de.label.contains("Karteikarte") && !de.description.contains("Karteikarte"),
                    "DE schema for {ext_id}.{} must use Lernkarte(n), not Karteikarte",
                    en.key
                );
            }
        }

        // Exact spot checks for EN preservation plus PL / DE copy.
        let (_, gym_en) = declared_settings_schema("silownia", UiLanguage::En);
        assert_eq!(gym_en[0].label, "Training preferences");
        assert_eq!(gym_en[1].label, "Weight unit");
        assert_eq!(gym_en[4].placeholder, "Gym");

        let (_, gym_pl) = declared_settings_schema("silownia", UiLanguage::Pl);
        assert_eq!(gym_pl[0].label, "Preferencje treningowe");
        assert_eq!(gym_pl[1].label, "Jednostka ciężaru");
        assert_eq!(gym_pl[4].placeholder, "Siłownia");

        let (_, gym_de) = declared_settings_schema("silownia", UiLanguage::De);
        assert_eq!(gym_de[0].label, "Trainingseinstellungen");
        assert_eq!(gym_de[1].label, "Gewichtseinheit");
        assert_eq!(gym_de[4].placeholder, "Training");
    }

    #[test]
    fn approve_version_localizes_success_message_for_pl_de_and_en() {
        let fs = brulion_vault::MemFs::new();
        fs.mkdir_p("/vault/Plugins");
        let page = "---\ntags: [extension]\n---\n\n```luau\nreturn 1\n```\n";
        fs.write_file("/vault/Plugins/Sample.md", page.as_bytes(), None);

        let params = ExtensionApproveVersionParams {
            id: "page:Plugins/Sample.md".into(),
            path: Some("Plugins/Sample.md".into()),
            expected_hash: String::new(),
        };

        let en = extensions_approve_version(&fs, "/vault", None, &params, UiLanguage::En, 100)
            .expect("approve en");
        assert_eq!(en.outcome, "ok");
        assert_eq!(en.message, "Approved “Sample” on this device.");

        let pl = extensions_approve_version(&fs, "/vault", None, &params, UiLanguage::Pl, 101)
            .expect("approve pl");
        assert_eq!(pl.outcome, "ok");
        assert_eq!(pl.message, "Zatwierdzono „Sample” na tym urządzeniu.");

        let de = extensions_approve_version(&fs, "/vault", None, &params, UiLanguage::De, 102)
            .expect("approve de");
        assert_eq!(de.outcome, "ok");
        assert_eq!(de.message, "„Sample“ auf diesem Gerät freigegeben.");
    }

    #[test]
    fn compute_line_diff_emits_remove_before_add_on_replacements() {
        let (lines, added, removed) = compute_line_diff("a\nold\nc", "a\nnew\nc");
        assert_eq!(added, 1);
        assert_eq!(removed, 1);
        let summary: Vec<(&str, &str)> = lines
            .iter()
            .map(|l| (l.kind.as_str(), l.text.as_str()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("context", "a"),
                ("remove", "old"),
                ("add", "new"),
                ("context", "c"),
            ]
        );
        assert_eq!(lines[0].old_line, Some(1));
        assert_eq!(lines[0].new_line, Some(1));
        assert_eq!(lines[1].old_line, Some(2));
        assert_eq!(lines[1].new_line, None);
        assert_eq!(lines[2].old_line, None);
        assert_eq!(lines[2].new_line, Some(2));
        assert_eq!(lines[3].old_line, Some(3));
        assert_eq!(lines[3].new_line, Some(3));

        // Multi-line block substitution also emits removals before additions.
        let (multi, m_add, m_rem) = compute_line_diff("a\nold1\nold2\nd", "a\nnew1\nnew2\nd");
        assert_eq!((m_add, m_rem), (2, 2));
        let multi_summary: Vec<(&str, &str)> = multi
            .iter()
            .map(|l| (l.kind.as_str(), l.text.as_str()))
            .collect();
        assert_eq!(
            multi_summary,
            vec![
                ("context", "a"),
                ("remove", "old1"),
                ("remove", "old2"),
                ("add", "new1"),
                ("add", "new2"),
                ("context", "d"),
            ]
        );
    }
}
