//! Gym workout tracker, plans, Epley 1RM progress, weekly muscle volume, body weight log with
//! Hacker's Diet exponential trend, and exercise media (`docs/SYNTAX.md` §5).
//!
//! All five notebook-backed `gym.*` methods (`gym.summary`, `gym.logSet`, `gym.startPlan`,
//! `gym.toggleExercise`, `gym.logWeight`) and `own_exercises` delegate directly to the `silownia`
//! WebAssembly plugin (`plugins/silownia/` via `brulion-wasm-plugins`), or to a device-approved
//! user plugin note in `Plugins/` / `Wtyczki/` / `Erweiterungen/` with `overrides: silownia`.
//!
//! Runs identically across Desktop Tauri, Android Tauri, and Browser WebAssembly (`src-wasm`) over
//! `VaultFs` + `NotebookHost` (`dry_run: true`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

use brulion_dates::{Date, iso_date, parse_iso_date};
use brulion_extensions::Host;
use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::notebookhost::{DryWrite, NotebookHost, Options as HostOptions};
use brulion_extensions::{Variant, VariantMap, vtext};
use brulion_index::VaultIndex;
use brulion_markdown::is_encrypted_note_path;
use brulion_notebook::{DayNote, build_index, day_note};
use brulion_util::paths;
use brulion_vault::{ChangeSource, MemFs, Vault, VaultClock, VaultFs, WriteOutcome};
use brulion_wasm_plugins::{
    WasmEngine, WasmLimits, WasmPlugin, WasmiEngine, WasmiModule, builtin_wasm_plugin,
    compile_module, is_wasm_plugin_folder, is_wasm_plugin_page, json_to_variant, new_wasmi_engine,
    read_wasm_plugin_page, variant_to_json,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde_json::{Map, Value as JsonValue, json};

use crate::ext_overlay::builtin_module_hash;
use crate::ext_registry::{builtin_extension_title, canonical_extension_id};
use crate::extensions_m9b::{
    ExtensionApproval, stored_extension_settings, verify_extension_approval,
};
use crate::open_notes::OpenNotes;
use crate::planning::PlanningContext;
use crate::protocol::{
    GymLogSetParams, GymLogWeightParams, GymMutationResult, GymSetDto, GymStartPlanParams,
    GymSummaryParams, GymSummaryResult, GymToggleExerciseParams, GymUnit, RpcError, UiLanguage,
};

const GYM_ID: &str = "silownia";
const MAX_CACHED_MODULES: usize = 16;
const MAX_NOTE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_LOG_WEIGHT: f64 = 500.0;
const MAX_SETS_COUNT: u32 = 50;

/// An exercise of the notebook, with the set its next one starts from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OwnExercise {
    pub name: String,
    pub last: Option<GymSetDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OwnExerciseWire {
    name: String,
    #[serde(default)]
    last: Option<GymSetDto>,
}

struct GymWasmCache {
    engine: WasmiEngine,
    modules: HashMap<(String, String), WasmiModule>,
}

fn wasm_cache() -> &'static Mutex<GymWasmCache> {
    static CACHE: OnceLock<Mutex<GymWasmCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(GymWasmCache {
            engine: new_wasmi_engine(),
            modules: HashMap::new(),
        })
    })
}

fn compile_cached(
    id: &str,
    hash: &str,
    bytes: &[u8],
) -> Result<(WasmiEngine, WasmiModule), String> {
    let mut cache = wasm_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let engine = cache.engine.clone();
    let key = (id.to_owned(), hash.to_owned());
    if let Some(module) = cache.modules.get(&key) {
        return Ok((engine, module.clone()));
    }
    let module = compile_module(&engine, id, bytes)?;
    if cache.modules.len() >= MAX_CACHED_MODULES {
        cache.modules.clear();
    }
    cache.modules.insert(key, module.clone());
    Ok((engine, module))
}

#[derive(Debug)]
struct FixedVaultClock {
    now_ms: i64,
    time_zone: TimeZone,
}

impl VaultClock for FixedVaultClock {
    fn now_ms(&self) -> i64 {
        self.now_ms
    }
    fn time_zone(&self) -> TimeZone {
        self.time_zone.clone()
    }
}

struct ResolvedGymPlugin {
    plugin: WasmPlugin,
    hash: String,
    is_override: bool,
}

/// Finds device-approved WASM plugin notes in `Plugins/` / `Wtyczki/` / `Erweiterungen/` that
/// declare `overrides: silownia`, deterministically sorted by relative path.
fn approved_override_plugins(
    vault: &Vault,
    index: &VaultIndex,
    language: UiLanguage,
) -> Vec<ResolvedGymPlugin> {
    let fs = vault.fs();
    let root = vault.root_path();
    let mut paths_found: Vec<String> = Vec::new();
    for path in index.paths().iter() {
        let rel = path.as_ref();
        if !is_wasm_plugin_folder(rel) {
            continue;
        }
        let Some(note) = index.note(rel) else {
            continue;
        };
        let content_arc = index.content(rel);
        let content = content_arc.as_deref().unwrap_or("");
        if !is_wasm_plugin_page(rel, note, content) {
            continue;
        }
        let wp = read_wasm_plugin_page(rel, note, content);
        if canonical_extension_id(&wp.overrides) == GYM_ID {
            paths_found.push(rel.to_owned());
        }
    }
    paths_found.sort();

    let mut out = Vec::new();
    for rel in paths_found {
        let ExtensionApproval::Approved(approved) =
            verify_extension_approval(fs.as_ref(), root, &rel, Some(index))
        else {
            continue;
        };
        let Ok((wp, bytes, hash)) = approved.into_verified_wasm() else {
            continue;
        };
        let mut plugin = WasmPlugin::new(format!("wasm:{rel}"), bytes)
            .permissions(wp.permissions)
            .named(if wp.title.trim().is_empty() {
                builtin_extension_title(GYM_ID, language)
            } else {
                wp.title
            });
        if plugin.data.is_empty() {
            plugin.data = builtin_extension(GYM_ID).data;
        }
        out.push(ResolvedGymPlugin {
            plugin,
            hash,
            is_override: true,
        });
    }
    out
}

fn builtin_gym_plugin(language: UiLanguage) -> Result<ResolvedGymPlugin, String> {
    let mut plugin = builtin_wasm_plugin(GYM_ID)
        .ok_or_else(|| "Built-in silownia plugin unavailable".to_owned())?;
    let hash = builtin_module_hash(GYM_ID, &plugin);
    plugin.name = builtin_extension_title(GYM_ID, language);
    if plugin.data.is_empty() {
        plugin.data = builtin_extension(GYM_ID).data;
    }
    Ok(ResolvedGymPlugin {
        plugin,
        hash,
        is_override: false,
    })
}

fn gym_plugin_candidates(
    vault: &Vault,
    index: &VaultIndex,
    language: UiLanguage,
) -> Result<Vec<ResolvedGymPlugin>, String> {
    let mut candidates = approved_override_plugins(vault, index, language);
    candidates.push(builtin_gym_plugin(language)?);
    Ok(candidates)
}

fn lang_code(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "pl",
        UiLanguage::De => "de",
        UiLanguage::En => "en",
    }
}

fn vault_abs(vault_root: &str, rel: &str) -> String {
    format!("{}/{}", vault_root.trim_end_matches('/'), rel)
}

fn stored_settings_unit(vault: &mut Vault) -> GymUnit {
    match stored_extension_settings(vault, GYM_ID)
        .get("unit")
        .and_then(|v| v.as_str())
    {
        Some("lb") => GymUnit::Lb,
        _ => GymUnit::Kg,
    }
}

fn unit_label(unit: GymUnit) -> &'static str {
    match unit {
        GymUnit::Kg => "kg",
        GymUnit::Lb => "lb",
    }
}

fn seed_dry_settings(
    host: &mut NotebookHost,
    settings: &serde_json::Map<String, JsonValue>,
    plugin_id: &str,
) {
    for (key, value) in settings {
        if let Ok(variant) = json_to_variant(value) {
            let _ = host.set_setting(GYM_ID, key, &variant);
            if plugin_id != GYM_ID {
                let _ = host.set_setting(plugin_id, key, &variant);
            }
        }
    }
}

struct PluginCommandOutput {
    value: JsonValue,
    dry_writes: Vec<DryWrite>,
}

/// Runs `command` with `args` against a dry-run `NotebookHost` backed by `fs`/`vault_root`.
/// Tries any approved `overrides: silownia` plugin that declares `command`, falling back to the
/// built-in `silownia.wasm` plugin.
#[allow(clippy::too_many_arguments)]
fn run_gym_plugin_with_fallback(
    fs: Arc<dyn VaultFs>,
    vault_root: &str,
    state_dir: &str,
    settings: &serde_json::Map<String, JsonValue>,
    candidates: &[ResolvedGymPlugin],
    command: &str,
    args: JsonValue,
    now_local: DateTime,
    time_zone: TimeZone,
    language: UiLanguage,
) -> Result<PluginCommandOutput, String> {
    let now_ms = time_zone
        .to_ambiguous_zoned_datetime(now_local)
        .compatible()
        .map(|z| z.timestamp().as_millisecond())
        .unwrap_or(0);
    let code = lang_code(language);
    let args_variant = json_to_variant(&args).unwrap_or_else(|_| Variant::Map(VariantMap::new()));
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(""));
    ctx.insert("selection".into(), vtext(""));
    ctx.insert("args".into(), args_variant);

    let mut last_err = None;
    for candidate in candidates {
        let (wasmi_engine, module) = compile_cached(
            &candidate.plugin.id,
            &candidate.hash,
            &candidate.plugin.bytes,
        )?;
        let mut host_vault = Vault::new(
            vault_root,
            state_dir,
            Arc::clone(&fs),
            Arc::new(FixedVaultClock {
                now_ms,
                time_zone: time_zone.clone(),
            }),
        );
        host_vault.open().map_err(|e| e.to_string())?;
        let host_index = build_index(&mut host_vault);
        let host = Rc::new(RefCell::new(NotebookHost::new(
            Rc::new(RefCell::new(host_vault)),
            Rc::new(RefCell::new(host_index)),
            HostOptions {
                now: Some(Rc::new(move || now_local)),
                language: code.to_owned(),
                ui_language: code.to_owned(),
                dry_run: true,
                update_index: true,
                ..HostOptions::default()
            },
        )));
        seed_dry_settings(&mut host.borrow_mut(), settings, &candidate.plugin.id);

        let engine = WasmEngine::new();
        engine.start_with_engine(
            wasmi_engine,
            Rc::clone(&host) as Rc<RefCell<dyn Host>>,
            WasmLimits::default(),
        )?;
        let loaded = engine.load_compiled(&candidate.plugin, module);
        if !loaded.ok() {
            let err = loaded.error;
            if candidate.is_override {
                log::warn!(
                    "gym override '{}' failed to load: {err}",
                    candidate.plugin.id
                );
                last_err = Some(err);
                continue;
            }
            return Err(err);
        }
        if candidate.is_override && !engine.commands().iter().any(|c| c.name == command) {
            continue;
        }
        let res = engine.run_command(&candidate.plugin.id, command, &ctx);
        if !res.ok() {
            let err = if res.error.is_empty() {
                format!(
                    "Gym plugin command '{command}' failed ({})",
                    res.status.name()
                )
            } else {
                res.error
            };
            return Err(err);
        }
        let dry_writes = host.borrow().dry_writes().to_vec();
        return Ok(PluginCommandOutput {
            value: variant_to_json(&res.value),
            dry_writes,
        });
    }

    Err(last_err.unwrap_or_else(|| format!("No gym plugin could handle '{command}'")))
}

fn empty_summary(today: Date, unit: GymUnit) -> GymSummaryResult {
    GymSummaryResult {
        today: iso_date(today),
        unit,
        rest_seconds: 120,
        today_workouts: Vec::new(),
        recent_workouts: Vec::new(),
        plans: Vec::new(),
        progress: Vec::new(),
        volume: Vec::new(),
        weigh_ins: Vec::new(),
        catalog: Vec::new(),
        exercise_media: Vec::new(),
    }
}

fn run_summary_raw(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &GymSummaryParams,
    today: Date,
    language: UiLanguage,
) -> Result<JsonValue, String> {
    let settings = stored_extension_settings(vault, GYM_ID);
    let candidates = gym_plugin_candidates(vault, index, language)?;
    let mut args = Map::new();
    args.insert("date".into(), json!(iso_date(today)));
    if let Some(unit) = params.unit {
        args.insert("unit".into(), json!(unit_label(unit)));
    }
    if let Some(weeks) = params.weeks {
        args.insert("weeks".into(), json!(weeks.clamp(1, 26)));
    }
    let output = run_gym_plugin_with_fallback(
        vault.fs(),
        vault.root_path(),
        vault.device_state_path(),
        &settings,
        &candidates,
        "summary",
        JsonValue::Object(args),
        today.at(12, 0, 0, 0),
        TimeZone::UTC,
        language,
    )?;
    if output.value.get("ok").and_then(JsonValue::as_bool) == Some(false) {
        let msg = output
            .value
            .get("message")
            .and_then(JsonValue::as_str)
            .unwrap_or("gym summary failed");
        return Err(msg.to_owned());
    }
    Ok(output.value)
}

/// The notebook's own exercises and the unit of their weights, read directly from `silownia`'s
/// `summary` command.
pub(crate) fn own_exercises(
    vault: &mut Vault,
    index: &VaultIndex,
    today: Date,
) -> (GymUnit, Vec<OwnExercise>) {
    let unit = stored_settings_unit(vault);
    let Ok(raw) = run_summary_raw(
        vault,
        index,
        &GymSummaryParams::default(),
        today,
        UiLanguage::En,
    ) else {
        return (unit, Vec::new());
    };
    let resolved_unit = match raw.get("unit").and_then(JsonValue::as_str) {
        Some("lb") => GymUnit::Lb,
        Some("kg") => GymUnit::Kg,
        _ => unit,
    };
    let own = raw
        .get("ownExercises")
        .cloned()
        .and_then(|v| serde_json::from_value::<Vec<OwnExerciseWire>>(v).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|w| OwnExercise {
            name: w.name,
            last: w.last,
        })
        .collect();
    (resolved_unit, own)
}

/// Build the complete `gym.summary` snapshot by delegating to `silownia.wasm` (or an approved
/// overriding plugin note with `overrides: silownia`).
pub fn build_gym_summary(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &GymSummaryParams,
    today: Date,
    language: UiLanguage,
) -> GymSummaryResult {
    let fallback_unit = params.unit.unwrap_or_else(|| stored_settings_unit(vault));
    let raw = match run_summary_raw(vault, index, params, today, language) {
        Ok(v) => v,
        Err(err) => {
            log::warn!("gym.summary plugin call failed: {err}");
            return empty_summary(today, fallback_unit);
        }
    };
    match serde_json::from_value::<GymSummaryResult>(raw) {
        Ok(summary) => summary,
        Err(err) => {
            log::warn!("gym.summary failed to decode plugin result: {err}");
            empty_summary(today, fallback_unit)
        }
    }
}

/// Checks that an existing file at `rel` is readable and valid UTF-8 before running a mutation.
fn precheck_existing_note(vault: &mut Vault, rel: &str) -> Result<(), RpcError> {
    if !vault.exists(rel) {
        return Ok(());
    }
    let abs = vault_abs(vault.root_path(), rel);
    let fs = vault.fs();
    let bytes = match fs.read(&abs, MAX_NOTE_BYTES) {
        Ok(Some(b)) => b,
        Ok(None) => return Ok(()),
        Err(err) => {
            return Err(RpcError::io(format!("Cannot read the note {rel}: {err}")));
        }
    };
    if std::str::from_utf8(&bytes).is_err() {
        return Err(RpcError::invalid_params(format!(
            "The note {rel} is not valid UTF-8 text"
        )));
    }
    Ok(())
}

/// Builds a temporary `MemFs` overlay mirroring the vault's Markdown files with one decrypted
/// encrypted note materialized as plain `.md` at `shadow_rel`, so the sandboxed plugin can run
/// identically on unlocked `.mdenc` notes without plaintext ever touching disk.
fn build_decrypted_overlay_fs(
    vault: &mut Vault,
    shadow_rel: &str,
) -> Result<(MemFs, String), RpcError> {
    let mem = MemFs::new();
    let root = "/vault";
    let state = "/state";
    if !mem.mkdir_p(root) || !mem.mkdir_p(state) {
        return Err(RpcError::io("Failed to initialize in-memory vault overlay"));
    }
    let src_fs = vault.fs();
    let src_root = vault.root_path().to_owned();
    let cfg_abs = vault_abs(&src_root, ".brulion/config.json");
    if let Ok(Some(cfg_bytes)) = src_fs.read(&cfg_abs, 4 * 1024 * 1024) {
        let _ = mem.write_file(&format!("{root}/.brulion/config.json"), &cfg_bytes, None);
    }
    for stat in vault.markdown_files() {
        if is_encrypted_note_path(&stat.path) {
            continue;
        }
        let abs = vault_abs(&src_root, &stat.path);
        if let Ok(mut reader) = src_fs.open_read(&abs) {
            let mut buf = Vec::new();
            if reader.read_to_end(&mut buf).is_ok() {
                let _ = mem.write_file(&format!("{root}/{}", stat.path), &buf, None);
            }
        }
    }
    let _ = shadow_rel;
    Ok((mem, root.to_owned()))
}

enum TargetNote {
    Plain,
    EncryptedUnlocked {
        enc_path: String,
        shadow_path: String,
    },
}

fn prepare_day_target(notes: &mut OpenNotes<'_>, day: Date) -> Result<TargetNote, RpcError> {
    match day_note(notes.vault, day) {
        DayNote::Encrypted(enc) => {
            if notes.unlocked_text(&enc.path)?.is_none() {
                notes.check_day(day)?;
                return Err(RpcError::invalid_params(format!(
                    "The daily note is encrypted and locked: {}",
                    enc.path
                )));
            }
            let shadow_path = enc
                .path
                .strip_suffix("enc")
                .map(str::to_owned)
                .unwrap_or_else(|| format!("journals/{}.md", iso_date(day)));
            Ok(TargetNote::EncryptedUnlocked {
                enc_path: enc.path,
                shadow_path,
            })
        }
        other => {
            let path = other.to_open().to_owned();
            if !path.is_empty() {
                precheck_existing_note(notes.vault, &path)?;
            }
            Ok(TargetNote::Plain)
        }
    }
}

fn map_plugin_error(value: &JsonValue) -> RpcError {
    let code = value
        .get("error")
        .and_then(JsonValue::as_str)
        .unwrap_or("bad_argument");
    let message = value
        .get("message")
        .and_then(JsonValue::as_str)
        .unwrap_or("Gym command failed")
        .to_owned();
    match code {
        "not_found" => RpcError::not_found(message),
        "read_only" | "write_failed" | "stale" | "internal" => RpcError::io(message),
        _ => RpcError::invalid_params(message),
    }
}

fn apply_plain_dry_writes(notes: &mut OpenNotes<'_>, writes: &[DryWrite]) -> Result<(), RpcError> {
    if writes.is_empty() {
        return Ok(());
    }
    for w in writes {
        if w.existed {
            let outcome = notes.vault.replace_text_if_unchanged(
                &w.path,
                &w.after,
                &w.before,
                ChangeSource::User,
            );
            match outcome {
                WriteOutcome::Written => {}
                WriteOutcome::Changed => {
                    notes.sync_events();
                    return Err(RpcError::io(format!(
                        "The note changed while editing: {}",
                        w.path
                    )));
                }
                WriteOutcome::Failed => {
                    return Err(RpcError::io(format!(
                        "Cannot write the note {}: {}",
                        w.path,
                        notes.vault.error_string()
                    )));
                }
            }
        } else if !notes
            .vault
            .write_text(&w.path, &w.after, ChangeSource::User)
        {
            return Err(RpcError::io(format!(
                "Cannot write the note {}: {}",
                w.path,
                notes.vault.error_string()
            )));
        }
    }
    notes.sync_events();
    Ok(())
}

fn execute_mutation_command(
    notes: &mut OpenNotes<'_>,
    ctx: &PlanningContext,
    command: &str,
    args: JsonValue,
    target: &TargetNote,
    target_day: Option<Date>,
    override_page_id: Option<&str>,
) -> Result<(JsonValue, String), RpcError> {
    let settings = stored_extension_settings(notes.vault, GYM_ID);
    let candidates = gym_plugin_candidates(notes.vault, notes.index, ctx.language)
        .map_err(RpcError::internal)?;

    match target {
        TargetNote::Plain => {
            let output = run_gym_plugin_with_fallback(
                notes.vault.fs(),
                notes.vault.root_path(),
                notes.vault.device_state_path(),
                &settings,
                &candidates,
                command,
                args,
                ctx.now_local,
                ctx.tz.clone(),
                ctx.language,
            )
            .map_err(RpcError::internal)?;
            if output.value.get("ok").and_then(JsonValue::as_bool) != Some(true) {
                if output.value.get("error").and_then(JsonValue::as_str) == Some("encrypted") {
                    if let Some(day) = target_day {
                        notes.check_day(day)?;
                    }
                    if let Some(path) = override_page_id {
                        let title = crate::security::note_display_title(path);
                        return Err(crate::security::note_locked_error(&title, notes.language));
                    }
                }
                return Err(map_plugin_error(&output.value));
            }
            apply_plain_dry_writes(notes, &output.dry_writes)?;
            let page_id = override_page_id
                .map(str::to_owned)
                .or_else(|| {
                    output
                        .value
                        .get("pageId")
                        .and_then(JsonValue::as_str)
                        .map(str::to_owned)
                })
                .or_else(|| output.dry_writes.last().map(|w| w.path.clone()))
                .unwrap_or_default();
            Ok((output.value, page_id))
        }
        TargetNote::EncryptedUnlocked {
            enc_path,
            shadow_path,
        } => {
            let (overlay_fs, overlay_root) = build_decrypted_overlay_fs(notes.vault, shadow_path)?;
            let shadow_norm = paths::normalize(shadow_path);
            let changed = notes.change_note(enc_path, |_, current_plain| {
                // Stage the freshly decrypted text inside the in-memory overlay on every retry so
                // concurrent sync edits are preserved instead of overwritten.
                if !overlay_fs.write_file(
                    &format!("{overlay_root}/{shadow_path}"),
                    current_plain.as_bytes(),
                    None,
                ) {
                    return Err(RpcError::io("Failed to stage decrypted note in memory"));
                }
                let output = run_gym_plugin_with_fallback(
                    Arc::new(overlay_fs.clone()),
                    &overlay_root,
                    "/state",
                    &settings,
                    &candidates,
                    command,
                    args.clone(),
                    ctx.now_local,
                    ctx.tz.clone(),
                    ctx.language,
                )
                .map_err(RpcError::internal)?;
                if output.value.get("ok").and_then(JsonValue::as_bool) != Some(true) {
                    return Err(map_plugin_error(&output.value));
                }
                let next_text = output
                    .dry_writes
                    .iter()
                    .find(|w| paths::normalize(&w.path) == shadow_norm)
                    .map(|w| w.after.clone())
                    .unwrap_or_else(|| current_plain.to_owned());
                Ok((next_text, output.value))
            })?;
            Ok((changed.made, enc_path.clone()))
        }
    }
}

/// Log or append a set for an exercise into the target day's `#trening` / `#workout` block via
/// the `silownia` WASM plugin (`log-set`).
pub fn log_gym_set(
    notes: &mut OpenNotes<'_>,
    params: &GymLogSetParams,
    ctx: &PlanningContext,
) -> Result<GymMutationResult, RpcError> {
    let exercise = exercise_name(&params.exercise);
    if exercise.is_empty() {
        return Err(RpcError::invalid_params("Exercise name cannot be empty"));
    }

    let today = ctx.now_local.date();
    let target_day = params
        .date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(parse_iso_date)
        .unwrap_or(today);
    let unit = params
        .unit
        .unwrap_or_else(|| stored_settings_unit(notes.vault));
    let target = prepare_day_target(notes, target_day)?;

    let mut args = Map::new();
    args.insert("exercise".into(), json!(exercise));
    args.insert("date".into(), json!(iso_date(target_day)));
    args.insert("unit".into(), json!(unit_label(unit)));
    args.insert("bodyweight".into(), json!(params.bodyweight));
    args.insert("done".into(), json!(params.done.unwrap_or(true)));
    if let Some(w) = params.weight.filter(|v| {
        v.is_finite()
            && if params.bodyweight {
                v.abs() > 0.01
            } else {
                *v > 0.0
            }
    }) {
        args.insert("weight".into(), json!(w));
    }
    if let Some(reps) = params.reps.filter(|&r| r > 0) {
        args.insert("reps".into(), json!(reps));
    }
    if let Some(sc) = params.sets_count {
        args.insert("setsCount".into(), json!(sc.clamp(1, MAX_SETS_COUNT)));
    }
    if let Some(rpe) = params
        .rpe
        .filter(|v| v.is_finite() && (1.0..=10.0).contains(v))
    {
        args.insert("rpe".into(), json!(rpe));
    }
    if let Some(sec) = params.duration_sec.filter(|&s| s > 0) {
        args.insert("durationSec".into(), json!(sec));
    }
    if let Some(km) = params.distance_km.filter(|v| v.is_finite() && *v > 0.0) {
        args.insert("distanceKm".into(), json!(km));
    }
    if let Some(title) = params
        .workout_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        args.insert("workoutTitle".into(), json!(title));
    }

    let (value, page_id) = execute_mutation_command(
        notes,
        ctx,
        "log-set",
        JsonValue::Object(args),
        &target,
        Some(target_day),
        None,
    )?;
    let rest_seconds = value
        .get("restSeconds")
        .and_then(JsonValue::as_u64)
        .map(|v| v as u32);
    let summary = build_gym_summary(
        notes.vault,
        notes.index,
        &GymSummaryParams {
            unit: Some(unit),
            weeks: None,
        },
        today,
        ctx.language,
    );

    Ok(GymMutationResult {
        ok: true,
        page_id,
        summary,
        rest_seconds,
    })
}

/// Start a workout from a `#plan-treningowy` / `#workout-plan` page by delegating to `silownia`'s
/// `start-plan` command.
pub fn start_gym_plan(
    notes: &mut OpenNotes<'_>,
    params: &GymStartPlanParams,
    ctx: &PlanningContext,
) -> Result<GymMutationResult, RpcError> {
    let today = ctx.now_local.date();
    let target_day = params
        .date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(parse_iso_date)
        .unwrap_or(today);
    let unit = params
        .unit
        .unwrap_or_else(|| stored_settings_unit(notes.vault));
    let target = prepare_day_target(notes, target_day)?;

    let args = json!({
        "planPageId": params.plan_page_id,
        "date": iso_date(target_day),
        "unit": unit_label(unit),
    });
    let (_, page_id) = execute_mutation_command(
        notes,
        ctx,
        "start-plan",
        args,
        &target,
        Some(target_day),
        None,
    )?;
    let summary = build_gym_summary(
        notes.vault,
        notes.index,
        &GymSummaryParams {
            unit: Some(unit),
            weeks: None,
        },
        today,
        ctx.language,
    );

    Ok(GymMutationResult {
        ok: true,
        page_id,
        summary,
        rest_seconds: None,
    })
}

/// Toggle `[ ]` / `[x]` on an exercise line inside a workout note by delegating to `silownia`'s
/// `toggle-exercise` command.
pub fn toggle_gym_exercise(
    notes: &mut OpenNotes<'_>,
    params: &GymToggleExerciseParams,
    ctx: &PlanningContext,
) -> Result<GymMutationResult, RpcError> {
    let path = paths::normalize(params.page_id.trim());
    if !notes.vault.exists(&path) && notes.vault.read_binary(&path).is_none() {
        return Err(RpcError::not_found(format!(
            "Workout note not found: {path}"
        )));
    }
    let today = ctx.now_local.date();
    let (target, plugin_page_id) = if is_encrypted_note_path(&path) {
        if notes.unlocked_text(&path)?.is_none() {
            notes.change_note(&path, |_, _| {
                Err::<(String, ()), RpcError>(RpcError::invalid_params("locked"))
            })?;
            unreachable!("change_note on locked encrypted note always errors");
        }
        let shadow_path = path
            .strip_suffix("enc")
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{path}.md"));
        (
            TargetNote::EncryptedUnlocked {
                enc_path: path.clone(),
                shadow_path: shadow_path.clone(),
            },
            shadow_path,
        )
    } else {
        precheck_existing_note(notes.vault, &path)?;
        (TargetNote::Plain, path.clone())
    };

    let mut args = Map::new();
    args.insert("pageId".into(), json!(plugin_page_id));
    args.insert("line".into(), json!(params.line));
    if let Some(done) = params.done {
        args.insert("done".into(), json!(done));
    }

    let (_, page_id) = execute_mutation_command(
        notes,
        ctx,
        "toggle-exercise",
        JsonValue::Object(args),
        &target,
        None,
        Some(&path),
    )?;
    let summary = build_gym_summary(
        notes.vault,
        notes.index,
        &GymSummaryParams::default(),
        today,
        ctx.language,
    );

    Ok(GymMutationResult {
        ok: true,
        page_id,
        summary,
        rest_seconds: None,
    })
}

/// Append a body weigh-in block (`- 82,5 kg 16,5 % note #waga` / `#weight`) to the day's journal
/// via `silownia`'s `weight` command.
pub fn log_gym_weight(
    notes: &mut OpenNotes<'_>,
    params: &GymLogWeightParams,
    ctx: &PlanningContext,
) -> Result<GymMutationResult, RpcError> {
    if !params.weight.is_finite() || params.weight <= 0.0 || params.weight > MAX_LOG_WEIGHT {
        return Err(RpcError::invalid_params("Weight must be a positive number"));
    }

    let today = ctx.now_local.date();
    let target_day = params
        .date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(parse_iso_date)
        .unwrap_or(today);
    let unit = params
        .unit
        .unwrap_or_else(|| stored_settings_unit(notes.vault));
    let target = prepare_day_target(notes, target_day)?;

    let mut args = Map::new();
    args.insert("weight".into(), json!(params.weight));
    args.insert("unit".into(), json!(unit_label(unit)));
    args.insert("date".into(), json!(iso_date(target_day)));
    if let Some(bf) = params
        .body_fat_pct
        .filter(|v| v.is_finite() && (1.0..=75.0).contains(v))
    {
        args.insert("bodyFatPct".into(), json!(bf));
    }
    if let Some(note) = params
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        args.insert("note".into(), json!(note));
    }

    let (_, page_id) = execute_mutation_command(
        notes,
        ctx,
        "weight",
        JsonValue::Object(args),
        &target,
        Some(target_day),
        None,
    )?;
    let summary = build_gym_summary(
        notes.vault,
        notes.index,
        &GymSummaryParams {
            unit: Some(unit),
            weeks: None,
        },
        today,
        ctx.language,
    );

    Ok(GymMutationResult {
        ok: true,
        page_id,
        summary,
        rest_seconds: None,
    })
}

// ---- Small formatting helpers shared with `gym_set_item.rs` and `shell.rs` ----------------------

/// The exercise `written` names, as a `[[link]]` holds it: of a link the page it leads to, else the
/// text on one line, without the characters that end a link.
pub(crate) fn exercise_name(written: &str) -> String {
    let written = written.trim();
    let name = match written
        .strip_prefix("[[")
        .and_then(|link| link.split_once("]]"))
    {
        Some((link, _)) => link.split('|').next().unwrap_or(link),
        None => written,
    };
    name.split(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '[' | ']' | '|'))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `v` rounded to two decimal places (small plates like `61,25 kg` and distances like `5,25 km`).
pub(crate) fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub(crate) fn format_num(v: f64, language: UiLanguage) -> String {
    let raw = (round2(v) + 0.0).to_string();
    if matches!(language, UiLanguage::Pl | UiLanguage::De) {
        raw.replace('.', ",")
    } else {
        raw
    }
}

fn format_clock(sec: u32) -> String {
    let h = sec / 3600;
    let m = (sec / 60) % 60;
    let s = sec % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn format_duration_val(sec: u32, language: UiLanguage) -> String {
    if sec >= 120 && sec.is_multiple_of(60) {
        format!("{} min", sec / 60)
    } else {
        let _ = language;
        format!("{sec} s")
    }
}

fn format_distance_val(km: f64, language: UiLanguage) -> String {
    if km < 1.0 {
        format!("{} m", format_num(km * 1000.0, language))
    } else {
        format!("{} km", format_num(km, language))
    }
}

/// A set as it is written in the note: `100 kg × 5`, `MC+10 kg × 8`, `45 s`, `45 min`, `3×400 m`, `5 km 27:30`.
pub(crate) fn format_set_fragment(
    params: &GymLogSetParams,
    unit: GymUnit,
    language: UiLanguage,
) -> String {
    let sets_n = params.sets_count.unwrap_or(1).clamp(1, MAX_SETS_COUNT);
    let load = if params.bodyweight {
        let bw = match language {
            UiLanguage::Pl => "MC",
            UiLanguage::En | UiLanguage::De => "BW",
        };
        match params.weight.filter(|v| v.is_finite() && v.abs() > 0.01) {
            Some(delta) if delta > 0.0 => {
                format!("{bw}+{} {}", format_num(delta, language), unit_label(unit))
            }
            Some(delta) => {
                format!("{bw}{} {}", format_num(delta, language), unit_label(unit))
            }
            None => bw.to_string(),
        }
    } else if let Some(w) = params.weight.filter(|v| v.is_finite() && *v > 0.0) {
        format!("{} {}", format_num(w, language), unit_label(unit))
    } else {
        String::new()
    };

    let mut out = if let Some(km) = params.distance_km.filter(|v| v.is_finite() && *v > 0.0) {
        let mut s = format_distance_val(km, language);
        if let Some(sec) = params.duration_sec.filter(|&v| v > 0) {
            s.push(' ');
            s.push_str(&format_clock(sec));
        }
        if sets_n > 1 {
            s = format!("{sets_n}×{s}");
        }
        if load.is_empty() {
            s
        } else {
            format!("{load} {s}")
        }
    } else if let Some(sec) = params.duration_sec.filter(|&v| v > 0) {
        let d = format_duration_val(sec, language);
        let s = if sets_n > 1 {
            format!("{sets_n}×{d}")
        } else {
            d
        };
        if load.is_empty() {
            s
        } else {
            format!("{load} {s}")
        }
    } else {
        let reps = params.reps.unwrap_or(8).max(1);
        if !load.is_empty() {
            if sets_n > 1 {
                format!("{load} {sets_n}×{reps}")
            } else {
                format!("{load} × {reps}")
            }
        } else if sets_n > 1 {
            format!("{sets_n}×{reps}")
        } else {
            format!("1×{reps}")
        }
    };

    if let Some(rpe) = params
        .rpe
        .filter(|v| v.is_finite() && (1.0..=10.0).contains(v))
    {
        out.push_str(&format!(" @{}", format_num(rpe, language)));
    }
    out
}
