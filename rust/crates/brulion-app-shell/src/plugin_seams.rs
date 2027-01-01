//! Execution bridge for ABI v2 Capability Seams (`importer`, `exporter`, `prompt-sections`,
//! `webhook-trigger`, and plugin `tools`) inside `AppShell` without compromising `AppShell: Send`.
//!
//! All seam execution runs inside a stack-local `WasmEngine` over cached `WasmiModule`s with
//! `no_writes = true` and suspends forbidden; every file persisted from an `importer` seam passes
//! strictly through vault-jail validation and [`crate::io_bridge::write_imported_files`] (enforcing
//! `.brulion/`/`.git/`/`.trash/` refusal and encrypted-day protection).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_host::Clock;
use brulion_index::VaultIndex;
use brulion_io::importer::ImportedFile;
use brulion_notebook::build_index;
use brulion_util::paths;
use brulion_vault::{Vault, VaultClock, VaultFs};
use brulion_wasm_plugins::{
    DecodedImporterFile, ExporterSeamInput, ImporterSeamInput, SeamInputFile, WasmEngine,
    WasmLimits, WasmPlugin, builtin_wasm_plugin, validate_exporter_output,
    validate_importer_output, variant_to_json,
};
use jiff::tz::TimeZone;
use serde_json::{Value as JsonValue, json};

use crate::ext_overlay::{ExtensionRuntimeState, builtin_module_hash, lang_code_of};
use crate::ext_registry::{
    builtin_extension_title, canonical_extension_id, is_extension_enabled_for_vault,
};
use crate::extensions_m9b::{ExtensionApproval, verify_extension_approval};
use crate::io_bridge::write_imported_files;
use crate::protocol::{
    IoExportPageParams, IoExportPageResult, IoFormatEntry, IoImportFilesParams,
    IoImportFilesResult, RegisteredSeamDto, RpcError, UiLanguage,
};

struct SeamVaultClock {
    clock: Arc<dyn Clock>,
    time_zone: TimeZone,
}

impl VaultClock for SeamVaultClock {
    fn now_ms(&self) -> i64 {
        self.clock.now_utc_ms()
    }

    fn time_zone(&self) -> TimeZone {
        self.time_zone.clone()
    }
}

/// Parses a plugin format ID (`"plugin:<plugin_id>:<key>"`) into `(plugin_id, key)`.
///
/// Uses `rsplit_once(':')` after stripping `"plugin:"` so vault plugin IDs containing a colon
/// (such as `plugin:wasm:Plugins/my.md:pocket-json`) parse unambiguously.
pub fn parse_plugin_format_id(id: &str) -> Option<(&str, &str)> {
    let rest = id.trim().strip_prefix("plugin:")?;
    let (plugin_id, key) = rest.rsplit_once(':')?;
    let plugin_id = plugin_id.trim();
    let key = key.trim();
    if plugin_id.is_empty() || key.is_empty() {
        return None;
    }
    Some((plugin_id, key))
}

/// Builds `IoFormatEntry` lists for enabled plugin `importer` and `exporter` seams so they appear
/// seamlessly in `io.formats`.
pub fn build_plugin_io_formats(
    seams: &[RegisteredSeamDto],
) -> (Vec<IoFormatEntry>, Vec<IoFormatEntry>) {
    let mut importers = Vec::new();
    let mut exporters = Vec::new();
    for s in seams {
        if !s.enabled {
            continue;
        }
        let entry = IoFormatEntry {
            id: format!("plugin:{}:{}", s.plugin_id, s.key),
            name: if s.label.trim().is_empty() {
                format!("{} ({})", s.key, s.plugin_name)
            } else {
                s.label.clone()
            },
            extensions: Vec::new(),
            description: format!("Plugin seam provided by {}", s.plugin_name),
        };
        match s.seam.as_str() {
            "importer" => importers.push(entry),
            "exporter" => exporters.push(entry),
            _ => {}
        }
    }
    (importers, exporters)
}

/// Validates a plugin-returned vault-relative import path against the vault jail:
/// rejects empty paths, NUL/control characters, absolute paths, Windows drive prefixes,
/// backslashes, `..` traversal segments, and hidden/internal directories (`.brulion/`, `.git/`,
/// `.trash/`, or any dot-prefixed segment).
pub fn validate_plugin_import_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty import path".to_string());
    }
    if trimmed.chars().any(char::is_control) {
        return Err(format!(
            "import path `{trimmed}` contains control characters"
        ));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(format!("import path `{trimmed}` must be vault-relative"));
    }
    if trimmed.contains('\\') {
        return Err(format!(
            "import path `{trimmed}` must not contain backslashes"
        ));
    }
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        return Err(format!(
            "import path `{trimmed}` must not contain a drive prefix"
        ));
    }
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!(
                "import path `{trimmed}` refused: parent directory traversal `..`"
            ));
        }
        if seg.starts_with('.') {
            return Err(format!(
                "import path `{trimmed}` refused: hidden/internal path `{seg}` is protected"
            ));
        }
    }
    let norm = paths::normalize(trimmed);
    if norm.is_empty() || paths::is_ignored(&norm) {
        return Err(format!(
            "import path `{trimmed}` refused: protected or ignored vault path"
        ));
    }
    Ok(norm)
}

/// Filters decoded plugin importer files through [`validate_plugin_import_path`], returning
/// `(safe_files, rejected_count)` and appending a warning for each rejected path.
pub fn filter_plugin_imported_files(
    decoded: Vec<DecodedImporterFile>,
    warnings: &mut Vec<String>,
) -> (Vec<ImportedFile>, usize) {
    let mut safe = Vec::with_capacity(decoded.len());
    let mut rejected = 0usize;
    for file in decoded {
        match validate_plugin_import_path(&file.path) {
            Ok(norm) => {
                let mut item = ImportedFile::new(&norm, file.data);
                item.append = file.append;
                safe.push(item);
            }
            Err(reason) => {
                warnings.push(reason);
                rejected += 1;
            }
        }
    }
    (safe, rejected)
}

/// Resolves a runnable (enabled + approved) WASM plugin's compiled module and metadata for seam
/// execution inside `AppShell`.
#[allow(clippy::too_many_arguments)]
fn resolve_runnable_seam_plugin(
    ext_runtime: &mut ExtensionRuntimeState,
    fs: &dyn VaultFs,
    vault_root: &str,
    index: &VaultIndex,
    enabled_map: &HashMap<String, bool>,
    restricted_mode: bool,
    plugin_id: &str,
    lang: UiLanguage,
) -> Result<(WasmPlugin, brulion_wasm_plugins::WasmiModule), RpcError> {
    let cid = canonical_extension_id(plugin_id);
    if let Some(mut wp) = builtin_wasm_plugin(cid) {
        if !is_extension_enabled_for_vault(enabled_map, Some(vault_root), cid, Some(index)) {
            return Err(RpcError::new(
                "forbidden",
                format!("Plugin `{cid}` is disabled"),
            ));
        }
        let hash = builtin_module_hash(cid, &wp);
        wp.name = builtin_extension_title(cid, lang);
        let module = ext_runtime
            .compile_or_cached(cid, &hash, &wp.bytes)
            .map_err(|e| RpcError::internal(format!("Failed compiling plugin `{cid}`: {e}")))?;
        return Ok((wp, module));
    }

    if restricted_mode {
        return Err(RpcError::new(
            "forbidden",
            format!("Plugin `{plugin_id}` is blocked in Restricted Mode"),
        ));
    }
    let Some(rel_path) = plugin_id.strip_prefix("wasm:") else {
        return Err(RpcError::not_found(format!("Unknown plugin `{plugin_id}`")));
    };
    if !is_extension_enabled_for_vault(enabled_map, Some(vault_root), plugin_id, Some(index)) {
        return Err(RpcError::new(
            "forbidden",
            format!("Plugin `{plugin_id}` is disabled"),
        ));
    }
    let approved = match verify_extension_approval(fs, vault_root, rel_path, Some(index)) {
        ExtensionApproval::Approved(a) => a,
        ExtensionApproval::NotApproved => {
            return Err(RpcError::new(
                "forbidden",
                format!("Plugin `{plugin_id}` requires device-local approval before running seams"),
            ));
        }
        ExtensionApproval::Blocked(err) => return Err(RpcError::new("forbidden", err)),
    };
    let (wp_page, bytes, hash) = approved
        .into_verified_wasm()
        .map_err(|err| RpcError::new("forbidden", err))?;
    let module = ext_runtime
        .compile_or_cached(plugin_id, &hash, &bytes)
        .map_err(|e| RpcError::internal(format!("Failed compiling plugin `{plugin_id}`: {e}")))?;
    let plugin = WasmPlugin::new(plugin_id, bytes)
        .permissions(wp_page.permissions)
        .named(wp_page.title);
    Ok((plugin, module))
}

#[allow(clippy::too_many_arguments)]
fn run_seam_in_readonly_engine(
    ext_runtime: &mut ExtensionRuntimeState,
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn Clock>,
    time_zone: TimeZone,
    vault_root: &str,
    state_dir: &str,
    plugin: &WasmPlugin,
    module: brulion_wasm_plugins::WasmiModule,
    seam: &str,
    key: &str,
    params: JsonValue,
    lang: UiLanguage,
) -> Result<JsonValue, RpcError> {
    let lang_code = lang_code_of(lang);
    let now_local = clock.now_local();
    let mut host_vault = Vault::new(
        vault_root,
        state_dir,
        fs,
        Arc::new(SeamVaultClock { clock, time_zone }),
    );
    host_vault.open().map_err(RpcError::io)?;
    let host_index = build_index(&mut host_vault);
    let options = HostOptions {
        now: Some(Rc::new(move || now_local)),
        language: lang_code.to_string(),
        ui_language: lang_code.to_string(),
        dry_run: true,
        update_index: false,
        ..HostOptions::default()
    };
    let host = Rc::new(RefCell::new(NotebookHost::new(
        Rc::new(RefCell::new(host_vault)),
        Rc::new(RefCell::new(host_index)),
        options,
    )));

    let engine = WasmEngine::new();
    engine
        .start_with_engine(
            ext_runtime.wasmi_engine().clone(),
            host,
            WasmLimits::default(),
        )
        .map_err(|e| RpcError::internal(format!("WASM engine failed: {e}")))?;
    let loaded = engine.load_compiled(plugin, module);
    if !loaded.ok() {
        return Err(RpcError::internal(loaded.error));
    }
    let res = engine.run_seam(&plugin.id, seam, key, params, None);
    if !res.ok() {
        return Err(RpcError::internal(if res.error.is_empty() {
            format!(
                "Seam `{seam}:{key}` in `{}` failed ({})",
                plugin.id,
                res.status.name()
            )
        } else {
            res.error
        }));
    }
    Ok(variant_to_json(&res.value))
}

/// Executes a plugin `importer` seam (`importerId = "plugin:<plugin_id>:<key>"`), validates every
/// returned path through the vault jail, and persists exclusively via
/// [`crate::io_bridge::write_imported_files`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn import_via_plugin_seam(
    ext_runtime: &mut ExtensionRuntimeState,
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn Clock>,
    time_zone: TimeZone,
    vault: &mut Vault,
    index: &mut VaultIndex,
    enabled_map: &HashMap<String, bool>,
    restricted_mode: bool,
    params: &IoImportFilesParams,
    lang: UiLanguage,
) -> Result<IoImportFilesResult, RpcError> {
    let (plugin_id, key) = parse_plugin_format_id(&params.importer_id).ok_or_else(|| {
        RpcError::invalid_params(format!(
            "Invalid plugin importer id: {}",
            params.importer_id
        ))
    })?;
    if params.files.is_empty() {
        return Err(RpcError::invalid_params("No input files provided"));
    }
    let vault_root = vault.root_path().to_string();
    let state_dir = vault.device_state_path().to_string();
    let (plugin, module) = resolve_runnable_seam_plugin(
        ext_runtime,
        fs.as_ref(),
        &vault_root,
        index,
        enabled_map,
        restricted_mode,
        plugin_id,
        lang,
    )?;

    let target_folder = params
        .target_folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(paths::normalize)
        .unwrap_or_else(|| "Imported".to_string());
    let dry_run = params.dry_run.unwrap_or(false);

    let seam_input = ImporterSeamInput {
        files: params
            .files
            .iter()
            .map(|f| SeamInputFile {
                path: f.path.clone(),
                content_base64: f.content_base64.clone(),
            })
            .collect(),
        target_folder: target_folder.clone(),
        options: json!({}),
    };
    let raw_value = run_seam_in_readonly_engine(
        ext_runtime,
        fs,
        clock,
        time_zone,
        &vault_root,
        &state_dir,
        &plugin,
        module,
        "importer",
        key,
        serde_json::to_value(&seam_input).unwrap_or(JsonValue::Null),
        lang,
    )?;
    let (decoded, mut warnings) =
        validate_importer_output(&raw_value).map_err(RpcError::internal)?;
    let (safe_files, rejected) = filter_plugin_imported_files(decoded, &mut warnings);
    let counts = write_imported_files(vault, index, &safe_files, dry_run, &mut warnings);

    Ok(IoImportFilesResult {
        importer_id: params.importer_id.clone(),
        dry_run,
        imported_pages: counts.imported_pages,
        imported_assets: counts.imported_assets,
        skipped: counts.skipped + rejected,
        sample_paths: counts.sample_paths,
        warnings,
        target_folder,
    })
}

/// Executes a plugin `exporter` seam (`format = "plugin:<plugin_id>:<key>"`), sanitizes its
/// returned filename (basename only), and enforces [`brulion_wasm_plugins::MAX_IPC_BYTES`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn export_via_plugin_seam(
    ext_runtime: &mut ExtensionRuntimeState,
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn Clock>,
    time_zone: TimeZone,
    vault: &mut Vault,
    index: &VaultIndex,
    enabled_map: &HashMap<String, bool>,
    restricted_mode: bool,
    params: &IoExportPageParams,
    lang: UiLanguage,
) -> Result<IoExportPageResult, RpcError> {
    let (plugin_id, key) = parse_plugin_format_id(&params.format).ok_or_else(|| {
        RpcError::invalid_params(format!("Invalid plugin exporter format: {}", params.format))
    })?;
    let norm = paths::normalize(params.page_id.trim());
    if norm.is_empty() {
        return Err(RpcError::invalid_params("pageId is required"));
    }
    let markdown = vault
        .read_text(&norm)
        .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
    let title = paths::page_title(&norm).to_string();

    let mut fm_map = serde_json::Map::new();
    if let Some(note) = index.note(&norm) {
        for (k, v) in &note.frontmatter {
            fm_map.insert(k.clone(), variant_to_json(v));
        }
    }

    let vault_root = vault.root_path().to_string();
    let state_dir = vault.device_state_path().to_string();
    let (plugin, module) = resolve_runnable_seam_plugin(
        ext_runtime,
        fs.as_ref(),
        &vault_root,
        index,
        enabled_map,
        restricted_mode,
        plugin_id,
        lang,
    )?;

    let seam_input = ExporterSeamInput {
        page_id: norm.clone(),
        title: title.clone(),
        markdown,
        frontmatter: JsonValue::Object(fm_map),
        language: lang_code_of(lang).to_string(),
        options: json!({
            "paperSize": params.paper_size,
            "marginMm": params.margin_mm,
            "includeToc": params.include_toc,
            "pageNumbers": params.page_numbers,
        }),
    };
    let raw_value = run_seam_in_readonly_engine(
        ext_runtime,
        fs,
        clock,
        time_zone,
        &vault_root,
        &state_dir,
        &plugin,
        module,
        "exporter",
        key,
        serde_json::to_value(&seam_input).unwrap_or(JsonValue::Null),
        lang,
    )?;

    let fallback_name = format!("{title}.txt");
    let (validated, size_bytes) =
        validate_exporter_output(&raw_value, &fallback_name).map_err(RpcError::internal)?;

    Ok(IoExportPageResult {
        format: params.format.clone(),
        file_name: validated.file_name,
        mime_type: validated.mime_type,
        content_base64: validated.content_base64,
        size_bytes,
        protected: false,
        warnings: validated.warnings,
    })
}
