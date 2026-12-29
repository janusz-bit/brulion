//! Milestone 9B pure-Rust User Macros & Plugin/Extension UX runtime shared across Desktop,
//! Android, and WebAssembly (`src-wasm`).
//!
//! Zero `unsafe`, zero `std::fs`, zero native C dependencies — every file access goes through
//! `brulion_vault::VaultFs`.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, HashSet};

use brulion_dates::iso_date;
use brulion_extensions::builtin::{builtin_extension, builtin_extensions};
use brulion_extensions::notebookhost::{MAX_SETTINGS_BYTES, settings_store_key};
use brulion_extensions::text::QuestionLimits;
use brulion_index::VaultIndex;
use brulion_markdown::macro_arguments;
use brulion_util::paths;
use brulion_vault::{Vault, VaultFs};
use brulion_wasm_plugins::{
    MAX_WASM_BYTES, WasmPayloadSource, WasmPluginPage, is_wasm_plugin_page, read_wasm_plugin_page,
    wasm_plugin_hash,
};
use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue, json};

use crate::ext_overlay::ExtensionRuntimeState;
use crate::ext_registry::builtin_extension_title;
use crate::protocol::{
    ExtensionActivateContributionResult, ExtensionApprovalReviewParams,
    ExtensionApprovalReviewResult, ExtensionApproveVersionParams, ExtensionApproveVersionResult,
    ExtensionContributionDto, ExtensionContributionsParams, ExtensionContributionsResult,
    ExtensionDiffLineDto, ExtensionSandboxEvalConsoleParams, ExtensionSandboxEvalConsoleResult,
    ExtensionSandboxRenderViewParams, ExtensionSandboxRenderViewResult, ExtensionSetSettingParams,
    ExtensionSettingChoiceDto, ExtensionSettingRowDto, ExtensionSettingsParams,
    ExtensionSettingsResult, MacrosDeleteParams, MacrosDeleteResult, MacrosExpandParams,
    MacrosExpandResult, MacrosListResult, MacrosSaveParams, MacrosSaveResult, RpcError, UiLanguage,
    UserMacroEntry,
};
use crate::store_file::{
    Kept, StoreFile, Stored, UnreadStore, read_store, understand_store, write_store, written,
};

const MACROS_FILE: StoreFile = StoreFile {
    rel: ".brulion/macros.json",
    limit: 2 * 1024 * 1024,
};
const EXT_APPROVALS_FILE: StoreFile = StoreFile {
    rel: ".brulion/ext-approvals.json",
    limit: 2 * 1024 * 1024,
};
const EXTENSIONS_OVERRIDE_DIR: &str = ".brulion/extensions";

/// How many bytes of approved code are kept, each version once. The code is there to be compared
/// with the next version alone: what approves is its hash, and those must all have room in the
/// file.
const MAX_APPROVED_SOURCES: usize = 1024 * 1024;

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

/// Result of reading an optional companion `.wasm` binary referenced by a WASM plugin note.
enum CompanionWasmLoad {
    /// Not a companion-file WASM plugin note (Luau page, `.luau`, embedded WASM, or missing
    /// payload). Carries the parsed `WasmPluginPage` when the note is a WASM plugin page.
    NotCompanion(Option<Box<WasmPluginPage>>),
    /// Companion `.wasm` file was read once (bounded by [`MAX_WASM_BYTES`]).
    Loaded {
        bytes: Vec<u8>,
        page: Box<WasmPluginPage>,
    },
    /// Companion `.wasm` file exceeds [`MAX_WASM_BYTES`].
    Oversized,
    /// Companion `.wasm` file is missing or unreadable.
    Missing(String),
}

/// Verified extension payload returned alongside device approval so callers compile, inspect, or
/// execute the exact bytes whose digest matched device approval without re-reading from disk
/// (preventing companion `.wasm` TOCTOU).
#[derive(Debug)]
pub(crate) struct ApprovedExtension {
    /// Verified companion `.wasm` binary bytes (bounded by [`MAX_WASM_BYTES`] and checked against
    /// [`WasmPluginPage::verify_bytes`]), or `None` for embedded WASM / Luau extensions.
    pub companion_bytes: Option<Vec<u8>>,
    /// Parsed `WasmPluginPage` from the exact approved note text on disk (for WASM plugin notes).
    pub wasm_page: Option<Box<WasmPluginPage>>,
}

impl ApprovedExtension {
    /// Extracts the verified `(WasmPluginPage, wasm_bytes, wasm_plugin_hash)` for a WASM plugin
    /// note without performing any additional filesystem reads.
    pub(crate) fn into_verified_wasm(self) -> Result<(WasmPluginPage, Vec<u8>, String), String> {
        let Some(wp) = self.wasm_page else {
            return Err("WASM plugin payload is missing".to_string());
        };
        let wp = *wp;
        match &wp.payload {
            WasmPayloadSource::Embedded { bytes, .. } => {
                let b = bytes.clone();
                let h = if wp.hash.is_empty() {
                    wasm_plugin_hash(&b, &wp.permissions)
                } else {
                    wp.hash.clone()
                };
                Ok((wp, b, h))
            }
            WasmPayloadSource::CompanionFile(_) => {
                let Some(b) = self.companion_bytes else {
                    return Err("Companion .wasm payload is missing".to_string());
                };
                let h = wasm_plugin_hash(&b, &wp.permissions);
                Ok((wp, b, h))
            }
            WasmPayloadSource::Missing => Err(wp
                .problems
                .first()
                .cloned()
                .unwrap_or_else(|| "WASM plugin payload is missing".to_string())),
        }
    }
}

/// Outcome of checking whether an extension on disk is approved on this device.
#[derive(Debug)]
pub(crate) enum ExtensionApproval {
    /// Extension (and any companion `.wasm` binary) matches a recorded device approval and passes
    /// size and `sha256` integrity verification.
    Approved(ApprovedExtension),
    /// Extension is not approved on this device (or its source/companion changed since approval).
    NotApproved,
    /// Companion `.wasm` is missing, exceeds [`MAX_WASM_BYTES`], or fails
    /// [`WasmPluginPage::verify_bytes`].
    Blocked(String),
}

fn parse_note_for_approval<'a>(
    rel_path: &str,
    text: &str,
    index: Option<&'a VaultIndex>,
    parsed_slot: &'a mut Option<brulion_markdown::ParsedNote>,
) -> &'a brulion_markdown::ParsedNote {
    if let Some(idx) = index
        && let Some(existing) = idx.note(rel_path)
        && idx.content(rel_path).as_deref().is_some_and(|indexed| {
            indexed == text || indexed == text.strip_prefix('\u{feff}').unwrap_or(text)
        })
    {
        return existing;
    }
    parsed_slot.insert(brulion_markdown::parse_note(
        rel_path,
        text,
        &brulion_markdown::VaultConfig::default(),
        &jiff::tz::TimeZone::UTC,
    ))
}

/// Reads companion `.wasm` bytes referenced by a WASM plugin note once, bounded by
/// [`MAX_WASM_BYTES`].
fn load_companion_wasm(
    fs: &dyn VaultFs,
    vault_root: &str,
    rel_path: &str,
    text: &str,
    index: Option<&VaultIndex>,
) -> CompanionWasmLoad {
    if !rel_path.to_ascii_lowercase().ends_with(".md") {
        return CompanionWasmLoad::NotCompanion(None);
    }
    let mut parsed_slot = None;
    let note = parse_note_for_approval(rel_path, text, index, &mut parsed_slot);
    if !is_wasm_plugin_page(rel_path, note, text) {
        return CompanionWasmLoad::NotCompanion(None);
    }
    let wp = read_wasm_plugin_page(rel_path, note, text);
    match &wp.payload {
        WasmPayloadSource::CompanionFile(companion) => {
            let full = format!("{}/{}", vault_root.trim_end_matches('/'), companion);
            match fs.read(&full, MAX_WASM_BYTES as u64) {
                Ok(Some(bytes)) if bytes.len() <= MAX_WASM_BYTES => CompanionWasmLoad::Loaded {
                    bytes,
                    page: Box::new(wp),
                },
                Ok(Some(_)) | Ok(None) => CompanionWasmLoad::Oversized,
                Err(_) => CompanionWasmLoad::Missing(companion.clone()),
            }
        }
        _ => CompanionWasmLoad::NotCompanion(Some(Box::new(wp))),
    }
}

/// The source of an extension as it was saved here: its path in the notebook, id and text.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SavedSource<'a> {
    pub rel_path: &'a str,
    pub id: &'a str,
    pub source: &'a str,
}

/// Records an explicit approval snapshot on this device (used after local `extensions.saveSource`),
/// hashing both the source text and any referenced companion `.wasm` binary identically to
/// [`verify_extension_approval`].
pub(crate) fn record_device_approval(
    fs: &dyn VaultFs,
    vault_root: &str,
    saved: SavedSource<'_>,
    index: Option<&VaultIndex>,
    now_ms: i64,
    lang: UiLanguage,
) -> Result<(), RpcError> {
    let SavedSource {
        rel_path,
        id,
        source,
    } = saved;
    let companion_bytes = match load_companion_wasm(fs, vault_root, rel_path, source, index) {
        CompanionWasmLoad::NotCompanion(_) => None,
        CompanionWasmLoad::Loaded { bytes, page } => {
            page.verify_bytes(&bytes)
                .map_err(RpcError::invalid_params)?;
            Some(bytes)
        }
        CompanionWasmLoad::Oversized => {
            return Err(RpcError::invalid_params(format!(
                "WASM binary exceeds maximum size ({MAX_WASM_BYTES} bytes)"
            )));
        }
        CompanionWasmLoad::Missing(companion) => {
            return Err(RpcError::not_found(format!(
                "Companion .wasm file not found: {companion}"
            )));
        }
    };
    let digest = approval_fingerprint_bytes(source, companion_bytes.as_deref());
    let mut file = load_approvals(fs, vault_root).map_err(|e| e.refusal(lang))?;
    let snap = ApprovedSnapshot {
        hash: digest,
        source: source.to_owned(),
        permissions: parse_declared_permissions(source),
        approved_at_ms: now_ms,
    };
    file.approvals.insert(rel_path.to_owned(), snap.clone());
    file.approvals.insert(id.to_owned(), snap);
    save_approvals(fs, vault_root, file, lang)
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

/// `.brulion/macros.json`: the user's macros, and what of it this version could not read.
#[derive(Debug, Clone, Default)]
struct MacrosStore {
    macros: Vec<Stored<UserMacroEntry>>,
    kept: Kept,
}

/// The file as it is written, with a macro as `M`.
#[derive(Debug, Serialize, Deserialize)]
struct MacrosFileJson<M> {
    #[serde(default = "Vec::new")]
    macros: Vec<M>,
}

/// The user's macros; an empty store only when there is no such file.
fn load_macros(fs: &dyn VaultFs, vault_root: &str) -> Result<MacrosStore, UnreadStore> {
    let read = read_store(fs, vault_root, MACROS_FILE)?;
    let mut store = MacrosStore::default();
    store.kept.mark = Some(read.mark);
    let Some(json) = read.json else {
        return Ok(store);
    };
    let (file, unread): (MacrosFileJson<JsonValue>, _) =
        understand_store(MACROS_FILE, &json, &["macros"])?;
    store.kept.file = unread;
    store.macros = store
        .kept
        .read_list(file.macros, &["id", "name", "trigger", "body"]);
    Ok(store)
}

fn save_macros(
    fs: &dyn VaultFs,
    vault_root: &str,
    store: &MacrosStore,
    lang: UiLanguage,
) -> Result<(), RpcError> {
    let file = MacrosFileJson {
        macros: store.kept.write_list(&store.macros),
    };
    write_store(
        fs,
        vault_root,
        MACROS_FILE,
        store.kept.mark.as_ref(),
        &written(&file, &store.kept.file),
        lang,
    )
    .map(|_| ())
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

/// The notebook's macros with the built-in ones; the built-in ones alone, and why, when its file
/// cannot be read.
fn load_all_macros(
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    lang: UiLanguage,
) -> (Vec<UserMacroEntry>, Option<UnreadStore>) {
    let (custom, unread) = match vault_root.map(|root| load_macros(fs, root)) {
        Some(Ok(store)) => (store.macros, None),
        Some(Err(unread)) => (Vec::new(), Some(unread)),
        None => (Vec::new(), None),
    };
    (with_builtin_macros(custom, lang), unread)
}

fn with_builtin_macros(
    custom: Vec<Stored<UserMacroEntry>>,
    lang: UiLanguage,
) -> Vec<UserMacroEntry> {
    let mut custom: Vec<UserMacroEntry> = custom.into_iter().map(Stored::into_entry).collect();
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
    let (macros, unread) = load_all_macros(fs, vault_root, lang);
    MacrosListResult {
        macros,
        file_problem: unread.map(|e| e.message(lang)),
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

    let mut file = load_macros(fs, vault_root).map_err(|e| e.refusal(lang))?;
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
        *file.macros[idx] = entry.clone();
    } else {
        file.macros.insert(0, entry.clone().into());
    }
    save_macros(fs, vault_root, &file, lang)?;
    Ok(MacrosSaveResult {
        entry,
        macros: with_builtin_macros(file.macros, lang),
    })
}

pub fn macros_delete(
    fs: &dyn VaultFs,
    vault_root: &str,
    params: &MacrosDeleteParams,
    lang: UiLanguage,
) -> Result<MacrosDeleteResult, RpcError> {
    let mut file = load_macros(fs, vault_root).map_err(|e| e.refusal(lang))?;
    let before = file.macros.len();
    file.macros
        .retain(|m| m.id != params.id && m.trigger != params.id);
    let deleted = file.macros.len() != before;
    if deleted {
        save_macros(fs, vault_root, &file, lang)?;
    }
    Ok(MacrosDeleteResult {
        deleted,
        id: params.id.clone(),
        macros: with_builtin_macros(file.macros, lang),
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

    let (all, unread) = load_all_macros(fs, vault_root, lang);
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
        // The macro may well be in the file.
        message: Some(unread.map_or_else(
            || format!("Unknown macro '{head}'"),
            |unread| unread.message(lang),
        )),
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
    /// The approved code, empty when it had no room ([`MAX_APPROVED_SOURCES`]) or when another
    /// approval of the same version has it ([`ApprovalsStore::approved_code`]).
    source: String,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    approved_at_ms: i64,
}

/// `.brulion/ext-approvals.json`: the approved versions, by the extension's path and by its id,
/// and what of the file this version could not read.
#[derive(Debug, Clone, Default)]
struct ApprovalsStore {
    approvals: BTreeMap<String, ApprovedSnapshot>,
    kept: Kept,
}

impl ApprovalsStore {
    /// The code of an approved version, when it is still in the file: an approval is stored by the
    /// extension's path and by its id, the code by one of the two.
    fn approved_code<'a>(&'a self, approved: &'a ApprovedSnapshot) -> Option<&'a str> {
        std::iter::once(approved)
            .chain(self.approvals.values())
            .find(|snap| snap.hash == approved.hash && !snap.source.is_empty())
            .map(|snap| snap.source.as_str())
    }
}

/// The file as it is written, with an approval as `S`.
#[derive(Debug, Serialize, Deserialize)]
struct ApprovalsFileJson<S> {
    #[serde(default = "BTreeMap::new")]
    approvals: BTreeMap<String, S>,
}

/// The approvals of this device; an empty store only when there is no such file.
fn load_approvals(fs: &dyn VaultFs, vault_root: &str) -> Result<ApprovalsStore, UnreadStore> {
    let read = read_store(fs, vault_root, EXT_APPROVALS_FILE)?;
    let mut store = ApprovalsStore::default();
    store.kept.mark = Some(read.mark);
    let Some(json) = read.json else {
        return Ok(store);
    };
    let (file, unread): (ApprovalsFileJson<JsonValue>, _) =
        understand_store(EXT_APPROVALS_FILE, &json, &["approvals"])?;
    store.kept.file = unread;
    store.approvals = store.kept.read_map(file.approvals, &["hash", "source"]);
    Ok(store)
}

fn save_approvals(
    fs: &dyn VaultFs,
    vault_root: &str,
    mut store: ApprovalsStore,
    lang: UiLanguage,
) -> Result<(), RpcError> {
    drop_sources_without_room(&mut store.approvals);
    let file = ApprovalsFileJson {
        approvals: store.kept.write_map(&store.approvals),
    };
    write_store(
        fs,
        vault_root,
        EXT_APPROVALS_FILE,
        store.kept.mark.as_ref(),
        &written(&file, &store.kept.file),
        lang,
    )
    .map(|_| ())
}

/// Leaves the approvals the code that fits in [`MAX_APPROVED_SOURCES`], each version once and the
/// newest ones first.
fn drop_sources_without_room(approvals: &mut BTreeMap<String, ApprovedSnapshot>) {
    let mut newest: Vec<_> = approvals
        .values_mut()
        .filter(|snap| !snap.source.is_empty())
        .collect();
    newest.sort_by_key(|snap| std::cmp::Reverse(snap.approved_at_ms));
    let mut room = MAX_APPROVED_SOURCES;
    let mut stored = std::collections::BTreeSet::new();
    for snap in newest {
        let left = room.checked_sub(snap.source.len());
        match left {
            Some(left) if stored.insert(snap.hash.clone()) => room = left,
            _ => snap.source.clear(),
        }
    }
}

/// Whether an approval can be written down; asked before the change that needs one.
pub(crate) fn approvals_can_be_written(
    fs: &dyn VaultFs,
    vault_root: &str,
    lang: UiLanguage,
) -> Result<(), RpcError> {
    load_approvals(fs, vault_root)
        .map(|_| ())
        .map_err(|e| e.refusal(lang))
}

fn find_extension_note_path(index: Option<&VaultIndex>, id: &str) -> Option<String> {
    let idx = index?;
    if idx.note(id).is_some() {
        return Some(id.to_owned());
    }
    let wanted = normalize_macro_slug(id);
    for path in idx.paths().iter() {
        let path_str: &str = path.as_ref();
        let stem = paths::page_title(path_str);
        if normalize_macro_slug(stem) == wanted {
            return Some(path_str.to_owned());
        }
    }
    None
}

/// The kinds of the notebook's own extensions, as the ids of `extensions.list` begin.
const NOTEBOOK_ID_PREFIXES: [&str; 3] = ["wasm:", "page:", "file:"];

/// Refuses a path that is no path inside the notebook.
fn check_path_in_notebook(path: &str) -> Result<(), RpcError> {
    let unified = path.trim().replace('\\', "/");
    let mut chars = unified.chars();
    let drive = chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.next() == Some(':');
    if drive || unified.starts_with('/') || unified.split('/').any(|part| part.trim() == "..") {
        return Err(RpcError::invalid_params(format!(
            "The path of an extension must be inside the notebook: {path}"
        )));
    }
    Ok(())
}

/// The id `extensions.list` gives the notebook's own code at `path`.
fn listed_id(index: Option<&VaultIndex>, path: &str) -> String {
    if path.to_ascii_lowercase().ends_with(".luau") {
        return format!("file:{path}");
    }
    let is_plugin = index.is_some_and(|idx| {
        idx.note(path).is_some_and(|note| {
            let content = idx.content(path);
            is_wasm_plugin_page(path, note, content.as_deref().unwrap_or(""))
        })
    });
    format!("{}:{path}", if is_plugin { "wasm" } else { "page" })
}

/// An extension as its id names it ([`read_extension_source_and_meta`]).
struct NamedExtension {
    /// Its id in `extensions.list`.
    id: String,
    path: String,
    title: String,
    /// The code as it is on disk now.
    source: String,
    /// A built-in's own source; "" for the notebook's own.
    builtin_source: String,
}

/// Finds the extension `id` names; `None` when there is none. `path_hint` is what the caller
/// believes its path is: one that is not the path of `id`, or that leads out of the notebook, is
/// an error, so that nobody is shown (or approves) one file under the name of another.
fn read_extension_source_and_meta(
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    index: Option<&VaultIndex>,
    id: &str,
    path_hint: Option<&str>,
    lang: UiLanguage,
) -> Result<Option<NamedExtension>, RpcError> {
    let id = id.trim();
    let path_hint = path_hint.map(str::trim).filter(|s| !s.is_empty());
    let prefix = NOTEBOOK_ID_PREFIXES
        .into_iter()
        .find(|prefix| id.starts_with(prefix));
    let named = prefix.map_or(id, |prefix| &id[prefix.len()..]);
    check_path_in_notebook(named)?;
    if let Some(hint) = path_hint {
        check_path_in_notebook(hint)?;
    }
    let check_hint = |path: &str| match path_hint {
        Some(hint) if hint != path => Err(RpcError::invalid_params(format!(
            "\"{hint}\" is not the path of the extension \"{id}\""
        ))),
        _ => Ok(()),
    };

    let builtin = builtin_extension(id);
    if !builtin.id.is_empty() {
        let override_rel = format!("{EXTENSIONS_OVERRIDE_DIR}/{}.luau", builtin.id);
        check_hint(&override_rel)?;
        let override_src = vault_root.and_then(|root| {
            let full = format!("{}/{}", root.trim_end_matches('/'), override_rel);
            fs.read(&full, 2 * 1024 * 1024)
                .ok()
                .flatten()
                .and_then(|b| String::from_utf8(b).ok())
        });
        let title = builtin_extension_title(&builtin.id, lang);
        let default_src = builtin.embedded_source.unwrap_or_default().to_owned();
        return Ok(Some(NamedExtension {
            id: builtin.id.to_owned(),
            path: override_rel,
            title,
            source: override_src.unwrap_or_else(|| default_src.clone()),
            builtin_source: default_src,
        }));
    }

    let Some(root) = vault_root.map(|root| root.trim_end_matches('/')) else {
        return Ok(None);
    };
    // The file of that very name first (written as the list writes it), then a note by its title.
    let is_plain = |path: &str| {
        !path.contains('\\') && path.split('/').all(|part| !part.is_empty() && part != ".")
    };
    let is_file = is_plain(named)
        && fs
            .metadata(&format!("{root}/{named}"))
            .is_some_and(|meta| meta.is_file());
    let Some(path) = is_file
        .then(|| named.to_owned())
        .or_else(|| find_extension_note_path(index, named))
    else {
        return Ok(None);
    };
    check_hint(&path)?;
    let source = fs
        .read(&format!("{root}/{path}"), 16 * 1024 * 1024)
        .ok()
        .flatten()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let title = paths::page_title(&path).to_owned();
    let id = prefix.map_or_else(
        || listed_id(index, &path),
        |prefix| format!("{prefix}{path}"),
    );
    Ok(Some(NamedExtension {
        id,
        path,
        title,
        source,
        builtin_source: String::new(),
    }))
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

/// Verifies device approval for `path` and returns the exact verified companion `.wasm` byte
/// buffer (bounded by [`MAX_WASM_BYTES`] and checked against [`WasmPluginPage::verify_bytes`])
/// so callers never re-read the companion binary from `VaultFs` (TOCTOU).
pub(crate) fn verify_extension_approval(
    fs: &dyn VaultFs,
    vault_root: &str,
    path: &str,
    index: Option<&VaultIndex>,
) -> ExtensionApproval {
    let rel = path
        .trim()
        .strip_prefix("wasm:")
        .or_else(|| path.trim().strip_prefix("page:"))
        .or_else(|| path.trim().strip_prefix("file:"))
        .unwrap_or_else(|| path.trim());
    if check_path_in_notebook(rel).is_err() {
        return ExtensionApproval::NotApproved;
    }
    let full = format!("{}/{}", vault_root.trim_end_matches('/'), rel);
    let Some(bytes) = fs.read(&full, MAX_WASM_BYTES as u64).ok().flatten() else {
        return ExtensionApproval::NotApproved;
    };
    let src = String::from_utf8_lossy(&bytes);
    let (companion_bytes, wasm_page) = match load_companion_wasm(fs, vault_root, rel, &src, index) {
        CompanionWasmLoad::NotCompanion(page) => (None, page),
        CompanionWasmLoad::Loaded { bytes, page } => (Some(bytes), Some(page)),
        CompanionWasmLoad::Oversized => {
            return ExtensionApproval::Blocked(format!(
                "WASM binary exceeds maximum size ({MAX_WASM_BYTES} bytes)"
            ));
        }
        CompanionWasmLoad::Missing(companion) => {
            return ExtensionApproval::Blocked(format!(
                "Companion .wasm file not found: {companion}"
            ));
        }
    };
    let current_hash = approval_fingerprint_bytes(&src, companion_bytes.as_deref());
    // Without the file nothing is known to be approved.
    let Ok(file) = load_approvals(fs, vault_root) else {
        return ExtensionApproval::NotApproved;
    };
    let candidates = [
        rel.to_string(),
        format!("wasm:{rel}"),
        format!("page:{rel}"),
        format!("file:{rel}"),
    ];
    let approved = candidates.iter().any(|key| {
        file.approvals
            .get(key)
            .is_some_and(|snap| snap.hash == current_hash)
    });
    if !approved {
        return ExtensionApproval::NotApproved;
    }
    if let (Some(bytes), Some(page)) = (companion_bytes.as_deref(), wasm_page.as_deref())
        && let Err(err) = page.verify_bytes(bytes)
    {
        return ExtensionApproval::Blocked(err);
    }
    ExtensionApproval::Approved(ApprovedExtension {
        companion_bytes,
        wasm_page,
    })
}

pub(crate) fn is_extension_approved(
    fs: &dyn VaultFs,
    vault_root: &str,
    path: &str,
    index: Option<&VaultIndex>,
) -> bool {
    matches!(
        verify_extension_approval(fs, vault_root, path, index),
        ExtensionApproval::Approved(_)
    )
}

pub fn extensions_approval_review(
    fs: &dyn VaultFs,
    vault_root: Option<&str>,
    index: Option<&VaultIndex>,
    params: &ExtensionApprovalReviewParams,
    lang: UiLanguage,
) -> Result<ExtensionApprovalReviewResult, RpcError> {
    let Some(NamedExtension {
        id: resolved_id,
        path: resolved_path,
        title,
        source: current_src,
        builtin_source: builtin_src,
    }) = read_extension_source_and_meta(
        fs,
        vault_root,
        index,
        &params.id,
        params.path.as_deref(),
        lang,
    )?
    else {
        return Err(RpcError::new(
            "not_found",
            format!("Extension '{}' not found", params.id),
        ));
    };

    let (companion_bytes, companion_ok) = match vault_root
        .map(|root| load_companion_wasm(fs, root, &resolved_path, &current_src, index))
    {
        Some(CompanionWasmLoad::Loaded { bytes, page }) => {
            let ok = page.verify_bytes(&bytes).is_ok();
            (Some(bytes), ok)
        }
        Some(CompanionWasmLoad::Oversized | CompanionWasmLoad::Missing(_)) => (None, false),
        Some(CompanionWasmLoad::NotCompanion(_)) | None => (None, true),
    };
    let current_hash = approval_fingerprint_bytes(&current_src, companion_bytes.as_deref());
    let current_perms = parse_declared_permissions(&current_src);
    let approvals = match vault_root {
        Some(root) => load_approvals(fs, root).map_err(|e| e.refusal(lang))?,
        None => ApprovalsStore::default(),
    };
    let prev = approvals
        .approvals
        .get(&resolved_path)
        .or_else(|| approvals.approvals.get(&resolved_id));

    let mut approved_code_gone = false;
    let (base_src, before, prev_perms, approved) = match prev {
        Some(snap) if snap.hash == current_hash && companion_ok => (
            current_src.as_str(),
            true,
            snap.permissions.as_slice(),
            true,
        ),
        // Without the code that was approved there is nothing to compare with: all of it is shown,
        // and that it was approved before is said.
        Some(snap) => {
            let code = approvals.approved_code(snap);
            approved_code_gone = code.is_none();
            (
                code.unwrap_or_default(),
                code.is_some(),
                snap.permissions.as_slice(),
                false,
            )
        }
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
        approved_code_gone,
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
    let Some(NamedExtension {
        id: resolved_id,
        path: resolved_path,
        title,
        source: current_src,
        ..
    }) = read_extension_source_and_meta(
        fs,
        Some(vault_root),
        index,
        &params.id,
        params.path.as_deref(),
        lang,
    )?
    else {
        return Ok(ExtensionApproveVersionResult {
            outcome: "not_found".into(),
            hash: String::new(),
            state: "unknown".into(),
            message: format!("Extension '{}' was not found.", params.id),
        });
    };

    let companion_bytes =
        match load_companion_wasm(fs, vault_root, &resolved_path, &current_src, index) {
            CompanionWasmLoad::NotCompanion(_) => None,
            CompanionWasmLoad::Loaded { bytes, page } => {
                page.verify_bytes(&bytes)
                    .map_err(RpcError::invalid_params)?;
                Some(bytes)
            }
            CompanionWasmLoad::Oversized => {
                return Err(RpcError::invalid_params(format!(
                    "WASM binary exceeds maximum size ({MAX_WASM_BYTES} bytes)"
                )));
            }
            CompanionWasmLoad::Missing(companion) => {
                return Err(RpcError::not_found(format!(
                    "Companion .wasm file not found: {companion}"
                )));
            }
        };
    let live_hash = approval_fingerprint_bytes(&current_src, companion_bytes.as_deref());
    let expected = params.expected_hash.trim();
    if expected.is_empty() && params.enable == Some(true) {
        // Code is switched on only in the version somebody was shown.
        return Err(RpcError::new(
            "invalid_params",
            "Switching an extension on needs the hash of the version that was shown",
        ));
    }
    if !expected.is_empty() && expected != live_hash {
        return Ok(ExtensionApproveVersionResult {
            outcome: "changed".into(),
            hash: live_hash,
            state: "approval".into(),
            message: "Code changed while reviewing — inspect the new version first.".into(),
        });
    }

    let mut file = load_approvals(fs, vault_root).map_err(|e| e.refusal(lang))?;
    let snap = ApprovedSnapshot {
        hash: live_hash.clone(),
        source: current_src.clone(),
        permissions: parse_declared_permissions(&current_src),
        approved_at_ms: now_ms,
    };
    file.approvals.insert(resolved_path, snap.clone());
    file.approvals.insert(resolved_id, snap);
    save_approvals(fs, vault_root, file, lang)?;

    let message = match lang {
        UiLanguage::Pl => format!("Zatwierdzono „{title}” na tym urządzeniu."),
        UiLanguage::De => format!("„{title}“ auf diesem Gerät freigegeben."),
        UiLanguage::En => format!("Approved “{title}” on this device."),
    };

    Ok(ExtensionApproveVersionResult {
        outcome: "ok".into(),
        hash: live_hash,
        state: "approved".into(),
        message,
    })
}

/// The extension `params` names: its id in `extensions.list` and its title; `None` when there is
/// none.
pub(crate) fn resolve_extension(
    fs: &dyn VaultFs,
    vault_root: &str,
    index: Option<&VaultIndex>,
    params: &ExtensionApproveVersionParams,
    lang: UiLanguage,
) -> Result<Option<(String, String)>, RpcError> {
    let found = read_extension_source_and_meta(
        fs,
        Some(vault_root),
        index,
        &params.id,
        params.path.as_deref(),
        lang,
    )?;
    Ok(found.map(|ext| (ext.id, ext.title)))
}

/// Whether the extension's files on disk are, right now, the version of `expectedHash`.
pub(crate) fn is_version_on_disk(
    fs: &dyn VaultFs,
    vault_root: &str,
    index: Option<&VaultIndex>,
    params: &ExtensionApproveVersionParams,
    lang: UiLanguage,
) -> bool {
    let Ok(Some(NamedExtension { path, source, .. })) = read_extension_source_and_meta(
        fs,
        Some(vault_root),
        index,
        &params.id,
        params.path.as_deref(),
        lang,
    ) else {
        return false;
    };
    let companion = match load_companion_wasm(fs, vault_root, &path, &source, index) {
        CompanionWasmLoad::NotCompanion(_) => None,
        CompanionWasmLoad::Loaded { bytes, page } => {
            if page.verify_bytes(&bytes).is_err() {
                return false;
            }
            Some(bytes)
        }
        CompanionWasmLoad::Oversized | CompanionWasmLoad::Missing(_) => return false,
    };
    approval_fingerprint_bytes(&source, companion.as_deref()) == params.expected_hash.trim()
}

/// What `extensions.approveVersion` with `enable` answers after the version was approved:
/// `switched` is what switching the extension on came to, `still_approved` whether the files on
/// disk are, at that moment, still the version that was approved.
pub(crate) fn approved_and_enabled(
    approved: ExtensionApproveVersionResult,
    title: &str,
    still_approved: bool,
    switched: Result<(), RpcError>,
    lang: UiLanguage,
) -> ExtensionApproveVersionResult {
    if !still_approved {
        return ExtensionApproveVersionResult {
            outcome: "changed".into(),
            hash: approved.hash,
            state: "approval".into(),
            message: match lang {
                UiLanguage::Pl => format!("Kod „{title}” zmienił się przed włączeniem."),
                UiLanguage::De => {
                    format!("Der Code von „{title}“ hat sich vor dem Einschalten geändert.")
                }
                UiLanguage::En => format!("The code of “{title}” changed before it was turned on."),
            },
        };
    }
    match switched {
        Ok(()) => ExtensionApproveVersionResult {
            outcome: "ok".into(),
            hash: approved.hash,
            state: "on".into(),
            message: match lang {
                UiLanguage::Pl => format!("Zatwierdzono i włączono „{title}” na tym urządzeniu."),
                UiLanguage::De => {
                    format!("„{title}“ auf diesem Gerät freigegeben und eingeschaltet.")
                }
                UiLanguage::En => format!("Approved and turned on “{title}” on this device."),
            },
        },
        Err(err) => ExtensionApproveVersionResult {
            outcome: "not_enabled".into(),
            hash: approved.hash,
            state: "off".into(),
            message: match lang {
                UiLanguage::Pl => format!(
                    "Zatwierdzono „{title}”, ale nie udało się włączyć: {}",
                    err.message
                ),
                UiLanguage::De => format!(
                    "„{title}“ ist freigegeben, konnte aber nicht eingeschaltet werden: {}",
                    err.message
                ),
                UiLanguage::En => format!(
                    "“{title}” is approved, but could not be turned on: {}",
                    err.message
                ),
            },
        },
    }
}

// ---- 3. Extension settings (`extensions.getSettings/setSetting/resetSettings`) -----------------
//
// The rows are the settings a built-in extension's own manifest declares (`settings` in its WASM
// plugin's manifest; docs/EXTENSIONS.md "Settings") and the values are the ones its host reads
// with `brulion.setting`: the notebook's device state, `LocalStore` key `extensions/settings/<id>`
// (`brulion_extensions::notebookhost::settings_store_key`). A key the manifest does not declare
// is refused, so the dialog never offers a row the plugin would not read.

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

pub(crate) fn extension_disabled_message(ext_id: &str, lang: UiLanguage) -> String {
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

/// A setting as an extension's manifest declares it (`{ key, kind?, label, value, … }`).
#[derive(Debug, Clone, PartialEq)]
struct DeclaredSetting {
    key: String,
    /// `"heading" | "number" | "toggle" | "choice" | "text"` (a `"button"` is not offered here).
    kind: String,
    label: String,
    description: String,
    placeholder: String,
    unit: String,
    default_value: JsonValue,
    min: Option<f64>,
    max: Option<f64>,
    step: Option<f64>,
    options: Vec<String>,
}

fn is_setting_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The kind of a declared setting, inferred as the plugin host infers it when it is not written
/// out (`brulion-wasm-plugins` `declared_setting_kind`).
fn declared_kind(field: &Map<String, JsonValue>) -> String {
    let explicit = field.get("kind").and_then(JsonValue::as_str).unwrap_or("");
    if !explicit.is_empty() {
        return explicit.to_owned();
    }
    let initial = field.get("value").unwrap_or(&JsonValue::Null);
    if field.contains_key("options") {
        "choice"
    } else if initial.is_boolean() {
        "toggle"
    } else if initial.is_number()
        || (initial.is_null() && (field.contains_key("min") || field.contains_key("max")))
    {
        "number"
    } else {
        "text"
    }
    .to_owned()
}

fn json_text(field: &Map<String, JsonValue>, name: &str) -> String {
    field
        .get(name)
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

/// The settings `raw` (a manifest's `settings`) declares that the dialog can show: headings and
/// values. Buttons (which run a command) and malformed entries are left out.
fn parse_declared_settings(raw: &[JsonValue]) -> Vec<DeclaredSetting> {
    let mut out = Vec::new();
    for entry in raw {
        let Some(field) = entry.as_object() else {
            continue;
        };
        let key = json_text(field, "key");
        if !is_setting_key(&key) || out.iter().any(|d: &DeclaredSetting| d.key == key) {
            continue;
        }
        let kind = declared_kind(field);
        if !matches!(
            kind.as_str(),
            "heading" | "number" | "toggle" | "choice" | "text"
        ) {
            continue;
        }
        let options: Vec<String> = field
            .get("options")
            .and_then(JsonValue::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(JsonValue::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let declared_default = field.get("value").cloned().unwrap_or(JsonValue::Null);
        let default_value = match kind.as_str() {
            "heading" => JsonValue::Null,
            "choice"
                if !declared_default
                    .as_str()
                    .is_some_and(|v| options.iter().any(|o| o == v)) =>
            {
                options.first().map_or(JsonValue::Null, |o| json!(o))
            }
            "toggle" if !declared_default.is_boolean() => json!(false),
            "text" if !declared_default.is_string() => json!(""),
            _ => declared_default,
        };
        let number = |name: &str| field.get(name).and_then(JsonValue::as_f64);
        let label = json_text(field, "label");
        out.push(DeclaredSetting {
            label: if label.is_empty() { key.clone() } else { label },
            key,
            kind,
            description: json_text(field, "description"),
            placeholder: json_text(field, "placeholder"),
            unit: json_text(field, "unit"),
            default_value,
            min: number("min"),
            max: number("max"),
            step: number("step"),
            options,
        });
    }
    out
}

fn settings_text(lang: UiLanguage, en: String, pl: String, de: String) -> String {
    match lang {
        UiLanguage::En => en,
        UiLanguage::Pl => pl,
        UiLanguage::De => de,
    }
}

fn number_text(n: f64) -> String {
    if n == n.trunc() && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// Whether `value` fits `decl`, normalized; the reason (for the user) when it does not.
fn check_setting_value(
    decl: &DeclaredSetting,
    value: &JsonValue,
    lang: UiLanguage,
) -> Result<JsonValue, String> {
    let label = &decl.label;
    match decl.kind.as_str() {
        "number" => {
            let n = value.as_f64().filter(|n| n.is_finite());
            let in_range =
                |n: f64| decl.min.is_none_or(|min| n >= min) && decl.max.is_none_or(|max| n <= max);
            match n {
                Some(n) if in_range(n) => Ok(value.clone()),
                _ => Err(match (decl.min, decl.max) {
                    (Some(min), Some(max)) => {
                        let (min, max) = (number_text(min), number_text(max));
                        settings_text(
                            lang,
                            format!("{label}: enter a number from {min} to {max}."),
                            format!("{label}: wpisz liczbę od {min} do {max}."),
                            format!("{label}: Gib eine Zahl von {min} bis {max} ein."),
                        )
                    }
                    (Some(min), None) => {
                        let min = number_text(min);
                        settings_text(
                            lang,
                            format!("{label}: enter a number of at least {min}."),
                            format!("{label}: wpisz liczbę nie mniejszą niż {min}."),
                            format!("{label}: Gib eine Zahl ab {min} ein."),
                        )
                    }
                    (None, Some(max)) => {
                        let max = number_text(max);
                        settings_text(
                            lang,
                            format!("{label}: enter a number of at most {max}."),
                            format!("{label}: wpisz liczbę nie większą niż {max}."),
                            format!("{label}: Gib eine Zahl bis {max} ein."),
                        )
                    }
                    (None, None) => settings_text(
                        lang,
                        format!("{label}: enter a number."),
                        format!("{label}: wpisz liczbę."),
                        format!("{label}: Gib eine Zahl ein."),
                    ),
                }),
            }
        }
        "toggle" => {
            if value.is_boolean() {
                Ok(value.clone())
            } else {
                Err(settings_text(
                    lang,
                    format!("{label}: the value is on or off."),
                    format!("{label}: wartość to włączone lub wyłączone."),
                    format!("{label}: Der Wert ist ein oder aus."),
                ))
            }
        }
        "choice" => {
            if value
                .as_str()
                .is_some_and(|v| decl.options.iter().any(|o| o == v))
            {
                Ok(value.clone())
            } else {
                let options = decl.options.join(", ");
                Err(settings_text(
                    lang,
                    format!("{label}: choose one of: {options}."),
                    format!("{label}: wybierz jedną z opcji: {options}."),
                    format!("{label}: Wähle eine der Optionen: {options}."),
                ))
            }
        }
        "text" => {
            let Some(text) = value.as_str() else {
                return Err(settings_text(
                    lang,
                    format!("{label}: enter a text."),
                    format!("{label}: wpisz tekst."),
                    format!("{label}: Gib einen Text ein."),
                ));
            };
            if text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
            {
                return Err(settings_text(
                    lang,
                    format!("{label}: control characters are not allowed."),
                    format!("{label}: znaki sterujące są niedozwolone."),
                    format!("{label}: Steuerzeichen sind nicht erlaubt."),
                ));
            }
            let limit = QuestionLimits::SETTING_TEXT;
            if brulion_util::strings::utf16_len(text) > limit {
                return Err(settings_text(
                    lang,
                    format!("{label}: at most {limit} characters."),
                    format!("{label}: najwyżej {limit} znaków."),
                    format!("{label}: höchstens {limit} Zeichen."),
                ));
            }
            Ok(value.clone())
        }
        _ => Err(unknown_setting_message(&decl.key, "", lang)),
    }
}

fn unknown_setting_message(key: &str, title: &str, lang: UiLanguage) -> String {
    if title.is_empty() {
        return settings_text(
            lang,
            format!("“{key}” is not a setting."),
            format!("„{key}” nie jest ustawieniem."),
            format!("„{key}“ ist keine Einstellung."),
        );
    }
    settings_text(
        lang,
        format!("“{key}” is not a setting of {title}."),
        format!("„{key}” nie jest ustawieniem rozszerzenia {title}."),
        format!("„{key}“ ist keine Einstellung von {title}."),
    )
}

/// The title and declared settings of the extension `cid`: those its WASM manifest declares.
/// Only the built-in extensions' settings are offered here; another extension's are an error
/// (never an empty list that would say it has none).
fn extension_settings_schema(
    ext_runtime: &mut ExtensionRuntimeState,
    raw_id: &str,
    lang: UiLanguage,
) -> Result<(String, String, Vec<DeclaredSetting>), RpcError> {
    let raw = raw_id.trim();
    let cid = canonical_ext_id(raw);
    if !crate::ext_registry::is_builtin_extension_id(cid) {
        return Err(RpcError::new(
            "unsupported",
            settings_text(
                lang,
                format!(
                    "Only the built-in extensions’ settings can be changed here, not those of “{raw}”."
                ),
                format!("Tu można zmienić tylko ustawienia wbudowanych rozszerzeń, nie „{raw}”."),
                format!(
                    "Hier lassen sich nur die Einstellungen der integrierten Erweiterungen ändern, nicht die von „{raw}“."
                ),
            ),
        ));
    }
    let title = builtin_extension_title(cid, lang);
    let summary = ext_runtime.inspect_builtin_wasm(cid, lang).ok_or_else(|| {
        RpcError::internal(settings_text(
            lang,
            format!("Could not load the settings of {title}."),
            format!("Nie udało się wczytać ustawień rozszerzenia {title}."),
            format!("Die Einstellungen von {title} konnten nicht geladen werden."),
        ))
    })?;
    let raw_settings: Vec<JsonValue> = summary
        .settings
        .iter()
        .map(brulion_wasm_plugins::variant_to_json)
        .collect();
    Ok((
        cid.to_owned(),
        title,
        parse_declared_settings(&raw_settings),
    ))
}

/// The values stored for `cid` on this device (`LocalStore` `extensions/settings/<id>`), read
/// again from disk first: a plugin may have changed them with `brulion.setSetting`.
pub(crate) fn stored_extension_settings(vault: &mut Vault, cid: &str) -> Map<String, JsonValue> {
    let store = vault.store();
    store.reload();
    let value = store.get(&settings_store_key(cid));
    if !value.is_object() {
        return Map::new();
    }
    let text = brulion_qtjson::to_json(&value, brulion_qtjson::JsonFormat::Compact);
    serde_json::from_str(&text).unwrap_or_default()
}

/// Stores `values` as the settings of `cid` in the device store; the shell saves it at once
/// after the request (`settings_save_error` when it cannot), so a plugin host opened next (a
/// command, a view) reads them.
fn store_extension_settings(
    vault: &mut Vault,
    cid: &str,
    values: &Map<String, JsonValue>,
    title: &str,
    lang: UiLanguage,
) -> Result<(), RpcError> {
    let key = settings_store_key(cid);
    let text = serde_json::to_string(values)
        .map_err(|e| RpcError::internal(format!("Cannot serialize settings: {e}")))?;
    if text.len() > MAX_SETTINGS_BYTES {
        let kb = MAX_SETTINGS_BYTES / 1024;
        return Err(RpcError::invalid_params(settings_text(
            lang,
            format!("The settings of {title} are full ({kb} KB)."),
            format!("Ustawienia rozszerzenia {title} są pełne ({kb} KB)."),
            format!("Die Einstellungen von {title} sind voll ({kb} KB)."),
        )));
    }
    let store = vault.store();
    if values.is_empty() {
        store.remove(&key);
    } else {
        let stored = brulion_qtjson::parse(text.as_bytes())
            .map_err(|e| RpcError::internal(e.error_string().to_string()))?;
        store.set(&key, stored);
    }
    Ok(())
}

/// The device store's key of the settings of the extension `raw_id` names (put back by the
/// shell when their save fails).
pub(crate) fn settings_key_of(raw_id: &str) -> String {
    settings_store_key(canonical_ext_id(raw_id.trim()))
}

/// The answer of `extensions.setSetting` / `extensions.resetSettings` when the device store
/// could not be saved (the shell saves it at once after them: `crate::device_store`).
pub(crate) fn settings_save_error(title: &str, error: &str, lang: UiLanguage) -> RpcError {
    RpcError::io(settings_text(
        lang,
        format!("Could not save the settings of {title}: {error}"),
        format!("Nie udało się zapisać ustawień rozszerzenia {title}: {error}"),
        format!("Die Einstellungen von {title} konnten nicht gespeichert werden: {error}"),
    ))
}

fn settings_rows(
    declared: &[DeclaredSetting],
    stored: &Map<String, JsonValue>,
    lang: UiLanguage,
) -> Vec<ExtensionSettingRowDto> {
    declared
        .iter()
        .map(|decl| {
            // A stored value that no longer fits (another kind, an option gone, a hand edit)
            // reads as the default, as `brulion.setting` does (docs/EXTENSIONS.md "Settings").
            let value = if decl.kind == "heading" {
                JsonValue::Null
            } else {
                stored
                    .get(&decl.key)
                    .and_then(|v| check_setting_value(decl, v, lang).ok())
                    .unwrap_or_else(|| decl.default_value.clone())
            };
            ExtensionSettingRowDto {
                key: decl.key.clone(),
                kind: decl.kind.clone(),
                label: decl.label.clone(),
                description: decl.description.clone(),
                placeholder: decl.placeholder.clone(),
                unit: decl.unit.clone(),
                value,
                default_value: decl.default_value.clone(),
                min: decl.min,
                max: decl.max,
                step: decl.step,
                choices: decl
                    .options
                    .iter()
                    .map(|o| ExtensionSettingChoiceDto {
                        value: o.clone(),
                        label: o.clone(),
                    })
                    .collect(),
            }
        })
        .collect()
}

pub fn extensions_get_settings(
    ext_runtime: &mut ExtensionRuntimeState,
    vault: Option<&mut Vault>,
    params: &ExtensionSettingsParams,
    lang: UiLanguage,
) -> Result<ExtensionSettingsResult, RpcError> {
    let vault = vault.ok_or_else(RpcError::vault_not_open)?;
    let (cid, title, declared) =
        extension_settings_schema(ext_runtime, &params.extension_id, lang)?;
    let stored = stored_extension_settings(vault, &cid);
    Ok(ExtensionSettingsResult {
        rows: settings_rows(&declared, &stored, lang),
        extension_id: cid,
        title,
    })
}

pub fn extensions_set_setting(
    ext_runtime: &mut ExtensionRuntimeState,
    vault: &mut Vault,
    params: &ExtensionSetSettingParams,
    lang: UiLanguage,
) -> Result<ExtensionSettingsResult, RpcError> {
    let (cid, title, declared) =
        extension_settings_schema(ext_runtime, &params.extension_id, lang)?;
    let key = params.key.trim();
    let decl = declared
        .iter()
        .find(|d| d.key == key && d.kind != "heading")
        .ok_or_else(|| RpcError::invalid_params(unknown_setting_message(key, &title, lang)))?;
    let mut stored = stored_extension_settings(vault, &cid);
    if params.value.is_null() {
        // `null` puts the setting back to its default, as `brulion.setSetting(key, nil)` does.
        stored.remove(key);
    } else {
        let value =
            check_setting_value(decl, &params.value, lang).map_err(RpcError::invalid_params)?;
        stored.insert(key.to_owned(), value);
    }
    store_extension_settings(vault, &cid, &stored, &title, lang)?;
    Ok(ExtensionSettingsResult {
        rows: settings_rows(&declared, &stored, lang),
        extension_id: cid,
        title,
    })
}

pub fn extensions_reset_settings(
    ext_runtime: &mut ExtensionRuntimeState,
    vault: &mut Vault,
    params: &ExtensionSettingsParams,
    lang: UiLanguage,
) -> Result<ExtensionSettingsResult, RpcError> {
    let (cid, title, declared) =
        extension_settings_schema(ext_runtime, &params.extension_id, lang)?;
    let stored = Map::new();
    store_extension_settings(vault, &cid, &stored, &title, lang)?;
    Ok(ExtensionSettingsResult {
        rows: settings_rows(&declared, &stored, lang),
        extension_id: cid,
        title,
    })
}

// ---- 4. Extension UI Contributions & Interactive Questions -------------------------------------

/// The menu items of the built-in extensions. An item that nothing real stands behind has no
/// place here: `command` is a command of the item's plugin, `app` what the shell asks and writes
/// itself.
fn builtin_contributions(lang: UiLanguage) -> [ExtensionContributionDto; 2] {
    let label = |pl: &str, en: &str, de: &str| {
        match lang {
            UiLanguage::Pl => pl,
            UiLanguage::En => en,
            UiLanguage::De => de,
        }
        .to_owned()
    };
    [
        ExtensionContributionDto {
            extension: "silownia".into(),
            extension_title: builtin_extension_title("silownia", lang),
            id: "quick-log-set".into(),
            slot: "sidebar".into(),
            label: label("Zapisz serię", "Log workout set", "Satz eintragen"),
            icon: "dumbbell".into(),
            title: builtin_extension_title("silownia", lang),
            // (`crate::gym_set_item`; the plugin's `add-set` needs a workout's block.)
            action_kind: Some("app".into()),
            target: Some("quick-log-set".into()),
            tone: None,
            order: Some(10),
        },
        ExtensionContributionDto {
            extension: "nawyki".into(),
            extension_title: builtin_extension_title("nawyki", lang),
            id: "quick-checkin".into(),
            slot: "pageMenu".into(),
            label: label("Odznacz nawyk", "Check in habit", "Gewohnheit abhaken"),
            icon: "flame".into(),
            title: builtin_extension_title("nawyki", lang),
            action_kind: Some("command".into()),
            target: Some("tick".into()),
            tone: None,
            order: Some(20),
        },
    ]
}

/// Every item the extensions put into the app's places. `offers(extension, command)` tells which
/// commands a built-in has as it runs now: one with an edited source may have no such command, or
/// an item of its own with the same id, which replaces this one.
pub fn extensions_contributions(
    extension_enabled: &HashMap<String, bool>,
    vault_root: Option<&str>,
    offers: &dyn Fn(&str, &str) -> bool,
    overlay_contributions: &[ExtensionContributionDto],
    params: &ExtensionContributionsParams,
    lang: UiLanguage,
    revision: u64,
) -> ExtensionContributionsResult {
    let mut items: Vec<ExtensionContributionDto> = builtin_contributions(lang)
        .into_iter()
        .filter(|item| {
            crate::ext_registry::is_extension_enabled_for_vault(
                extension_enabled,
                vault_root,
                &item.extension,
                None,
            ) && (item.action_kind.as_deref() != Some("command")
                || item
                    .target
                    .as_deref()
                    .is_some_and(|command| offers(&item.extension, command)))
                && !overlay_contributions
                    .iter()
                    .any(|own| own.extension == item.extension && own.id == item.id)
        })
        .collect();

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

/// The menu item of its own that a button of an extension's sandbox view runs.
pub(crate) fn sandbox_action_item(extension_id: &str, action: &str) -> Option<&'static str> {
    match (canonical_ext_id(extension_id), action) {
        ("silownia", "log_set") => Some("quick-log-set"),
        ("nawyki", "quick_checkin") => Some("quick-checkin"),
        _ => None,
    }
}

/// The view of a built-in extension where no Luau VM draws it. `ran` is what the item behind the
/// pressed button ([`sandbox_action_item`]) came to.
pub fn extensions_sandbox_render_view(
    extension_enabled: &HashMap<String, bool>,
    vault_root: Option<&str>,
    index: Option<&VaultIndex>,
    params: &ExtensionSandboxRenderViewParams,
    ran: Option<ExtensionActivateContributionResult>,
    lang: UiLanguage,
    date: Date,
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
    let mut failed = false;

    if let Some(act) = params.action.as_deref() {
        logs.push(format!("action dispatched: {act}"));
    }
    if let Some(ran) = ran {
        failed = !ran.ok;
        message = Some(ran.message).filter(|m| !m.is_empty());
        question = ran.question;
    } else if let Some(act) = params.action.as_deref() {
        match act {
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
                failed = true;
                message = Some(match lang {
                    UiLanguage::Pl => format!("Ten widok nie ma akcji „{other}”."),
                    UiLanguage::De => format!("Diese Ansicht hat keine Aktion „{other}“."),
                    UiLanguage::En => format!("This view has no action “{other}”."),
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
                        "Powtórki interwałowe fiszek z notatek.",
                        "Spaced repetition of the flashcards in your notes.",
                        "Wiederholungen der Lernkarten aus deinen Notizen.",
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
                    ui_row(vec![ui_button(refresh_label, "refresh", false, "")], true),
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
        let tone = if failed { "warning" } else { "info" };
        children.push(ui_alert("", msg, tone));
    }

    let root = ui_stack(children);

    ExtensionSandboxRenderViewResult {
        ok: !failed,
        extension_id: cid.to_owned(),
        view_id,
        title,
        runtime: "wasm-sandbox".into(),
        root,
        logs,
        duration_ms: 1,
        error: message.clone().filter(|_| failed),
        message,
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
        let (macros, _) = load_all_macros(fs, vault_root, lang);
        let names: Vec<String> = macros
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
                    None,
                    lang,
                    date,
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
                action: Some("refresh".into()),
                payload: None,
            },
            None,
            UiLanguage::Pl,
            date,
        );
        assert_eq!(gym_pl.title, "Siłownia");
        assert_eq!(gym_pl.message.as_deref(), Some("Widok odświeżony"));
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
                action: None,
                payload: None,
            },
            None,
            UiLanguage::De,
            date,
        );
        assert_eq!(habits_de.title, "Gewohnheiten");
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
            None,
            UiLanguage::En,
            date,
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
                action: None,
                payload: None,
            },
            None,
            UiLanguage::Pl,
            date,
        );
        assert_eq!(flashcards_pl.title, "Fiszki");
        let flashcards_pl_json =
            serde_json::to_string(&flashcards_pl.root).expect("serialize root");
        assert!(flashcards_pl_json.contains("Powtórki interwałowe fiszek z notatek."));
    }

    #[test]
    fn sandbox_view_says_what_its_button_came_to() {
        let render = |id: &str, action: &str, ran: Option<(bool, &str)>| {
            extensions_sandbox_render_view(
                &HashMap::new(),
                None,
                None,
                &ExtensionSandboxRenderViewParams {
                    extension_id: id.into(),
                    view_id: None,
                    action: Some(action.into()),
                    payload: None,
                },
                ran.map(|(ok, message)| ExtensionActivateContributionResult {
                    ok,
                    message: message.into(),
                    open_destination: None,
                    open_page_id: None,
                    insert_text: None,
                    question: None,
                }),
                UiLanguage::Pl,
                Date::constant(2026, 12, 10),
            )
        };
        let shown = |view: &ExtensionSandboxRenderViewResult| {
            let children = view.root["children"].as_array().expect("children");
            let last = children.last().expect("an alert").clone();
            (last["tone"].clone(), last["text"].clone())
        };

        let done = render(
            "silownia",
            "log_set",
            Some((true, "Zapisano serię: Żabka 5 kg × 5")),
        );
        assert!(done.ok && done.error.is_none());
        assert_eq!(
            shown(&done),
            (json!("info"), json!("Zapisano serię: Żabka 5 kg × 5"))
        );
        let refused = render("nawyki", "quick_checkin", Some((false, "Nie ma polecenia")));
        assert!(!refused.ok);
        assert_eq!(refused.error.as_deref(), Some("Nie ma polecenia"));
        assert_eq!(
            shown(&refused),
            (json!("warning"), json!("Nie ma polecenia"))
        );
        // An action the view does not have did nothing, and says so.
        for (id, action) in [("fiszki", "make_flashcard"), ("silownia", "quick_checkin")] {
            assert_eq!(sandbox_action_item(id, action), None);
            let unknown = render(id, action, None);
            assert!(!unknown.ok, "{id}/{action}");
            assert_eq!(
                unknown.error,
                Some(format!("Ten widok nie ma akcji „{action}”."))
            );
        }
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
                action: Some("refresh".into()),
                payload: None,
            },
            None,
            UiLanguage::De,
            date,
        );
        assert!(view.ok);
        assert_eq!(view.title, "Lernkarten");
        assert_eq!(view.message.as_deref(), Some("Ansicht aktualisiert"));
        let shown = format!(
            "{} {}",
            serde_json::to_string(&view.root).expect("serialize root"),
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
        let mut runtime = ExtensionRuntimeState::new();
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
                    None,
                    lang,
                    date,
                );
                assert!(view.ok, "{id} ({lang:?})");
                assert_eq!(view.title, registry, "{id} ({lang:?})");
                assert_eq!(
                    extension_settings_schema(&mut runtime, id, lang)
                        .expect("built-in settings schema")
                        .1,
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

        // Contributions omit disabled extensions. (That none of them can be activated:
        // tests/extension_commands.rs.)
        let contribs = extensions_contributions(
            &enabled,
            None,
            &|_, _| true,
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
                None,
                UiLanguage::Pl,
                date,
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
            SavedSource {
                rel_path: "Plugins/Companion.md",
                id: "wasm:Plugins/Companion.md",
                source: &note_md,
            },
            None,
            1_797_156_000_000,
            UiLanguage::En,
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

    /// A notebook over `fs` whose device state (`LocalStore`) is saved in the notebook.
    fn settings_vault(fs: &std::sync::Arc<brulion_vault::MemFs>) -> Vault {
        fs.mkdir_p("/vault");
        let mut vault = Vault::new(
            "/vault",
            "/vault/.brulion/state",
            std::sync::Arc::clone(fs) as std::sync::Arc<dyn VaultFs>,
            std::sync::Arc::new(brulion_vault::SystemClock),
        );
        vault.open().expect("open vault");
        vault
    }

    /// What `brulion.setting` gives the built-in plugin `id` in a host opened now over the
    /// notebook's device state, as a command or a view opens one.
    fn plugin_reads_settings(
        fs: &std::sync::Arc<brulion_vault::MemFs>,
        id: &str,
    ) -> brulion_extensions::VariantMap {
        use std::cell::RefCell;
        use std::rc::Rc;
        let mut vault = settings_vault(fs);
        let index = brulion_notebook::build_index(&mut vault);
        let host = Rc::new(RefCell::new(
            brulion_extensions::notebookhost::NotebookHost::new(
                Rc::new(RefCell::new(vault)),
                Rc::new(RefCell::new(index)),
                brulion_extensions::notebookhost::Options::default(),
            ),
        ));
        let engine = brulion_wasm_plugins::WasmEngine::new();
        engine
            .start_with_engine(
                brulion_wasm_plugins::new_wasmi_engine(),
                host,
                brulion_wasm_plugins::WasmLimits::default(),
            )
            .expect("start the WASM engine");
        let plugin = brulion_wasm_plugins::builtin_wasm_plugin(id).expect("built-in plugin");
        let loaded = engine.load(&plugin);
        assert!(loaded.ok(), "{id} loads: {}", loaded.error);
        engine.setting_values(id)
    }

    const LEGACY_FAKE_SETTING_KEYS: &[&str] = &[
        "weightUnit",
        "restSeconds",
        "trackRpe",
        "workoutFolder",
        "showStreaks",
        "weeklyTarget",
        "dailyNewLimit",
        "targetRetention",
        "showTimer",
        "contextNotes",
        "confirmEdits",
    ];

    #[test]
    fn settings_rows_are_exactly_what_the_builtin_manifests_declare() {
        // Every row the dialog offers is one the plugin reads with `brulion.setting`: the gym's
        // rest and unit, the assistant's fewer tools; the habits and the flashcards declare none
        // (the flashcards' own settings are in Settings → Flashcards).
        let fs = std::sync::Arc::new(brulion_vault::MemFs::new());
        let mut vault = settings_vault(&fs);
        let mut runtime = ExtensionRuntimeState::new();
        let expected: [(&str, &[&str]); 4] = [
            ("silownia", &["rest", "unit"]),
            ("asystent", &["fewerTools"]),
            ("nawyki", &[]),
            ("fiszki", &[]),
        ];
        for lang in [UiLanguage::En, UiLanguage::Pl, UiLanguage::De] {
            for (id, keys) in expected {
                let res = extensions_get_settings(
                    &mut runtime,
                    Some(&mut vault),
                    &ExtensionSettingsParams {
                        extension_id: id.into(),
                    },
                    lang,
                )
                .expect("settings of a built-in");
                assert_eq!(res.extension_id, id);
                assert_eq!(res.title, builtin_extension_title(id, lang));
                let got: Vec<&str> = res.rows.iter().map(|r| r.key.as_str()).collect();
                assert_eq!(got, keys, "{id} ({lang:?})");
                for row in &res.rows {
                    assert!(
                        !LEGACY_FAKE_SETTING_KEYS.contains(&row.key.as_str()),
                        "{id}.{} is a key no plugin reads",
                        row.key
                    );
                    assert!(!row.label.is_empty());
                }
            }
        }

        // The gym's rows carry the manifest's kinds, defaults and options, in the UI language.
        let mut gym = |lang| {
            extensions_get_settings(
                &mut runtime,
                Some(&mut vault),
                &ExtensionSettingsParams {
                    extension_id: "gym".into(),
                },
                lang,
            )
            .expect("gym settings")
        };
        let en = gym(UiLanguage::En);
        assert_eq!(
            en.extension_id, "silownia",
            "aliases resolve to the plugin's id"
        );
        let rest = &en.rows[0];
        assert_eq!(
            (rest.kind.as_str(), rest.label.as_str(), rest.unit.as_str()),
            ("number", "Rest between sets", "s")
        );
        assert_eq!((rest.value.clone(), rest.step), (json!(120), Some(15.0)));
        let unit = &en.rows[1];
        assert_eq!(
            (unit.kind.as_str(), unit.value.clone()),
            ("choice", json!("kg"))
        );
        let choices: Vec<&str> = unit.choices.iter().map(|c| c.value.as_str()).collect();
        assert_eq!(choices, ["kg", "lb"]);
        assert_eq!(gym(UiLanguage::Pl).rows[0].label, "Przerwa między seriami");
        assert_eq!(gym(UiLanguage::De).rows[1].label, "Gewichtseinheit");
    }

    #[test]
    fn a_saved_setting_is_what_the_plugin_reads() {
        let fs = std::sync::Arc::new(brulion_vault::MemFs::new());
        let mut vault = settings_vault(&fs);
        let mut runtime = ExtensionRuntimeState::new();
        let before = plugin_reads_settings(&fs, "silownia");
        assert_eq!(
            before.get("unit").map(|v| v.to_qstring()),
            Some("kg".into())
        );

        for (key, value) in [("unit", json!("lb")), ("rest", json!(90))] {
            let res = extensions_set_setting(
                &mut runtime,
                &mut vault,
                &ExtensionSetSettingParams {
                    extension_id: "silownia".into(),
                    key: key.into(),
                    value,
                },
                UiLanguage::Pl,
            )
            .expect("save a declared setting");
            assert!(res.rows.iter().any(|r| r.key == key));
        }
        // (The shell saves the device store after the request: `crate::device_store`.)
        assert!(vault.store().flush());

        // Saved to the device state at once, under the key the plugin's host reads...
        let stored = vault.store_ref().get("extensions/settings/silownia");
        assert_eq!(
            brulion_qtjson::to_json(&stored, brulion_qtjson::JsonFormat::Compact),
            r#"{"rest":90,"unit":"lb"}"#
        );
        // ...and nothing goes to the old file no plugin read.
        assert!(
            fs.read("/vault/.brulion/ext-settings.json", 1 << 20)
                .ok()
                .flatten()
                .is_none()
        );
        // A plugin host opened now (a command, a view) reads the new values.
        let after = plugin_reads_settings(&fs, "silownia");
        assert_eq!(after.get("unit").map(|v| v.to_qstring()), Some("lb".into()));
        assert_eq!(
            after
                .get("rest")
                .map(brulion_extensions::VariantExt::to_f64),
            Some(90.0)
        );

        // The dialog reads them back, and a value the plugin itself stored too.
        let res = extensions_get_settings(
            &mut runtime,
            Some(&mut vault),
            &ExtensionSettingsParams {
                extension_id: "silownia".into(),
            },
            UiLanguage::En,
        )
        .expect("get");
        let values: Vec<JsonValue> = res.rows.iter().map(|r| r.value.clone()).collect();
        assert_eq!(values, [json!(90), json!("lb")]);

        // `null` puts one back to its default; reset puts back all and empties the key.
        let res = extensions_set_setting(
            &mut runtime,
            &mut vault,
            &ExtensionSetSettingParams {
                extension_id: "silownia".into(),
                key: "rest".into(),
                value: JsonValue::Null,
            },
            UiLanguage::En,
        )
        .expect("default again");
        assert_eq!(res.rows[0].value, json!(120));
        let res = extensions_reset_settings(
            &mut runtime,
            &mut vault,
            &ExtensionSettingsParams {
                extension_id: "silownia".into(),
            },
            UiLanguage::En,
        )
        .expect("reset");
        assert_eq!(res.rows[1].value, json!("kg"));
        assert!(
            vault
                .store_ref()
                .get("extensions/settings/silownia")
                .is_undefined()
        );
        assert!(vault.store().flush());
        let reset = plugin_reads_settings(&fs, "silownia");
        assert_eq!(reset.get("unit").map(|v| v.to_qstring()), Some("kg".into()));
    }

    #[test]
    fn a_value_written_by_the_plugin_shows_in_the_dialog() {
        // `brulion.setSetting` in another host saves the same key: the dialog reads it again.
        let fs = std::sync::Arc::new(brulion_vault::MemFs::new());
        let mut vault = settings_vault(&fs);
        let mut runtime = ExtensionRuntimeState::new();
        let _ = extensions_get_settings(
            &mut runtime,
            Some(&mut vault),
            &ExtensionSettingsParams {
                extension_id: "asystent".into(),
            },
            UiLanguage::En,
        )
        .expect("get");
        {
            let mut other = settings_vault(&fs);
            let mut value = brulion_qtjson::Object::new();
            value.insert("fewerTools", brulion_qtjson::Value::Bool(true));
            other.store().set(
                "extensions/settings/asystent",
                brulion_qtjson::Value::Object(value),
            );
            assert!(other.store().flush());
        }
        let res = extensions_get_settings(
            &mut runtime,
            Some(&mut vault),
            &ExtensionSettingsParams {
                extension_id: "asystent".into(),
            },
            UiLanguage::En,
        )
        .expect("get");
        assert_eq!(res.rows[0].value, json!(true));
    }

    #[test]
    fn undeclared_keys_paths_and_bad_values_are_refused_and_nothing_is_written() {
        let fs = std::sync::Arc::new(brulion_vault::MemFs::new());
        let mut vault = settings_vault(&fs);
        let mut runtime = ExtensionRuntimeState::new();
        let mut set = |key: &str, value: JsonValue, lang| {
            extensions_set_setting(
                &mut runtime,
                &mut vault,
                &ExtensionSetSettingParams {
                    extension_id: "silownia".into(),
                    key: key.into(),
                    value,
                },
                lang,
            )
        };
        // The fake folder row is gone: no key, no traversal, no absolute path is stored.
        for value in [
            "../../etc/zażółć",
            "/etc/passwd",
            "a/../b",
            "C:\\Windows",
            "Gym\0x",
        ] {
            let err = set("workoutFolder", json!(value), UiLanguage::En).expect_err(value);
            assert_eq!(err.code, "invalid_params", "{value}");
            assert_eq!(
                err.message, "“workoutFolder” is not a setting of Gym.",
                "{value}"
            );
        }
        let err = set("../../etc/zażółć", json!("x"), UiLanguage::Pl).expect_err("path as key");
        assert_eq!(
            err.message,
            "„../../etc/zażółć” nie jest ustawieniem rozszerzenia Siłownia."
        );
        for key in LEGACY_FAKE_SETTING_KEYS {
            assert!(set(key, json!(1), UiLanguage::En).is_err(), "{key}");
        }

        // Declared keys take only what fits their kind.
        let err = set("unit", json!("stone"), UiLanguage::De).expect_err("not an option");
        assert_eq!(
            err.message,
            "Gewichtseinheit: Wähle eine der Optionen: kg, lb."
        );
        let err = set("unit", json!("../lb"), UiLanguage::En).expect_err("not an option");
        assert_eq!(err.code, "invalid_params");
        let err = set("rest", json!("90"), UiLanguage::En).expect_err("not a number");
        assert_eq!(err.message, "Rest between sets: enter a number.");
        assert!(set("rest", json!(true), UiLanguage::En).is_err());
        assert!(set("rest", json!([90]), UiLanguage::En).is_err());

        assert!(
            vault
                .store_ref()
                .get("extensions/settings/silownia")
                .is_undefined(),
            "a refused value is never stored"
        );
        assert!(
            fs.read("/vault/.brulion/ext-settings.json", 1 << 20)
                .ok()
                .flatten()
                .is_none()
        );
    }

    #[test]
    fn declared_values_are_checked_by_kind() {
        let declared = parse_declared_settings(&[
            json!({ "key": "about", "kind": "heading", "label": "Reading" }),
            json!({ "key": "goal", "label": "Goal", "value": 12, "min": 1, "max": 50 }),
            json!({ "key": "token", "label": "Token", "value": "" }),
            json!({ "key": "on", "label": "On", "value": false }),
            json!({ "key": "period", "label": "Period", "options": ["month", "week"] }),
            json!({ "key": "run", "kind": "button", "label": "Run", "command": "x" }),
            json!({ "key": "bad key", "label": "Bad" }),
            json!({ "key": "goal", "label": "Twice" }),
            json!("not a table"),
        ]);
        let keys: Vec<&str> = declared.iter().map(|d| d.key.as_str()).collect();
        assert_eq!(keys, ["about", "goal", "token", "on", "period"]);
        assert_eq!(
            declared[4].default_value,
            json!("month"),
            "the first option"
        );
        let check = |i: usize, v: JsonValue| check_setting_value(&declared[i], &v, UiLanguage::En);
        assert!(check(1, json!(50)).is_ok());
        assert_eq!(
            check(1, json!(51)).unwrap_err(),
            "Goal: enter a number from 1 to 50."
        );
        assert!(check(1, json!(f64::MAX)).is_err());
        assert!(check(2, json!("zażółć gęślą jaźń")).is_ok());
        assert_eq!(
            check(2, json!("a\u{0}b")).unwrap_err(),
            "Token: control characters are not allowed."
        );
        assert!(check(2, json!("x".repeat(QuestionLimits::SETTING_TEXT + 1))).is_err());
        assert!(check(3, json!(true)).is_ok());
        assert!(check(3, json!("true")).is_err());
        assert!(check(4, json!("week")).is_ok());
        assert!(check(4, json!("day")).is_err());
        assert!(check(0, json!("x")).is_err(), "a heading has no value");
    }

    #[test]
    fn settings_of_extensions_other_than_the_builtins_are_an_explicit_error() {
        // A live extension (`app load qa-live`), a notebook page or a WASM plugin note: their
        // settings are not served here, which says so instead of claiming they have none.
        let fs = std::sync::Arc::new(brulion_vault::MemFs::new());
        let mut vault = settings_vault(&fs);
        let mut runtime = ExtensionRuntimeState::new();
        for id in ["qa-live", "page:Ext.md", "wasm:Plugins/Hello.md"] {
            let err = extensions_get_settings(
                &mut runtime,
                Some(&mut vault),
                &ExtensionSettingsParams {
                    extension_id: id.into(),
                },
                UiLanguage::En,
            )
            .expect_err(id);
            assert_eq!(err.code, "unsupported", "{id}");
            assert!(err.message.contains(id), "{}", err.message);
            assert!(!err.message.contains("not found"), "{}", err.message);
            let err = extensions_set_setting(
                &mut runtime,
                &mut vault,
                &ExtensionSetSettingParams {
                    extension_id: id.into(),
                    key: "x".into(),
                    value: json!(1),
                },
                UiLanguage::En,
            )
            .expect_err(id);
            assert_eq!(err.code, "unsupported", "{id}");
        }
        let err = extensions_get_settings(
            &mut runtime,
            None,
            &ExtensionSettingsParams {
                extension_id: "silownia".into(),
            },
            UiLanguage::En,
        )
        .expect_err("no notebook");
        assert_eq!(err.code, "vault_not_open");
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
            enable: None,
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
