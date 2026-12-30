//! Spaced-repetition flashcards (delegated to `fiszki.wasm` via `brulion-wasm-plugins`, or an
//! approved `overrides: fiszki` vault plugin note; settings & FSRS parameter fitting host-owned)
//! and habit tracking persisted in `.brulion/habits.json` over `VaultFs` (plus Markdown `habit::`
//! / `nawyk::` discovery and optional Markdown export).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use brulion_dates::{
    Date, Now, Weekday, add_days, days_to, iso_date, parse_iso_date, sanitize_week_start,
};
use brulion_extensions::DataValue;
use brulion_extensions::blockedit::{
    Placement, block_line_text, insert_block_lines, plain_words, task_character,
};
use brulion_extensions::builtin::{builtin_extension, builtin_for};
use brulion_extensions::host::{
    BlockQuery, Host, HostError, InsertAt, PageQuery, Variant, VariantExt, VariantMap, vtext,
};
use brulion_extensions::notebookhost::{DryWrite, NotebookHost, Options as HostOptions};
use brulion_extensions::pageextension::page_tags;
use brulion_fsrsfit::{Options as FsrsFitOptions, default_weights, fit as fsrs_fit, is_log_path};
use brulion_index::VaultIndex;
use brulion_markdown::frontmatter::{split_yaml_key_line, yaml_comment_start};
use brulion_markdown::lines::{doc_comment_ranges, fence_open, is_fence_close};
use brulion_markdown::properties::{frontmatter_properties, parse_property_value};
use brulion_markdown::types::{NoteMode, ParsedNote};
use brulion_markdown::value::Value;
use brulion_markdown::{
    Block, BlockKind, TaskStatus, VaultConfig as DialectConfig, block_id_at_end, find_frontmatter,
    find_math_spans, find_tags, is_encrypted_note_path, journal_date_from_path, parse_frontmatter,
    parse_note, set_task_status, status_char, status_from_checkbox,
};
use brulion_notebook::{
    append_block, build_index, dialect_config, encrypted_note_of, format_line_ref,
    journal_file_for, new_journal_text, notebook_weights, review_log,
};
use brulion_qt::simplified;
use brulion_qtjson::{JsonString, Value as QtJsonValue};
use brulion_text::{Eol, Line, fnv1a64_hex, fold_key, join_lines, split_lines};
use brulion_util::paths;
use brulion_vault::config::{flashcards_settings, normalize_flashcard_tags};
use brulion_vault::{ChangeSource, MemFs, Vault, VaultClock, VaultFs, WriteOutcome};
use brulion_wasm_plugins::{
    WasmEngine, WasmLimits, WasmPlugin, WasmiEngine, WasmiModule, builtin_wasm_plugin,
    compile_module, is_wasm_plugin_folder, is_wasm_plugin_page, json_to_variant, new_wasmi_engine,
    variant_to_json,
};
use jiff::civil::DateTime;
use jiff::tz::{Offset, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

use crate::editor_extras::not_written;
use crate::ext_overlay::builtin_module_hash;
use crate::extensions_m9b::{ExtensionApproval, verify_extension_approval};
use crate::protocol::{
    FlashcardDayStats, FlashcardDeckSummary, FlashcardForecastDay, FlashcardItem,
    FlashcardOcclusion, FlashcardOcclusionImage, FlashcardOcclusionMask, FlashcardReviewParams,
    FlashcardReviewResult, FlashcardsDueResult, FlashcardsFitParams, FlashcardsFitResult,
    FlashcardsSaveOcclusionParams, FlashcardsSaveSettingsParams, FlashcardsSettingsDto,
    FlashcardsStatsResult, HabitEntry, HabitKind, HabitLogState, HabitScheduleKind,
    HabitSchedulePeriod, HabitStreakUnit, HabitsCreateParams, HabitsDeleteParams,
    HabitsDeleteResult, HabitsLogParams, HabitsSummaryResult, HabitsToggleParams,
    HabitsToggleResult, HabitsUpdateParams, RpcError, UiLanguage,
};
use crate::security::{note_display_title, note_locked_error};
use crate::store_file::{
    Kept, STORE_CHANGED, StoreFile, Stored, UnreadStore, put_back_store, read_store,
    understand_store, with_newest, write_store, written,
};
use crate::unwritten::{on_disk, read_utf8_for_edit};
use crate::vault_ops::sync_vault_events;
use crate::workspace_tools::{conflict_original, is_any_conflict_copy};

const FISZKI_PLUGIN_ID: &str = "fiszki";
const FISZKI_MAX_CACHED_MODULES: usize = 16;
const MAX_DOT_FILE_BYTES: u64 = 64 * 1024 * 1024;
const TRACKED_PLUGIN_DIRS: [&str; 2] = [
    ".obsidian/plugins/obsidian-spaced-repetition-recall",
    ".obsidian/plugins/obsidian-spaced-repetition",
];
const TRACKED_FILE_NAME: &str = "tracked_files.json";

/// Host-side fallback counters written ONLY when the monthly review log is non-UTF-8 or
/// unreadable (so normal UTF-8 reviews write zero bytes to `store.json`).
const FLASHCARD_UNLOGGED_REVIEWED_PREFIX: &str = "shell/flashcards/reviewed_unlogged/";
const FLASHCARD_UNLOGGED_GRADES_PREFIX: &str = "shell/flashcards/grades_unlogged/";

const HABITS_FILE: StoreFile = StoreFile {
    rel: ".brulion/habits.json",
    limit: 4 * 1024 * 1024,
};

// ---- Flashcards (delegated to fiszki.wasm) ------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredDayGrades {
    again: usize,
    hard: usize,
    good: usize,
    easy: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct FlashcardUndoOutcome {
    pub undone: bool,
    pub steps_undone: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct FlashcardReviewOutcome {
    pub result: FlashcardReviewResult,
    pub unlocked_updates: Vec<(String, String)>,
}

struct FiszkiWasmCache {
    engine: WasmiEngine,
    modules: HashMap<(String, String), WasmiModule>,
}

fn fiszki_wasm_cache() -> &'static Mutex<FiszkiWasmCache> {
    static CACHE: OnceLock<Mutex<FiszkiWasmCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(FiszkiWasmCache {
            engine: new_wasmi_engine(),
            modules: HashMap::new(),
        })
    })
}

fn compile_fiszki_cached(
    id: &str,
    hash: &str,
    bytes: &[u8],
) -> Result<(WasmiEngine, WasmiModule), RpcError> {
    let mut cache = fiszki_wasm_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let engine = cache.engine.clone();
    let key = (id.to_owned(), hash.to_owned());
    if let Some(module) = cache.modules.get(&key) {
        return Ok((engine, module.clone()));
    }
    let module = compile_module(&engine, id, bytes)
        .map_err(|e| RpcError::internal(format!("Failed to compile flashcards plugin: {e}")))?;
    if cache.modules.len() >= FISZKI_MAX_CACHED_MODULES {
        cache.modules.clear();
    }
    cache.modules.insert(key, module.clone());
    Ok((engine, module))
}

#[derive(Debug)]
struct FiszkiFixedClock {
    now_ms: i64,
    time_zone: TimeZone,
}

impl VaultClock for FiszkiFixedClock {
    fn now_ms(&self) -> i64 {
        self.now_ms
    }

    fn time_zone(&self) -> TimeZone {
        self.time_zone.clone()
    }
}

struct ResolvedFiszkiPlugin {
    plugin: WasmPlugin,
    hash: String,
    is_override: bool,
}

fn builtin_fiszki_plugin(language: UiLanguage) -> Result<ResolvedFiszkiPlugin, RpcError> {
    let mut plugin = builtin_wasm_plugin(FISZKI_PLUGIN_ID)
        .ok_or_else(|| RpcError::internal("Built-in flashcards plugin (fiszki) is unavailable"))?;
    let hash = builtin_module_hash(FISZKI_PLUGIN_ID, &plugin);
    plugin.name = match language {
        UiLanguage::Pl => "Fiszki",
        UiLanguage::En => "Flashcards",
        UiLanguage::De => "Lernkarten",
    }
    .to_owned();
    if plugin.data.is_empty() {
        plugin.data = builtin_extension(FISZKI_PLUGIN_ID).data;
    }
    Ok(ResolvedFiszkiPlugin {
        plugin,
        hash,
        is_override: false,
    })
}

/// Resolves active flashcards WASM plugins: any device-approved plugin note in `Plugins/` /
/// `Wtyczki/` / `Erweiterungen/` with `overrides: fiszki` runs first; unapproved or tampered
/// overrides are never executed. Built-in `fiszki.wasm` follows as fallback.
fn fiszki_plugin_candidates(
    fs: &dyn VaultFs,
    vault_root: &str,
    index: &VaultIndex,
    language: UiLanguage,
) -> Result<Vec<ResolvedFiszkiPlugin>, RpcError> {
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
        if is_wasm_plugin_page(rel, note, content) {
            paths_found.push(rel.to_owned());
        }
    }
    paths_found.sort();

    let mut out = Vec::new();
    for rel in paths_found {
        let ExtensionApproval::Approved(approved) =
            verify_extension_approval(fs, vault_root, &rel, Some(index))
        else {
            continue;
        };
        let Ok((wp, bytes, hash)) = approved.into_verified_wasm() else {
            continue;
        };
        if builtin_for(&wp.overrides) == FISZKI_PLUGIN_ID {
            let mut plugin = WasmPlugin::new(format!("wasm:{rel}"), bytes)
                .permissions(wp.permissions)
                .named(if wp.title.trim().is_empty() {
                    paths::page_title(&rel).to_owned()
                } else {
                    wp.title
                });
            if plugin.data.is_empty() {
                plugin.data = builtin_extension(FISZKI_PLUGIN_ID).data;
            }
            out.push(ResolvedFiszkiPlugin {
                plugin,
                hash,
                is_override: true,
            });
        }
    }
    out.push(builtin_fiszki_plugin(language)?);
    Ok(out)
}

struct FiszkiCallOutput {
    value: JsonValue,
    dry_writes: Vec<DryWrite>,
}

fn time_zone_from_offset_ms(offset_ms: i64) -> TimeZone {
    let secs = (offset_ms / 1000).clamp(-64_800, 64_800) as i32;
    Offset::from_seconds(secs)
        .map(TimeZone::fixed)
        .unwrap_or(TimeZone::UTC)
}

fn format_local_stamp(dt: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute()
    )
}

fn monthly_log_path(now_local: DateTime, language: UiLanguage) -> String {
    let month = format!("{:04}-{:02}", now_local.year(), now_local.month());
    match language {
        UiLanguage::Pl => format!("Fiszki/Powtórki {month}.md"),
        UiLanguage::En | UiLanguage::De => format!("Flashcards/Reviews {month}.md"),
    }
}

fn strip_deck_prefix(deck: &str) -> &str {
    deck.strip_prefix("tag:")
        .or_else(|| deck.strip_prefix("folder:"))
        .or_else(|| deck.strip_prefix("page:"))
        .unwrap_or(deck)
}

fn effective_deck_tags(fc: &brulion_vault::config::FlashcardsConfig) -> Vec<String> {
    let mut tags: Vec<String> = fc
        .tags
        .iter()
        .map(|t| t.trim().trim_start_matches('#').to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tags.is_empty() {
        tags.push("flashcards".to_string());
        tags.push("fiszki".to_string());
    }
    tags
}

fn primary_display_deck(decks: &[String], folder_deck: bool, deck_tags: &[String]) -> String {
    let Some(first) = decks.first() else {
        return "Ogólne".to_string();
    };
    if folder_deck {
        return first.clone();
    }
    for root in deck_tags {
        if first.len() > root.len() + 1
            && first.starts_with(root.as_str())
            && first.as_bytes()[root.len()] == b'/'
        {
            return first[root.len() + 1..].to_string();
        }
    }
    first.clone()
}

/// Builds an in-memory `MemFs` overlay mirroring the vault's plain Markdown notes and config,
/// optionally omitting `skip_rel` (for unreadable/non-UTF-8 review logs) and materializing
/// unlocked `.mdenc` notes at their plain `.md` shadow paths (so plaintext never touches disk).
fn build_fiszki_overlay_fs(
    vault: &mut Vault,
    skip_rel: Option<&str>,
    unlocked_mdenc: &[(&str, &str)],
) -> Result<(MemFs, String, String, HashMap<String, String>), RpcError> {
    let mem = MemFs::new();
    let root = "/vault";
    let state = "/state";
    if !mem.mkdir_p(root) || !mem.mkdir_p(state) {
        return Err(RpcError::io("Failed to initialize in-memory vault overlay"));
    }
    let src_fs = vault.fs();
    let src_root = vault.root_path().to_owned();
    let cfg_abs = format!("{}/.brulion/config.json", src_root.trim_end_matches('/'));
    if let Ok(Some(cfg_bytes)) = src_fs.read(&cfg_abs, 4 * 1024 * 1024) {
        let _ = mem.write_file(&format!("{root}/.brulion/config.json"), &cfg_bytes, None);
    }
    for stat in vault.markdown_files() {
        if is_encrypted_note_path(&stat.path) {
            continue;
        }
        if skip_rel.is_some_and(|s| s == stat.path) {
            continue;
        }
        let abs = format!("{}/{}", src_root.trim_end_matches('/'), stat.path);
        if let Ok(Some(bytes)) = src_fs.read(&abs, MAX_DOT_FILE_BYTES) {
            let _ = mem.write_file(&format!("{root}/{}", stat.path), &bytes, None);
        }
    }
    let mut shadow_to_enc = HashMap::new();
    for &(enc_path, plaintext) in unlocked_mdenc {
        let shadow = enc_path
            .strip_suffix("enc")
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{enc_path}.md"));
        let _ = mem.write_file(&format!("{root}/{shadow}"), plaintext.as_bytes(), None);
        shadow_to_enc.insert(shadow, enc_path.to_owned());
    }
    Ok((mem, root.to_owned(), state.to_owned(), shadow_to_enc))
}

#[allow(clippy::too_many_arguments)]
fn run_fiszki_plugin(
    fs: Arc<dyn VaultFs>,
    vault_root: &str,
    state_dir: &str,
    candidates: &[ResolvedFiszkiPlugin],
    command: &str,
    args: VariantMap,
    now_local: DateTime,
    now_utc_ms: i64,
    time_zone: TimeZone,
    language: UiLanguage,
) -> Result<FiszkiCallOutput, RpcError> {
    let code = lang_code(language);
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(""));
    ctx.insert("selection".into(), vtext(""));
    ctx.insert("args".into(), Variant::Map(args));

    let mut last_err = None;
    for candidate in candidates {
        let (wasmi_engine, module) = compile_fiszki_cached(
            &candidate.plugin.id,
            &candidate.hash,
            &candidate.plugin.bytes,
        )?;
        let mut host_vault = Vault::new(
            vault_root,
            state_dir,
            Arc::clone(&fs),
            Arc::new(FiszkiFixedClock {
                now_ms: now_utc_ms,
                time_zone: time_zone.clone(),
            }),
        );
        host_vault
            .open()
            .map_err(|e| RpcError::io(format!("Failed to open notebook for flashcards: {e}")))?;
        let mut host_index = build_index(&mut host_vault);
        host_index.set_time_zone(time_zone.clone());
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

        let engine = WasmEngine::new();
        engine
            .start_with_engine(
                wasmi_engine,
                Rc::clone(&host) as Rc<RefCell<dyn Host>>,
                WasmLimits::default(),
            )
            .map_err(|e| RpcError::internal(format!("Failed to start flashcards WASM: {e}")))?;
        let loaded = engine.load_compiled(&candidate.plugin, module);
        if !loaded.ok() {
            let err = loaded.error;
            if candidate.is_override {
                log::warn!(
                    "fiszki override '{}' failed to load: {err}",
                    candidate.plugin.id
                );
                last_err = Some(err);
                continue;
            }
            return Err(RpcError::internal(format!(
                "Failed to load flashcards plugin: {err}"
            )));
        }
        if candidate.is_override && !engine.commands().iter().any(|c| c.name == command) {
            continue;
        }
        let res = engine.run_command(&candidate.plugin.id, command, &ctx);
        if !res.ok() {
            let err = if res.error.is_empty() {
                format!(
                    "Flashcards plugin command '{command}' failed ({})",
                    res.status.name()
                )
            } else {
                res.error
            };
            return Err(RpcError::internal(err));
        }
        let dry_writes = host.borrow().dry_writes().to_vec();
        return Ok(FiszkiCallOutput {
            value: variant_to_json(&res.value),
            dry_writes,
        });
    }

    Err(RpcError::internal(last_err.unwrap_or_else(|| {
        format!("No flashcards plugin could handle '{command}'")
    })))
}

fn build_fiszki_args(
    vault: &Vault,
    now_local: DateTime,
    language: UiLanguage,
    tracked_text: Option<&str>,
) -> VariantMap {
    let mut args = flashcards_settings(&vault.config().flashcards);
    let dto = get_flashcards_settings(vault);
    args.insert("newPerDay".into(), Variant::Int(i64::from(dto.new_per_day)));
    args.insert(
        "retention".into(),
        Variant::Int(i64::from(dto.desired_retention)),
    );
    args.insert("at".into(), vtext(format_local_stamp(now_local)));
    args.insert("language".into(), vtext(lang_code(language)));
    if let Some(text) = tracked_text {
        args.insert("trackedFiles".into(), vtext(text));
    }
    args
}

/// The local wall clock's offset from UTC in ms (rounded to the minute), from the clock's two
/// readings.
pub fn utc_offset_ms(now_local: DateTime, now_utc_ms: i64) -> i64 {
    let date = now_local.date();
    let days = parse_iso_date("1970-01-01").map_or(0, |epoch| days_to(epoch, date));
    let local_as_utc = days * 86_400_000
        + ((i64::from(now_local.hour()) * 60 + i64::from(now_local.minute())) * 60
            + i64::from(now_local.second()))
            * 1000;
    let diff = local_as_utc - now_utc_ms;
    (diff as f64 / 60_000.0).round() as i64 * 60_000
}

fn load_unlogged_reviewed(vault: &Vault, date_iso: &str) -> usize {
    let key = format!("{FLASHCARD_UNLOGGED_REVIEWED_PREFIX}{date_iso}");
    usize::try_from(vault.store_ref().get(&key).to_integer()).unwrap_or(0)
}

fn save_unlogged_reviewed(vault: &mut Vault, date_iso: &str, count: usize) {
    let key = format!("{FLASHCARD_UNLOGGED_REVIEWED_PREFIX}{date_iso}");
    if count == 0 {
        vault.store().remove(&key);
    } else {
        vault.store().set(
            &key,
            QtJsonValue::Integer(i64::try_from(count).unwrap_or(i64::MAX)),
        );
    }
}

fn load_unlogged_grades(vault: &Vault, date_iso: &str) -> StoredDayGrades {
    let key = format!("{FLASHCARD_UNLOGGED_GRADES_PREFIX}{date_iso}");
    vault
        .store_ref()
        .get(&key)
        .as_str()
        .and_then(|json| serde_json::from_str::<StoredDayGrades>(json).ok())
        .unwrap_or_default()
}

fn save_unlogged_grades(vault: &mut Vault, date_iso: &str, grades: &StoredDayGrades) {
    let key = format!("{FLASHCARD_UNLOGGED_GRADES_PREFIX}{date_iso}");
    if grades.again + grades.hard + grades.good + grades.easy == 0 {
        vault.store().remove(&key);
    } else if let Ok(json) = serde_json::to_string(grades) {
        vault
            .store()
            .set(&key, QtJsonValue::String(JsonString::new(json)));
    }
}

fn record_unlogged_review(vault: &mut Vault, date_iso: &str, rating: u8) {
    let count = load_unlogged_reviewed(vault, date_iso).saturating_add(1);
    save_unlogged_reviewed(vault, date_iso, count);
    let mut grades = load_unlogged_grades(vault, date_iso);
    match rating {
        1 => grades.again = grades.again.saturating_add(1),
        2 => grades.hard = grades.hard.saturating_add(1),
        3 => grades.good = grades.good.saturating_add(1),
        _ => grades.easy = grades.easy.saturating_add(1),
    }
    save_unlogged_grades(vault, date_iso, &grades);
}

fn undo_unlogged_review(vault: &mut Vault, date_iso: &str, rating: u8) {
    let count = load_unlogged_reviewed(vault, date_iso).saturating_sub(1);
    save_unlogged_reviewed(vault, date_iso, count);
    let mut grades = load_unlogged_grades(vault, date_iso);
    match rating {
        1 => grades.again = grades.again.saturating_sub(1),
        2 => grades.hard = grades.hard.saturating_sub(1),
        3 => grades.good = grades.good.saturating_sub(1),
        _ => grades.easy = grades.easy.saturating_sub(1),
    }
    save_unlogged_grades(vault, date_iso, &grades);
}

fn read_dot_file(vault: &Vault, rel: &str) -> Option<String> {
    let abs = vault.absolute_path(rel);
    let bytes = vault.fs().read(&abs, MAX_DOT_FILE_BYTES).ok().flatten()?;
    String::from_utf8(bytes).ok()
}

fn is_safe_tracked_path(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains('\0')
        && !rel.starts_with('/')
        && !rel.starts_with('\\')
        && !rel.split(['/', '\\']).any(|s| s == "..")
        && !is_encrypted_note_path(rel)
}

fn tracked_store_path_of(plugin_dir: &str, data_json: Option<&str>) -> String {
    let default = format!("{plugin_dir}/{TRACKED_FILE_NAME}");
    let Some(raw) = data_json else {
        return default;
    };
    let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    let Ok(root) = serde_json::from_str::<JsonValue>(clean) else {
        return default;
    };
    let settings = root.get("settings").unwrap_or(&root);
    let location = settings
        .get("dataLocation")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    match location {
        "In Vault Folder" => TRACKED_FILE_NAME.to_string(),
        "In the folder specified below" => {
            let custom = settings
                .get("customFolder")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .trim()
                .trim_matches('/');
            if custom.is_empty() || !is_safe_tracked_path(custom) {
                default
            } else if custom.to_ascii_lowercase().ends_with(".json") {
                custom.to_string()
            } else {
                format!("{custom}/{TRACKED_FILE_NAME}")
            }
        }
        _ => default,
    }
}

fn is_valid_tracked_json(text: &str) -> bool {
    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let Ok(root) = serde_json::from_str::<JsonValue>(clean) else {
        return false;
    };
    let Some(obj) = root.as_object() else {
        return false;
    };
    obj.get("items").is_some_and(JsonValue::is_array)
        && obj.get("trackedFiles").is_some_and(JsonValue::is_array)
}

/// Locates the recall fork's `tracked_files.json` of the notebook, returning `(rel_path, raw_text)`
/// only when it parses as a JSON object with `items` and `trackedFiles` arrays.
fn locate_tracked_files(vault: &Vault) -> Option<(String, String)> {
    let mut candidates: Vec<String> = Vec::new();
    for dir in TRACKED_PLUGIN_DIRS {
        let data = read_dot_file(vault, &format!("{dir}/data.json"));
        let path = tracked_store_path_of(dir, data.as_deref());
        if !candidates.contains(&path) {
            candidates.push(path);
        }
    }
    let root = TRACKED_FILE_NAME.to_string();
    if !candidates.contains(&root) {
        candidates.push(root);
    }
    candidates.into_iter().find_map(|path| {
        if !is_safe_tracked_path(&path) {
            return None;
        }
        let text = read_dot_file(vault, &path)?;
        if !is_valid_tracked_json(&text) {
            return None;
        }
        Some((path, text))
    })
}

/// Writes a file of the notebook the vault does not track (`.obsidian/…`) through a temporary
/// file and a replace, so a crash never leaves it half written.
fn write_dot_file(vault: &Vault, rel: &str, text: &str) -> bool {
    if !is_safe_tracked_path(rel) {
        return false;
    }
    let fs = vault.fs();
    let abs = vault.absolute_path(rel);
    let tmp = format!("{abs}.brulion-tmp");
    let Ok(mut w) = fs.create_truncate(&tmp) else {
        return false;
    };
    if w.write_all(text.as_bytes()).is_err() || w.sync().is_err() {
        drop(w);
        fs.remove_file(&tmp);
        return false;
    }
    drop(w);
    match fs.replace(&tmp, &abs) {
        brulion_vault::Replaced::Done => true,
        _ => {
            fs.remove_file(&tmp);
            false
        }
    }
}

fn parse_occlusion_mask_json(v: &JsonValue) -> Option<FlashcardOcclusionMask> {
    let obj = v.as_object()?;
    let n = |k: &str| {
        let x = obj.get(k)?.as_f64()?;
        if !x.is_finite() || x < 0.0 || x > (u32::MAX as f64) {
            return None;
        }
        Some(x.round() as u32)
    };
    let s = |k: &str| {
        obj.get(k)
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_owned()
    };
    Some(FlashcardOcclusionMask {
        group: n("group")?,
        x: n("x")?,
        y: n("y")?,
        width: n("width")?,
        height: n("height")?,
        label: s("label"),
        hint: s("hint"),
    })
}

fn parse_occlusion_json(v: &JsonValue) -> Option<FlashcardOcclusion> {
    let obj = v.as_object()?;
    let image = obj.get("image")?.as_str()?.to_owned();
    let image_line = obj.get("imageLine")?.as_u64()? as usize;
    let group = obj.get("group")?.as_u64()? as u32;
    let caption = obj
        .get("caption")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_owned();
    let masks = obj
        .get("masks")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(parse_occlusion_mask_json)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(FlashcardOcclusion {
        image,
        image_line,
        group,
        masks,
        caption,
    })
}

fn map_plugin_due_result(
    raw: &JsonValue,
    fc: &brulion_vault::config::FlashcardsConfig,
    unlogged_today: usize,
) -> FlashcardsDueResult {
    let deck_tags = effective_deck_tags(fc);
    let cards: Vec<FlashcardItem> = raw
        .get("cards")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let obj = c.as_object()?;
                    let id = obj.get("id")?.as_str()?.to_owned();
                    let path = obj.get("path")?.as_str()?.to_owned();
                    let occlusion = obj.get("occlusion").and_then(parse_occlusion_json);
                    let front = if let Some(ref occ) = occlusion {
                        if occ.caption.is_empty() {
                            format!("![[{}]]", occ.image)
                        } else {
                            format!("{}\n\n![[{}]]", occ.caption, occ.image)
                        }
                    } else {
                        obj.get("question")
                            .and_then(JsonValue::as_str)
                            .unwrap_or("")
                            .to_owned()
                    };
                    let back = obj
                        .get("answer")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let decks: Vec<String> = obj
                        .get("decks")
                        .and_then(JsonValue::as_array)
                        .map(|ds| {
                            ds.iter()
                                .filter_map(JsonValue::as_str)
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    let folder_deck = fc.folders_as_decks
                        && decks.first().is_some_and(|d| {
                            !deck_tags.iter().any(|root| {
                                let low = d.to_lowercase();
                                low == *root
                                    || (low.len() > root.len()
                                        && low.starts_with(root.as_str())
                                        && low.as_bytes()[root.len()] == b'/')
                            })
                        });
                    let deck = primary_display_deck(&decks, folder_deck, &deck_tags);
                    let mem = obj.get("memory").and_then(JsonValue::as_object);
                    let interval_days = mem
                        .and_then(|m| m.get("interval"))
                        .and_then(JsonValue::as_u64)
                        .unwrap_or(0) as u32;
                    let reps = mem
                        .and_then(|m| m.get("reps"))
                        .and_then(JsonValue::as_u64)
                        .unwrap_or(0) as u32;
                    let state = mem
                        .and_then(|m| m.get("state"))
                        .and_then(JsonValue::as_str)
                        .map(str::to_owned);
                    let interval_previews: Vec<u32> = obj
                        .get("intervalPreviews")
                        .and_then(JsonValue::as_array)
                        .map(|ps| {
                            ps.iter()
                                .filter_map(JsonValue::as_u64)
                                .map(|d| d as u32)
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(FlashcardItem {
                        id,
                        deck,
                        decks,
                        front,
                        back,
                        page_id: path,
                        interval_days,
                        reps,
                        interval_previews,
                        state,
                        occlusion,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let decks: Vec<FlashcardDeckSummary> = raw
        .get("decks")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|d| {
                    let obj = d.as_object()?;
                    let raw_id = obj.get("deck")?.as_str()?;
                    let id = strip_deck_prefix(raw_id).to_owned();
                    let name = obj
                        .get("title")
                        .and_then(JsonValue::as_str)
                        .unwrap_or(&id)
                        .to_owned();
                    let depth = obj.get("depth").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
                    let due_count =
                        obj.get("due").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
                    let new_count =
                        obj.get("new").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
                    let total_count =
                        obj.get("total").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
                    Some(FlashcardDeckSummary {
                        id,
                        name,
                        depth,
                        total_count,
                        due_count,
                        new_count,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let occlusion_images: Vec<FlashcardOcclusionImage> = raw
        .get("occlusionImages")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|img| {
                    let obj = img.as_object()?;
                    let page_id = obj.get("path")?.as_str()?.to_owned();
                    let image = obj.get("image")?.as_str()?.to_owned();
                    let image_line = obj.get("imageLine")?.as_u64()? as usize;
                    let masks = obj
                        .get("masks")
                        .and_then(JsonValue::as_array)
                        .map(|ms| {
                            ms.iter()
                                .filter_map(parse_occlusion_mask_json)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    Some(FlashcardOcclusionImage {
                        page_id,
                        image,
                        image_line,
                        masks,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let due_count = raw
        .get("dueCount")
        .and_then(JsonValue::as_u64)
        .map(|n| n as usize)
        .unwrap_or(cards.len());
    let reviewed_today = raw
        .get("reviewedToday")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0) as usize
        + unlogged_today;

    FlashcardsDueResult {
        due_count,
        reviewed_today,
        cards,
        decks,
        occlusion_images,
    }
}

/// Build the `flashcards.due` snapshot by delegating to `fiszki.wasm` (or an approved
/// `overrides: fiszki` vault plugin note), honoring `newPerDay` and `desiredRetention`.
#[allow(dead_code)]
pub fn build_flashcards_due(
    vault: &mut Vault,
    index: &VaultIndex,
    today: Date,
    utc_offset_ms: i64,
) -> FlashcardsDueResult {
    build_flashcards_due_at(
        vault,
        index,
        today.at(12, 0, 0, 0),
        utc_offset_ms,
        UiLanguage::En,
        &[],
    )
}

/// Exact-clock variant of [`build_flashcards_due`] used by `AppShell` so learning-step due
/// cutoffs, UI language, and unlocked `.mdenc` overlays match `flashcards.review`.
pub(crate) fn build_flashcards_due_at(
    vault: &mut Vault,
    index: &VaultIndex,
    now_local: DateTime,
    utc_offset_ms: i64,
    language: UiLanguage,
    unlocked_mdenc: &[(&str, &str)],
) -> FlashcardsDueResult {
    let today = now_local.date();
    let today_iso = iso_date(today);
    let now_utc_ms = parse_iso_date("1970-01-01").map_or(0, |epoch| days_to(epoch, today))
        * 86_400_000
        + ((i64::from(now_local.hour()) * 60 + i64::from(now_local.minute())) * 60
            + i64::from(now_local.second()))
            * 1000
        - utc_offset_ms;
    let tz = time_zone_from_offset_ms(utc_offset_ms);
    let tracked = locate_tracked_files(vault);
    let mut args = build_fiszki_args(
        vault,
        now_local,
        language,
        tracked.as_ref().map(|(_, text)| text.as_str()),
    );
    args.insert("uncapped".into(), Variant::Bool(false));
    let candidates =
        match fiszki_plugin_candidates(vault.fs().as_ref(), vault.root_path(), index, language) {
            Ok(c) => c,
            Err(err) => {
                log::warn!("flashcards.due plugin resolution failed: {err:?}");
                return FlashcardsDueResult {
                    due_count: 0,
                    reviewed_today: load_unlogged_reviewed(vault, &today_iso),
                    cards: Vec::new(),
                    decks: Vec::new(),
                    occlusion_images: Vec::new(),
                };
            }
        };
    let (run_fs, run_root, run_state) = if !unlocked_mdenc.is_empty() {
        match build_fiszki_overlay_fs(vault, None, unlocked_mdenc) {
            Ok((mem, root, state, _)) => (Arc::new(mem) as Arc<dyn VaultFs>, root, state),
            Err(err) => {
                log::warn!("flashcards.due overlay failed: {err:?}");
                return FlashcardsDueResult {
                    due_count: 0,
                    reviewed_today: load_unlogged_reviewed(vault, &today_iso),
                    cards: Vec::new(),
                    decks: Vec::new(),
                    occlusion_images: Vec::new(),
                };
            }
        }
    } else {
        (
            vault.fs(),
            vault.root_path().to_owned(),
            vault.device_state_path().to_owned(),
        )
    };
    let output = match run_fiszki_plugin(
        run_fs,
        &run_root,
        &run_state,
        &candidates,
        "due",
        args,
        now_local,
        now_utc_ms,
        tz,
        language,
    ) {
        Ok(o) => o,
        Err(err) => {
            log::warn!("flashcards.due plugin call failed: {err:?}");
            return FlashcardsDueResult {
                due_count: 0,
                reviewed_today: load_unlogged_reviewed(vault, &today_iso),
                cards: Vec::new(),
                decks: Vec::new(),
                occlusion_images: Vec::new(),
            };
        }
    };
    if let Some(err) = output.value.get("error").and_then(JsonValue::as_str) {
        log::warn!(
            "flashcards.due plugin returned error '{err}': {}",
            output.value
        );
        return FlashcardsDueResult {
            due_count: 0,
            reviewed_today: load_unlogged_reviewed(vault, &today_iso),
            cards: Vec::new(),
            decks: Vec::new(),
            occlusion_images: Vec::new(),
        };
    }
    let unlogged = load_unlogged_reviewed(vault, &today_iso);
    map_plugin_due_result(&output.value, &vault.config().flashcards, unlogged)
}

fn map_fiszki_error(value: &JsonValue) -> RpcError {
    let code = value
        .get("error")
        .and_then(JsonValue::as_str)
        .unwrap_or("internal");
    let message = value
        .get("message")
        .and_then(JsonValue::as_str)
        .unwrap_or("Flashcards command failed")
        .to_owned();
    match code {
        "bad_argument" => RpcError::invalid_params(message),
        "card_not_found" | "note_not_found" | "page_not_found" => RpcError::not_found(message),
        "encrypted" => RpcError::invalid_params(message),
        "read_only" | "write_failed" | "stale" => RpcError::io(message),
        _ => RpcError::internal(message),
    }
}

struct AppliedWrites {
    log_skipped: bool,
    unlocked_updates: Vec<(String, String)>,
}

fn apply_fiszki_dry_writes(
    vault: &mut Vault,
    writes: &[DryWrite],
    shadow_to_enc: &HashMap<String, String>,
    language: UiLanguage,
) -> Result<AppliedWrites, RpcError> {
    let mut log_skipped = false;
    let mut unlocked_updates = Vec::new();
    for w in writes {
        if let Some(enc_path) = shadow_to_enc.get(&w.path) {
            unlocked_updates.push((enc_path.clone(), w.after.clone()));
            continue;
        }
        if is_encrypted_note_path(&w.path) {
            let title = note_display_title(&w.path);
            return Err(note_locked_error(&title, language));
        }
        if !is_log_path(&w.path)
            && (vault.exists(&format!("{}.enc", w.path)) || vault.exists(&format!("{}enc", w.path)))
        {
            let title = note_display_title(&w.path);
            return Err(note_locked_error(&title, language));
        }
        if is_log_path(&w.path) {
            if read_utf8_for_edit(vault, &w.path).is_err() {
                log_skipped = true;
                continue;
            }
        } else if w.existed && read_utf8_for_edit(vault, &w.path).is_err() {
            return Err(RpcError::invalid_params(format!(
                "The note {} cannot be safely edited (unreadable or not valid UTF-8)",
                w.path
            )));
        }

        if w.existed {
            match vault.replace_text_if_unchanged(&w.path, &w.after, &w.before, ChangeSource::User)
            {
                WriteOutcome::Written => {}
                WriteOutcome::Changed => {
                    return Err(RpcError::io(format!(
                        "The note changed while reviewing: {}",
                        w.path
                    )));
                }
                WriteOutcome::Failed => {
                    return Err(RpcError::io(format!(
                        "Cannot write the note {}: {}",
                        w.path,
                        vault.error_string()
                    )));
                }
            }
        } else if !vault.write_text(&w.path, &w.after, ChangeSource::User) {
            return Err(RpcError::io(format!(
                "Cannot write the note {}: {}",
                w.path,
                vault.error_string()
            )));
        }
    }
    Ok(AppliedWrites {
        log_skipped,
        unlocked_updates,
    })
}

/// Record a flashcard review (`flashcards.review`) by delegating to `fiszki.wasm` (`grade`).
/// Writes inline `<!--SR:!fsrs,...-->` / Logseq `card-*` properties, monthly review log, and
/// `tracked_files.json` byte-for-byte identically to `brulion-cli card review`.
#[cfg(test)]
pub fn review_flashcard(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &FlashcardReviewParams,
    now_local: DateTime,
    now_utc_ms: i64,
    language: UiLanguage,
) -> Result<FlashcardReviewResult, RpcError> {
    let outcome =
        review_flashcard_with_undo(vault, index, params, now_local, now_utc_ms, language, &[])?;
    Ok(outcome.result)
}

/// Full review entrypoint returning the plugin's undo `steps` (ready for Phase 2 `flashcards.undo`)
/// and any updated plaintext for unlocked `.mdenc` notes (which is never written to disk here).
pub(crate) fn review_flashcard_with_undo(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &FlashcardReviewParams,
    now_local: DateTime,
    now_utc_ms: i64,
    language: UiLanguage,
    unlocked_mdenc: &[(&str, &str)],
) -> Result<FlashcardReviewOutcome, RpcError> {
    if !(1..=4).contains(&params.rating) {
        return Err(RpcError::invalid_params(format!(
            "Flashcard rating must be between 1 and 4, got {}",
            params.rating
        )));
    }
    let offset_ms = utc_offset_ms(now_local, now_utc_ms);
    let tz = time_zone_from_offset_ms(offset_ms);
    let today_iso = iso_date(now_local.date());
    let log_rel = monthly_log_path(now_local, language);
    let log_unreadable = read_utf8_for_edit(vault, &log_rel).is_err();
    let tracked = locate_tracked_files(vault);

    let mut args = build_fiszki_args(
        vault,
        now_local,
        language,
        tracked.as_ref().map(|(_, text)| text.as_str()),
    );
    args.insert("id".into(), vtext(&params.card_id));
    args.insert("grade".into(), Variant::Int(i64::from(params.rating)));
    args.insert("uncapped".into(), Variant::Bool(false));

    let candidates =
        fiszki_plugin_candidates(vault.fs().as_ref(), vault.root_path(), index, language)?;

    let (run_fs, run_root, run_state, shadow_to_enc) =
        if log_unreadable || !unlocked_mdenc.is_empty() {
            let (mem, root, state, map) = build_fiszki_overlay_fs(
                vault,
                log_unreadable.then_some(log_rel.as_str()),
                unlocked_mdenc,
            )?;
            (Arc::new(mem) as Arc<dyn VaultFs>, root, state, map)
        } else {
            (
                vault.fs(),
                vault.root_path().to_owned(),
                vault.device_state_path().to_owned(),
                HashMap::new(),
            )
        };

    let output = run_fiszki_plugin(
        run_fs,
        &run_root,
        &run_state,
        &candidates,
        "grade",
        args,
        now_local,
        now_utc_ms,
        tz,
        language,
    )?;
    if output.value.get("error").is_some() {
        return Err(map_fiszki_error(&output.value));
    }

    let applied = apply_fiszki_dry_writes(vault, &output.dry_writes, &shadow_to_enc, language)?;

    if let (Some((store_path, prior)), Some(updated)) = (
        tracked.as_ref(),
        output.value.get("trackedFiles").and_then(JsonValue::as_str),
    ) && updated != prior
        && !write_dot_file(vault, store_path, updated)
    {
        return Err(RpcError::io(format!(
            "Cannot write the review to {store_path}"
        )));
    }

    let mut steps: Vec<JsonValue> = output
        .value
        .get("steps")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();

    if applied.log_skipped {
        steps.retain(|s| {
            let Some(r) = s.get("ref").and_then(JsonValue::as_str) else {
                return true;
            };
            let path = r.split_once('#').map_or(r, |(p, _)| p);
            let path = path.split_once(':').map_or(path, |(p, _)| p);
            !is_log_path(path) && path != log_rel
        });
        record_unlogged_review(vault, &today_iso, params.rating);
        steps.push(json!({
            "kind": "unloggedReview",
            "date": today_iso,
            "rating": params.rating,
        }));
    }

    let next_interval_days = output
        .value
        .get("nextIntervalDays")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0) as u32;
    let remaining = output
        .value
        .get("remaining")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0) as usize;

    Ok(FlashcardReviewOutcome {
        result: FlashcardReviewResult {
            card_id: params.card_id.clone(),
            next_interval_days,
            remaining,
            undo_steps: steps,
        },
        unlocked_updates: applied.unlocked_updates,
    })
}

/// Reverses serialized review undo `steps` returned by [`review_flashcard_with_undo`] via
/// `fiszki.wasm`'s `undo` command (plus any host-side `unloggedReview` fallback marker).
/// Ready for Phase 2 to wire into `shell.rs` as `flashcards.undo`.
#[allow(dead_code)]
pub(crate) fn undo_flashcard_review(
    vault: &mut Vault,
    index: &VaultIndex,
    steps: &[JsonValue],
    now_local: DateTime,
    now_utc_ms: i64,
    language: UiLanguage,
) -> Result<FlashcardUndoOutcome, RpcError> {
    undo_flashcard_review_with_overlay(vault, index, steps, now_local, now_utc_ms, language, &[])
        .map(|(outcome, _)| outcome)
}

pub(crate) fn undo_flashcard_review_with_overlay(
    vault: &mut Vault,
    index: &VaultIndex,
    steps: &[JsonValue],
    now_local: DateTime,
    now_utc_ms: i64,
    language: UiLanguage,
    unlocked_mdenc: &[(&str, &str)],
) -> Result<(FlashcardUndoOutcome, Vec<(String, String)>), RpcError> {
    let mut plugin_steps = Vec::with_capacity(steps.len());
    let mut unlogged_markers: Vec<(String, u8)> = Vec::new();
    for s in steps {
        if s.get("kind").and_then(JsonValue::as_str) == Some("unloggedReview") {
            let date = s
                .get("date")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_owned();
            let rating = s.get("rating").and_then(JsonValue::as_u64).unwrap_or(3) as u8;
            if !date.is_empty() {
                unlogged_markers.push((date, rating));
            }
        } else {
            plugin_steps.push(s.clone());
        }
    }

    if plugin_steps.is_empty() && unlogged_markers.is_empty() {
        return Ok((
            FlashcardUndoOutcome {
                undone: false,
                steps_undone: 0,
            },
            Vec::new(),
        ));
    }

    let mut steps_undone = 0usize;
    let mut unlocked_updates = Vec::new();
    if !plugin_steps.is_empty() {
        let offset_ms = utc_offset_ms(now_local, now_utc_ms);
        let tz = time_zone_from_offset_ms(offset_ms);
        let log_rel = monthly_log_path(now_local, language);
        let log_unreadable = read_utf8_for_edit(vault, &log_rel).is_err();
        let tracked = locate_tracked_files(vault);

        let mut args = build_fiszki_args(
            vault,
            now_local,
            language,
            tracked.as_ref().map(|(_, text)| text.as_str()),
        );
        let steps_variant = json_to_variant(&JsonValue::Array(plugin_steps))
            .map_err(|e| RpcError::invalid_params(format!("Invalid undo steps: {e}")))?;
        args.insert("steps".into(), steps_variant);

        let candidates =
            fiszki_plugin_candidates(vault.fs().as_ref(), vault.root_path(), index, language)?;
        let (run_fs, run_root, run_state, shadow_to_enc) =
            if log_unreadable || !unlocked_mdenc.is_empty() {
                let (mem, root, state, map) = build_fiszki_overlay_fs(
                    vault,
                    log_unreadable.then_some(log_rel.as_str()),
                    unlocked_mdenc,
                )?;
                (Arc::new(mem) as Arc<dyn VaultFs>, root, state, map)
            } else {
                (
                    vault.fs(),
                    vault.root_path().to_owned(),
                    vault.device_state_path().to_owned(),
                    HashMap::new(),
                )
            };

        let output = run_fiszki_plugin(
            run_fs,
            &run_root,
            &run_state,
            &candidates,
            "undo",
            args,
            now_local,
            now_utc_ms,
            tz,
            language,
        )?;
        if output.value.get("error").is_some() {
            return Err(map_fiszki_error(&output.value));
        }
        if output.value.get("undone").and_then(JsonValue::as_bool) != Some(true) {
            return Ok((
                FlashcardUndoOutcome {
                    undone: false,
                    steps_undone: 0,
                },
                Vec::new(),
            ));
        }
        let applied = apply_fiszki_dry_writes(vault, &output.dry_writes, &shadow_to_enc, language)?;
        unlocked_updates = applied.unlocked_updates;

        if let (Some((store_path, _)), Some(restored)) = (
            tracked.as_ref(),
            output.value.get("trackedFiles").and_then(JsonValue::as_str),
        ) && !write_dot_file(vault, store_path, restored)
        {
            return Err(RpcError::io(format!(
                "Cannot restore {store_path} during undo"
            )));
        }

        steps_undone += output
            .value
            .get("stepsUndone")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0) as usize;
    }

    for (date, rating) in &unlogged_markers {
        undo_unlogged_review(vault, date, *rating);
        steps_undone += 1;
    }

    Ok((
        FlashcardUndoOutcome {
            undone: true,
            steps_undone,
        },
        unlocked_updates,
    ))
}

fn empty_stats_result(vault: &mut Vault, today: Date) -> FlashcardsStatsResult {
    let today_iso = iso_date(today);
    let reviewed_today = load_unlogged_reviewed(vault, &today_iso);
    let daily_reviews = (0..14_i64)
        .rev()
        .map(|ago| {
            let iso = iso_date(add_days(today, -ago).unwrap_or(today));
            let g = load_unlogged_grades(vault, &iso);
            FlashcardDayStats {
                date: iso,
                again: g.again,
                hard: g.hard,
                good: g.good,
                easy: g.easy,
            }
        })
        .collect();
    let forecast_7d = (0..7_i64)
        .map(|offset| FlashcardForecastDay {
            date: iso_date(add_days(today, offset).unwrap_or(today)),
            count: 0,
        })
        .collect();
    let log = review_log(vault);
    FlashcardsStatsResult {
        total_cards: 0,
        due_count: 0,
        new_count: 0,
        learning_count: 0,
        review_count: 0,
        reviewed_today,
        retention_30d_pct: 0.0,
        total_reviews_30d: 0,
        streak_days: 0,
        daily_reviews,
        forecast_7d,
        using_custom_weights: vault.config().flashcards.fsrs_weights.len()
            == brulion_fsrsfit::PARAM_COUNT,
        logged_reviews: log.len(),
        min_reviews_for_fit: FsrsFitOptions::default().min_reviews,
    }
}

/// Build retention, 14-day review activity, 7-day forecast, and FSRS readiness statistics by
/// delegating to `fiszki.wasm` (`stats`), merging any host-side unlogged fallback counters.
#[allow(dead_code)]
pub fn build_flashcards_stats(
    vault: &mut Vault,
    index: &VaultIndex,
    today: Date,
    utc_offset_ms: i64,
) -> FlashcardsStatsResult {
    build_flashcards_stats_at(
        vault,
        index,
        today.at(12, 0, 0, 0),
        utc_offset_ms,
        UiLanguage::En,
        &[],
    )
}

/// Exact-clock variant of [`build_flashcards_stats`] used by `AppShell` so learning-step counts,
/// UI language, and unlocked `.mdenc` overlays match `flashcards.due` and `flashcards.review`.
pub(crate) fn build_flashcards_stats_at(
    vault: &mut Vault,
    index: &VaultIndex,
    now_local: DateTime,
    utc_offset_ms: i64,
    language: UiLanguage,
    unlocked_mdenc: &[(&str, &str)],
) -> FlashcardsStatsResult {
    let today = now_local.date();
    let today_iso = iso_date(today);
    let now_utc_ms = parse_iso_date("1970-01-01").map_or(0, |epoch| days_to(epoch, today))
        * 86_400_000
        + ((i64::from(now_local.hour()) * 60 + i64::from(now_local.minute())) * 60
            + i64::from(now_local.second()))
            * 1000
        - utc_offset_ms;
    let tz = time_zone_from_offset_ms(utc_offset_ms);
    let tracked = locate_tracked_files(vault);
    let args = build_fiszki_args(
        vault,
        now_local,
        language,
        tracked.as_ref().map(|(_, text)| text.as_str()),
    );
    let candidates =
        match fiszki_plugin_candidates(vault.fs().as_ref(), vault.root_path(), index, language) {
            Ok(c) => c,
            Err(err) => {
                log::warn!("flashcards.stats plugin resolution failed: {err:?}");
                return empty_stats_result(vault, today);
            }
        };
    let (run_fs, run_root, run_state) = if !unlocked_mdenc.is_empty() {
        match build_fiszki_overlay_fs(vault, None, unlocked_mdenc) {
            Ok((mem, root, state, _)) => (Arc::new(mem) as Arc<dyn VaultFs>, root, state),
            Err(err) => {
                log::warn!("flashcards.stats overlay failed: {err:?}");
                return empty_stats_result(vault, today);
            }
        }
    } else {
        (
            vault.fs(),
            vault.root_path().to_owned(),
            vault.device_state_path().to_owned(),
        )
    };
    let output = match run_fiszki_plugin(
        run_fs,
        &run_root,
        &run_state,
        &candidates,
        "stats",
        args,
        now_local,
        now_utc_ms,
        tz,
        language,
    ) {
        Ok(o) => o,
        Err(err) => {
            log::warn!("flashcards.stats plugin call failed: {err:?}");
            return empty_stats_result(vault, today);
        }
    };
    let raw = &output.value;
    if raw.get("error").is_some() {
        log::warn!("flashcards.stats plugin returned error: {raw}");
        return empty_stats_result(vault, today);
    }

    let total_cards = raw.get("total").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
    let new_count = raw.get("new").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
    let learning_count = raw.get("learning").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
    let young = raw.get("young").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
    let mature = raw.get("mature").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
    let review_count = young.saturating_add(mature);
    let due_non_new = raw.get("due").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
    let due_count = due_non_new.saturating_add(new_count);

    let unlogged_today = load_unlogged_reviewed(vault, &today_iso);
    let reviewed_today = raw
        .get("reviewedToday")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0) as usize
        + unlogged_today;

    let mut daily_reviews: Vec<FlashcardDayStats> = raw
        .get("dailyReviews")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|d| {
                    let obj = d.as_object()?;
                    let date = obj.get("date")?.as_str()?.to_owned();
                    let u = load_unlogged_grades(vault, &date);
                    Some(FlashcardDayStats {
                        date,
                        again: obj.get("again").and_then(JsonValue::as_u64).unwrap_or(0) as usize
                            + u.again,
                        hard: obj.get("hard").and_then(JsonValue::as_u64).unwrap_or(0) as usize
                            + u.hard,
                        good: obj.get("good").and_then(JsonValue::as_u64).unwrap_or(0) as usize
                            + u.good,
                        easy: obj.get("easy").and_then(JsonValue::as_u64).unwrap_or(0) as usize
                            + u.easy,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    if daily_reviews.is_empty() && unlogged_today > 0 {
        daily_reviews = (0..14_i64)
            .rev()
            .map(|ago| {
                let iso = iso_date(add_days(today, -ago).unwrap_or(today));
                let g = load_unlogged_grades(vault, &iso);
                FlashcardDayStats {
                    date: iso,
                    again: g.again,
                    hard: g.hard,
                    good: g.good,
                    easy: g.easy,
                }
            })
            .collect();
    }

    let mut unlogged_total_30d = 0usize;
    let mut unlogged_passed_30d = 0usize;
    for ago in 0..30_i64 {
        let iso = iso_date(add_days(today, -ago).unwrap_or(today));
        let g = load_unlogged_grades(vault, &iso);
        unlogged_total_30d += g.again + g.hard + g.good + g.easy;
        unlogged_passed_30d += g.hard + g.good + g.easy;
    }

    let plugin_total_30d = raw
        .get("totalReviews30d")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0) as usize;
    let total_reviews_30d = plugin_total_30d + unlogged_total_30d;
    let retention_30d_pct = if unlogged_total_30d == 0 {
        raw.get("retention30dPct")
            .and_then(JsonValue::as_f64)
            .unwrap_or(0.0)
    } else {
        let plugin_pct = raw
            .get("retention30dPct")
            .and_then(JsonValue::as_f64)
            .unwrap_or(0.0);
        let plugin_passed = ((plugin_pct / 100.0) * plugin_total_30d as f64).round() as usize;
        let passed = plugin_passed + unlogged_passed_30d;
        if total_reviews_30d > 0 {
            ((passed as f64 / total_reviews_30d as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        }
    };

    let mut streak_days = raw
        .get("streakDays")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0) as u32;
    if streak_days == 0 && unlogged_today > 0 {
        streak_days = 1;
    }

    let forecast_7d: Vec<FlashcardForecastDay> = raw
        .get("forecast")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .take(7)
                .filter_map(|f| {
                    let obj = f.as_object()?;
                    Some(FlashcardForecastDay {
                        date: obj.get("date")?.as_str()?.to_owned(),
                        count: obj.get("count").and_then(JsonValue::as_u64).unwrap_or(0) as usize,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let log = review_log(vault);
    let using_custom_weights =
        vault.config().flashcards.fsrs_weights.len() == brulion_fsrsfit::PARAM_COUNT;

    FlashcardsStatsResult {
        total_cards,
        due_count,
        new_count,
        learning_count,
        review_count,
        reviewed_today,
        retention_30d_pct,
        total_reviews_30d,
        streak_days,
        daily_reviews,
        forecast_7d,
        using_custom_weights,
        logged_reviews: log.len(),
        min_reviews_for_fit: FsrsFitOptions::default().min_reviews,
    }
}

/// The note's text with the masks of `params`' picture replaced (`flashcards.saveOcclusion`),
/// delegated to `fiszki.wasm`'s `occlusion` command over a single-file in-memory overlay.
pub fn note_with_occlusion_masks(
    content: &str,
    params: &FlashcardsSaveOcclusionParams,
) -> Result<String, RpcError> {
    let mem = MemFs::new();
    if !mem.mkdir_p("/vault") || !mem.mkdir_p("/state") {
        return Err(RpcError::io("Failed to initialize in-memory vault overlay"));
    }
    if !mem.write_file("/vault/note.md", content.as_bytes(), None) {
        return Err(RpcError::io("Failed to stage note in memory"));
    }
    let masks_json = JsonValue::Array(
        params
            .masks
            .iter()
            .map(|m| {
                json!({
                    "group": m.group,
                    "x": m.x,
                    "y": m.y,
                    "width": m.width,
                    "height": m.height,
                    "label": m.label,
                    "hint": m.hint,
                })
            })
            .collect(),
    );
    let mut args = VariantMap::new();
    args.insert("page".into(), vtext("note.md"));
    args.insert("image".into(), vtext(&params.image));
    args.insert(
        "imageLine".into(),
        Variant::Int(i64::try_from(params.image_line).unwrap_or(i64::MAX)),
    );
    args.insert(
        "masks".into(),
        json_to_variant(&masks_json).map_err(RpcError::invalid_params)?,
    );
    let builtin = builtin_fiszki_plugin(UiLanguage::En)?;
    let now_local = jiff::civil::date(2026, 1, 1).at(12, 0, 0, 0);
    let output = run_fiszki_plugin(
        Arc::new(mem),
        "/vault",
        "/state",
        &[builtin],
        "occlusion",
        args,
        now_local,
        1_767_268_800_000,
        TimeZone::UTC,
        UiLanguage::En,
    )?;
    if output.value.get("error").is_some() {
        let msg = output
            .value
            .get("message")
            .and_then(JsonValue::as_str)
            .unwrap_or("Invalid occlusion masks")
            .to_owned();
        return Err(RpcError::invalid_params(msg));
    }
    if let Some(w) = output.dry_writes.into_iter().next() {
        Ok(w.after)
    } else {
        Ok(content.to_owned())
    }
}

const FLASHCARD_NEW_PER_DAY_KEY: &str = "flashcards.newPerDay";
const FLASHCARD_DESIRED_RETENTION_KEY: &str = "flashcards.desiredRetention";

/// Read the vault's [`FlashcardsConfig`] as a typed DTO.
pub fn get_flashcards_settings(vault: &Vault) -> FlashcardsSettingsDto {
    let fc = &vault.config().flashcards;
    let weights = notebook_weights(fc);
    let new_per_day_raw = vault
        .store_ref()
        .get(FLASHCARD_NEW_PER_DAY_KEY)
        .to_integer();
    let new_per_day = if new_per_day_raw > 0 {
        i32::try_from(new_per_day_raw).unwrap_or(20).clamp(0, 999)
    } else if vault.store_ref().get(FLASHCARD_NEW_PER_DAY_KEY).is_double() {
        0
    } else {
        20
    };
    let retention_raw = vault
        .store_ref()
        .get(FLASHCARD_DESIRED_RETENTION_KEY)
        .to_integer();
    let desired_retention = if retention_raw >= 70 {
        i32::try_from(retention_raw).unwrap_or(90).clamp(70, 97)
    } else {
        90
    };
    FlashcardsSettingsDto {
        new_per_day,
        desired_retention,
        tags: if fc.tags.is_empty() {
            vec!["flashcards".to_string(), "fiszki".to_string()]
        } else {
            fc.tags.clone()
        },
        single_line_separator: fc.single_line_separator.clone(),
        single_line_reversed_separator: fc.single_line_reversed_separator.clone(),
        multiline_separator: fc.multiline_separator.clone(),
        multiline_reversed_separator: fc.multiline_reversed_separator.clone(),
        multiline_end_marker: fc.multiline_end_marker.clone(),
        cloze_highlights: fc.cloze_highlights,
        cloze_bold: fc.cloze_bold,
        cloze_curly: fc.cloze_curly,
        folders_as_decks: fc.folders_as_decks,
        type_answer: fc.clozes_as_inputs,
        open_random_note: fc.open_random_note,
        review_tags: fc.review_tags.clone(),
        tags_to_ignore: fc.tags_to_ignore.clone(),
        note_tags_to_ignore: fc.note_tags_to_ignore.clone(),
        folders_to_ignore: fc.folders_to_ignore.clone(),
        cloze_patterns: fc.cloze_patterns.clone(),
        base_ease: fc.base_ease,
        easy_bonus: fc.easy_bonus,
        lapses_interval_change: fc.lapses_interval_change,
        max_note_interval: fc.max_note_interval,
        load_balance: fc.load_balance,
        using_custom_weights: fc.fsrs_weights.len() == brulion_fsrsfit::PARAM_COUNT,
        fsrs_weights: weights.to_vec(),
    }
}

/// Persist updated [`FlashcardsConfig`] values into `.brulion/config.json`.
pub fn save_flashcards_settings(
    vault: &mut Vault,
    params: &FlashcardsSaveSettingsParams,
) -> Result<FlashcardsSettingsDto, RpcError> {
    let mut cfg = vault.config().clone();
    let fc = &mut cfg.flashcards;

    if let Some(tags) = &params.tags {
        fc.tags = normalize_flashcard_tags(tags);
    }
    if let Some(sep) = params
        .single_line_separator
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fc.single_line_separator = sep.to_string();
    }
    if let Some(sep) = params
        .single_line_reversed_separator
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fc.single_line_reversed_separator = sep.to_string();
    }
    if let Some(sep) = params
        .multiline_separator
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fc.multiline_separator = sep.to_string();
    }
    if let Some(sep) = params
        .multiline_reversed_separator
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fc.multiline_reversed_separator = sep.to_string();
    }
    if let Some(marker) = &params.multiline_end_marker {
        fc.multiline_end_marker = marker.trim().to_string();
    }
    if let Some(v) = params.cloze_highlights {
        fc.cloze_highlights = v;
    }
    if let Some(v) = params.cloze_bold {
        fc.cloze_bold = v;
    }
    if let Some(v) = params.cloze_curly {
        fc.cloze_curly = v;
    }
    if let Some(v) = params.folders_as_decks {
        fc.folders_as_decks = v;
    }
    if let Some(v) = params.type_answer {
        fc.clozes_as_inputs = v;
    }
    if let Some(v) = params.open_random_note {
        fc.open_random_note = v;
    }
    if let Some(tags) = &params.review_tags {
        fc.review_tags = normalize_flashcard_tags(tags);
    }
    if let Some(tags) = &params.tags_to_ignore {
        fc.tags_to_ignore = normalize_flashcard_tags(tags);
    }
    if let Some(tags) = &params.note_tags_to_ignore {
        fc.note_tags_to_ignore = normalize_flashcard_tags(tags);
    }
    if let Some(folders) = &params.folders_to_ignore {
        fc.folders_to_ignore = folders
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(patterns) = &params.cloze_patterns {
        fc.cloze_patterns = patterns
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(v) = params.base_ease {
        fc.base_ease = v.clamp(130, 1000);
    }
    if let Some(v) = params.easy_bonus
        && v.is_finite()
    {
        fc.easy_bonus = v.clamp(1.0, 5.0);
    }
    if let Some(v) = params.lapses_interval_change
        && v.is_finite()
    {
        fc.lapses_interval_change = v.clamp(0.1, 1.0);
    }
    if let Some(v) = params.max_note_interval {
        fc.max_note_interval = v.clamp(1, 36525);
    }
    if let Some(v) = params.load_balance {
        fc.load_balance = v;
    }

    if !vault.save_config(&cfg) {
        return Err(RpcError::io(vault.error_string().to_string()));
    }
    // This device's values only once the notebook's are saved: a failed call changes nothing.
    if let Some(v) = params.new_per_day {
        let clamped = i64::from(v.clamp(0, 999));
        vault
            .store()
            .set(FLASHCARD_NEW_PER_DAY_KEY, QtJsonValue::Integer(clamped));
    }
    if let Some(v) = params.desired_retention {
        let clamped = i64::from(v.clamp(70, 97));
        vault.store().set(
            FLASHCARD_DESIRED_RETENTION_KEY,
            QtJsonValue::Integer(clamped),
        );
    }
    Ok(get_flashcards_settings(vault))
}

/// Fit FSRS-6's 21 parameters to the notebook's review log via `brulion_fsrsfit::fit` (or reset
/// back to FSRS-6 default weights when `params.reset_to_defaults` is true) and persist into
/// `.brulion/config.json`.
pub fn fit_flashcards_fsrs(
    vault: &mut Vault,
    params: &FlashcardsFitParams,
    language: UiLanguage,
) -> Result<FlashcardsFitResult, RpcError> {
    let options = FsrsFitOptions::default();
    let needed = options.min_reviews;

    if params.reset_to_defaults {
        let mut cfg = vault.config().clone();
        cfg.flashcards.fsrs_weights.clear();
        let saved = vault.save_config(&cfg);
        let summary = match language {
            UiLanguage::Pl => "Przywrócono domyślne parametry FSRS-6.".to_string(),
            UiLanguage::De => "Standard-FSRS-6-Parameter wiederhergestellt.".to_string(),
            UiLanguage::En => "Restored default FSRS-6 parameters.".to_string(),
        };
        return Ok(FlashcardsFitResult {
            fitted: false,
            saved,
            reset: true,
            cards: 0,
            reviews: 0,
            needed,
            loss_before: 0.0,
            loss_after: 0.0,
            improvement_pct: 0.0,
            weights: default_weights().to_vec(),
            summary,
        });
    }

    let log = review_log(vault);
    let start = if params.from_defaults {
        *default_weights()
    } else {
        notebook_weights(&vault.config().flashcards)
    };
    let res = fsrs_fit(&log, &start, &options);

    let saved = if res.fitted {
        let mut cfg = vault.config().clone();
        cfg.flashcards.fsrs_weights = res.weights.to_vec();
        vault.save_config(&cfg)
    } else {
        false
    };

    let improvement_pct = if res.fitted && res.loss_before > 0.0 {
        (((res.loss_before - res.loss_after) / res.loss_before) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let summary = if res.reviews < needed {
        match language {
            UiLanguage::Pl => format!(
                "Za mało powtórek: {} z {} wymaganych (powtórki co najmniej dzień po poprzedniej).",
                res.reviews, needed
            ),
            UiLanguage::De => format!(
                "Noch nicht genügend Wiederholungen: {} von {} erforderlich.",
                res.reviews, needed
            ),
            UiLanguage::En => format!(
                "Not enough reviews yet: {} of {} needed (reviews at least one day apart).",
                res.reviews, needed
            ),
        }
    } else if !res.fitted {
        match language {
            UiLanguage::Pl => format!(
                "Obecne parametry najlepiej pasują do {} powtórek.",
                res.reviews
            ),
            UiLanguage::De => format!(
                "Die aktuellen Parameter passen bereits optimal zu {} Wiederholungen.",
                res.reviews
            ),
            UiLanguage::En => format!(
                "The parameters in use already fit your {} reviews best.",
                res.reviews
            ),
        }
    } else if !saved {
        match language {
            UiLanguage::Pl => {
                "Nie udało się zapisać dopasowanych parametrów w ustawieniach notatnika."
                    .to_string()
            }
            UiLanguage::De => {
                "Die optimierten Parameter konnten nicht gespeichert werden.".to_string()
            }
            UiLanguage::En => "Could not save fitted parameters to notebook settings.".to_string(),
        }
    } else {
        match language {
            UiLanguage::Pl => format!(
                "Dopasowano do {} powtórek ({} fiszek): lepsza prognoza o {:.1}%.",
                res.reviews, res.cards, improvement_pct
            ),
            UiLanguage::De => format!(
                "An {} Wiederholungen ({} Karten) angepasst: {:.1}% bessere Vorhersage.",
                res.reviews, res.cards, improvement_pct
            ),
            UiLanguage::En => format!(
                "Fitted to {} reviews of {} cards: {:.1}% better prediction.",
                res.reviews, res.cards, improvement_pct
            ),
        }
    };

    Ok(FlashcardsFitResult {
        fitted: res.fitted,
        saved,
        reset: false,
        cards: res.cards,
        reviews: res.reviews,
        needed,
        loss_before: res.loss_before,
        loss_after: res.loss_after,
        improvement_pct,
        weights: res.weights.to_vec(),
        summary,
    })
}

fn skip_frontmatter(lines: &[&str]) -> usize {
    if lines.first().map(|l| l.trim()) != Some("---") {
        return 0;
    }
    for (idx, line) in lines.iter().enumerate().skip(1) {
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
            return idx + 1;
        }
    }
    0
}

/// Whether the line gives the property `key`, in letters of either case.
fn is_property_line_of(trimmed: &str, key: &str) -> bool {
    let name = trimmed.split_once("::").map(|(name, _)| name);
    name.is_some_and(|name| name.eq_ignore_ascii_case(key))
}

// ---- Habits (.brulion/habits.json + Markdown habit:: / nawyk:: discovery) -----------------------

/// `.brulion/habits.json`: its habits, and what of it this version could not read.
#[derive(Debug, Clone, Default)]
struct HabitsStoreFile {
    habits: Vec<Stored<StoredHabit>>,
    /// Tombstones of deleted habits (canonical IDs and folded names) so Markdown-discovered habits
    /// (`#nawyk` / `#habit` journal check-ins) never resurrect after deletion. It also holds what
    /// [`remember_schedule`] writes: Brulion 0.53.0 drops every field it does not know when it
    /// saves this file, but carries this list along as it is.
    deleted_ids: BTreeSet<String>,
    /// What that list has in the file beside texts. Kept apart, not with the list as a whole:
    /// nearly every habit read in a note changes it.
    unread_ids: Vec<serde_json::Value>,
    kept: Kept,
}

/// The file as it is written, with a habit as `H`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HabitsFileJson<H> {
    #[serde(default = "Vec::new")]
    habits: Vec<H>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    deleted_ids: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredHabit {
    id: String,
    name: String,
    #[serde(default = "default_target_per_week")]
    target_per_week: u32,
    #[serde(default)]
    schedule_kind: HabitScheduleKind,
    #[serde(default)]
    weekdays: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schedule_interval: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    month_day: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schedule_period: Option<HabitSchedulePeriod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schedule_times: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schedule_raw: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start_date: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    schedule_edited: bool,
    #[serde(default)]
    kind: HabitKind,
    #[serde(default)]
    target_value: Option<f64>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    completed_dates: BTreeSet<String>,
    #[serde(default)]
    skipped_dates: BTreeSet<String>,
    /// Days with an open check (`[ ]`, `[/]`, `TODO`, …) in a daily note, all of them copies: a
    /// habit without `start::` starts on its first recorded day (docs/SYNTAX.md "Habits"), and a
    /// note that is encrypted later says no more what it was. Where the note can be read, or is
    /// gone, there is no such copy. Not in `journal_dates`: older versions know that list.
    #[serde(
        default,
        skip_serializing_if = "BTreeSet::is_empty",
        with = "days_by_month"
    )]
    open_dates: BTreeSet<String>,
    /// Days whose tick was taken back in the view and that no note has a check for: the file's own
    /// open days, so that taking the earliest tick back does not move the start. Brulion 0.54.0
    /// writes this list back as it is.
    #[serde(
        default,
        skip_serializing_if = "BTreeSet::is_empty",
        with = "days_by_month"
    )]
    cleared_dates: BTreeSet<String>,
    /// The days of `completed_dates` and `skipped_dates` that are copies of a check in a daily
    /// note: for older versions, which read this file alone, and for a day whose note cannot be
    /// read (it is encrypted, or not synced yet). Where there is a note, it says what such a day
    /// is. A day without this mark is this file's own, also when an older version has dropped the
    /// marks: nothing is lost by it.
    #[serde(
        default,
        skip_serializing_if = "BTreeSet::is_empty",
        with = "days_by_month"
    )]
    journal_dates: BTreeSet<String>,
    #[serde(default)]
    values_by_date: BTreeMap<String, f64>,
}

/// [`StoredHabit::open_dates`] in the file.
const OPEN_DATES: &str = "openDates";
/// [`StoredHabit::cleared_dates`] in the file.
const CLEARED_DATES: &str = "clearedDates";
/// [`StoredHabit::journal_dates`] in the file.
const JOURNAL_DATES: &str = "journalDates";
/// What of a habit in the file changes with the checks in the notes ([`apply_journal_checks`]).
const DAYS_FROM_NOTES: [&str; 5] = [
    "completedDates",
    "skippedDates",
    OPEN_DATES,
    CLEARED_DATES,
    JOURNAL_DATES,
];

/// Days as `{"2026-12": "03 05"}`. One string a day would, with ten years of thirty habits, take
/// `.brulion/habits.json` past the 4 MB up to which Brulion 0.53.0 reads it.
mod days_by_month {
    use std::collections::{BTreeMap, BTreeSet};

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(days: &BTreeSet<String>, to: S) -> Result<S::Ok, S::Error> {
        let mut months: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (month, day) in days.iter().filter_map(|day| day.rsplit_once('-')) {
            months.entry(month).or_default().push(day);
        }
        let months: BTreeMap<_, _> = months.iter().map(|(m, days)| (m, days.join(" "))).collect();
        months.serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<BTreeSet<String>, D::Error> {
        let months = BTreeMap::<String, String>::deserialize(from)?;
        Ok(months
            .iter()
            .flat_map(|(month, days)| {
                days.split_whitespace()
                    .map(move |day| format!("{month}-{day}"))
            })
            .collect())
    }
}

const fn default_target_per_week() -> u32 {
    7
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn normalize_weekdays(days: &[u8]) -> Vec<u8> {
    let mut set: BTreeSet<u8> = BTreeSet::new();
    for &d in days {
        if (1..=7).contains(&d) {
            set.insert(d);
        }
    }
    set.into_iter().collect()
}

const HABITS_PLUGIN_ID: &str = "nawyki";

/// Instruction budget for `nawyki` `list`/`stats` calls (matching `brulion-cli/src/commands/habits.rs`).
const HABITS_LIST_FUEL: u64 = 10_000_000_000;

struct HabitsModuleCache {
    entries: HashMap<(String, String), WasmiModule>,
}

fn habits_wasmi_engine() -> &'static WasmiEngine {
    static ENGINE: OnceLock<WasmiEngine> = OnceLock::new();
    ENGINE.get_or_init(new_wasmi_engine)
}

fn compile_habits_module(id: &str, hash: &str, bytes: &[u8]) -> Result<WasmiModule, RpcError> {
    static CACHE: OnceLock<Mutex<HabitsModuleCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(HabitsModuleCache {
            entries: HashMap::new(),
        })
    });
    let key = (id.to_string(), hash.to_string());
    if let Ok(guard) = cache.lock()
        && let Some(module) = guard.entries.get(&key)
    {
        return Ok(module.clone());
    }
    let module = compile_module(habits_wasmi_engine(), id, bytes)
        .map_err(|e| RpcError::internal(format!("Failed to compile habits plugin: {e}")))?;
    if let Ok(mut guard) = cache.lock() {
        if guard.entries.len() >= 16 {
            guard.entries.clear();
        }
        guard.entries.insert(key, module.clone());
    }
    Ok(module)
}

fn habits_schedule_cache() -> &'static Mutex<HashMap<(String, String), ParsedHabitSchedule>> {
    static CACHE: OnceLock<Mutex<HashMap<(String, String), ParsedHabitSchedule>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone)]
struct ResolvedHabitsPlugin {
    id: String,
    title: String,
    hash: String,
    permissions: Vec<String>,
    bytes: Vec<u8>,
    data: BTreeMap<String, DataValue>,
    is_override: bool,
}

fn resolve_builtin_habits_plugin() -> Result<ResolvedHabitsPlugin, RpcError> {
    let plugin = builtin_wasm_plugin(HABITS_PLUGIN_ID)
        .ok_or_else(|| RpcError::internal("Built-in habits plugin (nawyki) is unavailable"))?;
    let hash = builtin_module_hash(HABITS_PLUGIN_ID, &plugin);
    Ok(ResolvedHabitsPlugin {
        id: HABITS_PLUGIN_ID.to_string(),
        title: "Nawyki".to_string(),
        hash,
        permissions: plugin.permissions,
        bytes: plugin.bytes,
        data: plugin.data,
        is_override: false,
    })
}

/// Resolves the active habits WASM plugin: checks for an approved user WASM plugin note in
/// `Plugins/` / `Wtyczki/` / `Erweiterungen/` with `overrides: nawyki`, otherwise falls back
/// to the built-in `nawyki.wasm`. Unapproved or tampered override pages are never executed.
fn resolve_habits_plugin(
    fs: &dyn VaultFs,
    vault_root: &str,
    index: &VaultIndex,
    language: UiLanguage,
) -> Result<ResolvedHabitsPlugin, RpcError> {
    let mut candidates: Vec<String> = Vec::new();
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
        if is_wasm_plugin_page(rel, note, content) {
            candidates.push(rel.to_string());
        }
    }
    candidates.sort();
    for rel in candidates {
        let ExtensionApproval::Approved(approved) =
            verify_extension_approval(fs, vault_root, &rel, Some(index))
        else {
            continue;
        };
        let Ok((wp, bytes, hash)) = approved.into_verified_wasm() else {
            continue;
        };
        if builtin_for(&wp.overrides) == HABITS_PLUGIN_ID {
            let mut title = wp.title;
            if title.is_empty() {
                title = paths::page_title(&rel).to_string();
            }
            return Ok(ResolvedHabitsPlugin {
                id: HABITS_PLUGIN_ID.to_string(),
                title,
                hash,
                permissions: wp.permissions,
                bytes,
                data: BTreeMap::new(),
                is_override: true,
            });
        }
    }
    let mut builtin = resolve_builtin_habits_plugin()?;
    builtin.title = match language {
        UiLanguage::Pl => "Nawyki",
        UiLanguage::En => "Habits",
        UiLanguage::De => "Gewohnheiten",
    }
    .to_string();
    Ok(builtin)
}

fn lang_code(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "pl",
        UiLanguage::En => "en",
        UiLanguage::De => "de",
    }
}

/// Minimal clock/language/week-start `Host` for stateless plugin calls (`schedule`, `stats`)
/// with zero vault I/O or index scanning.
struct StatelessHabitsHost {
    today: Date,
    language: UiLanguage,
    week_start: i64,
}

impl Host for StatelessHabitsHost {
    fn pages(&mut self, _tag: &str) -> Vec<String> {
        Vec::new()
    }
    fn read(&mut self, _page: &str) -> Option<String> {
        None
    }
    fn page(&mut self, _page: &str) -> VariantMap {
        VariantMap::new()
    }
    fn blocks(&mut self, _query: &BlockQuery) -> Vec<Variant> {
        Vec::new()
    }
    fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
        Vec::new()
    }
    fn query(&mut self, _source: &str, _limit: usize) -> Result<VariantMap, HostError> {
        Err("not available in stateless habits call".into())
    }
    fn write(&mut self, _ext: &str, _page: &str, _content: &str) -> Result<(), HostError> {
        Err("read-only stateless habits call".into())
    }
    fn append_to_journal(&mut self, _ext: &str, _date: &str, _md: &str) -> Result<(), HostError> {
        Err("read-only stateless habits call".into())
    }
    fn replace_block(
        &mut self,
        _ext: &str,
        _reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, HostError> {
        Err("read-only stateless habits call".into())
    }
    fn today(&mut self) -> String {
        iso_date(self.today)
    }
    fn week_start(&mut self) -> i64 {
        self.week_start
    }
    fn language(&mut self) -> String {
        lang_code(self.language).to_string()
    }
    fn ui_language(&mut self) -> String {
        lang_code(self.language).to_string()
    }
    fn timer(&mut self, _ext: &str, _seconds: i64, _label: &str) {}
    fn log(&mut self, _ext: &str, _message: &str) {}
}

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

fn habits_property_text(value: &Value) -> String {
    match value {
        Value::StringList(_) | Value::List(_) => value.to_string_list().join(", "),
        other => other.to_qstring(),
    }
}

fn habits_props_map(props: &brulion_markdown::types::Properties) -> Variant {
    Variant::Map(
        props
            .iter()
            .map(|(k, v)| (k.clone(), vtext(habits_property_text(v))))
            .collect(),
    )
}

fn habits_block_map(
    path: &str,
    note: &ParsedNote,
    lines: &[Line<'_>],
    block_idx: usize,
) -> Variant {
    let block = &note.blocks[block_idx];
    let line = lines.get(block.line).map(|l| l.text).unwrap_or("");
    let mut map = VariantMap::new();
    map.insert("ref".into(), vtext(format_line_ref(path, block.line, line)));
    map.insert("page".into(), vtext(&note.title));
    map.insert("path".into(), vtext(path));
    map.insert("line".into(), Variant::Int(block.line as i64 + 1));
    map.insert("text".into(), vtext(block_line_text(line)));
    map.insert("tags".into(), Variant::StringList(block.tags.clone()));
    map.insert("props".into(), habits_props_map(&block.properties));
    let plain_source: &str = match &block.task {
        Some(task) => &task.text,
        None => &block.text,
    };
    map.insert("plain".into(), vtext(plain_words(plain_source)));
    if let Some(date) = note.journal_date {
        map.insert("date".into(), vtext(iso_date(date)));
    }
    if let Some(task) = &block.task {
        let status = task_character(line).unwrap_or_else(|| status_char(task.status).to_string());
        map.insert("task".into(), vtext(status));
    }
    map.insert("children".into(), Variant::List(Vec::new()));
    Variant::Map(map)
}

/// Fast in-memory `Host` snapshot built directly from `&VaultIndex` containing only
/// habit-defining notes, `#nawyk`/`#habit` journal check blocks, and (for `set`) the target
/// day's note(s) and journal template — avoiding re-reading or re-parsing a 10k-note vault.
struct HabitsPluginHost {
    today: Date,
    now_local: DateTime,
    tz: TimeZone,
    language: UiLanguage,
    week_start: i64,
    dialect: DialectConfig,
    journals_folder: String,
    journal_file_format: String,
    journal_template: String,
    new_journal_content: Option<(Date, String, String)>,
    pages_with_def: Vec<String>,
    page_meta: HashMap<String, VariantMap>,
    page_texts: HashMap<String, String>,
    def_blocks: Vec<Variant>,
    check_blocks: Vec<(Date, String, Variant)>,
    encrypted_target_day: Option<Date>,
    dry_writes: Vec<DryWrite>,
    dry_write_idx: HashMap<String, usize>,
}

impl HabitsPluginHost {
    #[allow(clippy::too_many_arguments)]
    fn from_index(
        vault: &mut Vault,
        index: &VaultIndex,
        now_local: DateTime,
        tz: &TimeZone,
        language: UiLanguage,
        target_day: Option<Date>,
    ) -> Self {
        let cfg = vault.config().clone();
        let dialect = dialect_config(&cfg);
        let week_start =
            sanitize_week_start(i64::from(cfg.week_starts_on)).to_monday_one_offset() as i64;
        let mut pages_with_def = Vec::new();
        let mut page_meta = HashMap::new();
        let mut page_texts = HashMap::new();
        let mut def_blocks = Vec::new();
        let mut check_blocks = Vec::new();

        index.for_each_note(|path, note| {
            let has_page_def =
                note.properties.contains_key("habit") || note.properties.contains_key("nawyk");
            let is_journal = note.journal_date.is_some();
            let wants_blocks = has_page_def
                || note.blocks.iter().any(|b| {
                    (b.kind != BlockKind::Frontmatter
                        && (b.properties.contains_key("habit")
                            || b.properties.contains_key("nawyk")))
                        || (is_journal && b.tags.iter().any(|t| is_check_tag(t)))
                });
            if !has_page_def && !wants_blocks {
                return;
            }
            let content = index.content(path).unwrap_or_else(|| "".into());
            let lines = split_lines(&content);
            if has_page_def {
                pages_with_def.push(path.to_string());
                let mut map = VariantMap::new();
                map.insert("name".into(), vtext(&note.title));
                map.insert("path".into(), vtext(path));
                map.insert("tags".into(), Variant::StringList(page_tags(note)));
                map.insert("props".into(), habits_props_map(&note.properties));
                if let Some(date) = note.journal_date {
                    map.insert("date".into(), vtext(iso_date(date)));
                }
                page_meta.insert(path.to_string(), map);
                page_texts.insert(path.to_string(), content.to_string());
            }
            for (i, block) in note.blocks.iter().enumerate() {
                if block.kind != BlockKind::Frontmatter
                    && (block.properties.contains_key("habit")
                        || block.properties.contains_key("nawyk"))
                {
                    def_blocks.push(habits_block_map(path, note, &lines, i));
                }
                if let Some(day) = note.journal_date
                    && block.tags.iter().any(|t| is_check_tag(t))
                {
                    check_blocks.push((
                        day,
                        path.to_string(),
                        habits_block_map(path, note, &lines, i),
                    ));
                }
            }
        });
        pages_with_def.sort();
        check_blocks.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let mut encrypted_target_day = None;
        let mut new_journal_content = None;
        if let Some(day) = target_day {
            if encrypted_note_of(vault, day).is_some() {
                encrypted_target_day = Some(day);
            } else {
                let paths = journal_paths_for_date(vault, day);
                for path in paths {
                    if let Some(text) = vault.read_text(&path) {
                        let title = index
                            .note(&path)
                            .map(|n| n.title.clone())
                            .unwrap_or_else(|| paths::page_title(&path).to_string());
                        let mut map = VariantMap::new();
                        map.insert("name".into(), vtext(&title));
                        map.insert("path".into(), vtext(&path));
                        map.insert("date".into(), vtext(iso_date(day)));
                        page_meta.entry(path.clone()).or_insert(map);
                        page_texts.insert(path, text);
                    }
                }
                let day_file = journal_file_for(vault, day);
                let rendered = new_journal_text(
                    vault,
                    day,
                    &Now::new(now_local, tz.clone()),
                    language.to_dates_locale(),
                );
                new_journal_content = Some((day, day_file, rendered));
            }
            if !cfg.journal_template.trim().is_empty()
                && let Some(tpl) = vault.read_text(cfg.journal_template.trim())
            {
                page_texts.insert(cfg.journal_template.trim().to_string(), tpl);
            }
        }

        Self {
            today: now_local.date(),
            now_local,
            tz: tz.clone(),
            language,
            week_start,
            dialect,
            journals_folder: cfg.journals_folder,
            journal_file_format: cfg.journal_file_format,
            journal_template: cfg.journal_template,
            new_journal_content,
            pages_with_def,
            page_meta,
            page_texts,
            def_blocks,
            check_blocks,
            encrypted_target_day,
            dry_writes: Vec::new(),
            dry_write_idx: HashMap::new(),
        }
    }

    fn current_text(&self, path: &str) -> Option<&str> {
        if let Some(&idx) = self.dry_write_idx.get(path) {
            return Some(&self.dry_writes[idx].after);
        }
        self.page_texts.get(path).map(String::as_str)
    }

    fn record_write(&mut self, path: &str, existed: bool, before: String, after: String) {
        if let Some(&idx) = self.dry_write_idx.get(path) {
            self.dry_writes[idx].after = after;
        } else {
            let idx = self.dry_writes.len();
            self.dry_writes.push(DryWrite {
                path: path.to_string(),
                before,
                after,
                existed,
            });
            self.dry_write_idx.insert(path.to_string(), idx);
        }
    }

    fn resolve_ref(&self, reference: &str) -> Result<(String, String, usize), HostError> {
        let (path, rest) = reference
            .split_once("#L")
            .ok_or_else(|| format!("stale: {reference}"))?;
        let line_str = rest.split('@').next().unwrap_or(rest);
        let line_1based: usize = line_str
            .parse()
            .map_err(|_| format!("stale: {reference}"))?;
        let line = line_1based
            .checked_sub(1)
            .ok_or_else(|| format!("stale: {reference}"))?;
        let content = self
            .current_text(path)
            .ok_or_else(|| format!("stale: {reference}"))?
            .to_string();
        Ok((path.to_string(), content, line))
    }

    fn block_of_line(&self, path: &str, content: &str, line: usize) -> Option<(usize, usize)> {
        let note = parse_note(path, content, &self.dialect, &self.tz);
        note.blocks
            .iter()
            .find(|b| b.line == line)
            .map(|b| (b.line, b.end_line))
    }
}

impl Host for HabitsPluginHost {
    fn pages(&mut self, _tag: &str) -> Vec<String> {
        self.pages_with_def.clone()
    }

    fn find_pages(&mut self, query: &PageQuery) -> Vec<String> {
        let wants_def = query
            .props
            .iter()
            .any(|p| p.eq_ignore_ascii_case("habit") || p.eq_ignore_ascii_case("nawyk"));
        if wants_def {
            self.pages_with_def.clone()
        } else {
            Vec::new()
        }
    }

    fn read(&mut self, page: &str) -> Option<String> {
        self.current_text(page).map(str::to_string)
    }

    fn page(&mut self, page: &str) -> VariantMap {
        if let Some(meta) = self.page_meta.get(page) {
            return meta.clone();
        }
        let key = fold_key(page);
        self.page_meta
            .values()
            .find(|meta| {
                meta.get("name")
                    .is_some_and(|v| fold_key(&v.to_qstring()) == key)
            })
            .cloned()
            .unwrap_or_default()
    }

    fn blocks(&mut self, query: &BlockQuery) -> Vec<Variant> {
        let tag = query.tag.trim().to_ascii_lowercase();
        let wants_def = query
            .props
            .iter()
            .any(|p| p.eq_ignore_ascii_case("habit") || p.eq_ignore_ascii_case("nawyk"));
        if wants_def && tag.is_empty() {
            return self.def_blocks.clone();
        }
        if !tag.is_empty() {
            let from = (!query.from.is_empty())
                .then(|| parse_iso_date(&query.from))
                .flatten();
            let to = (!query.to.is_empty())
                .then(|| parse_iso_date(&query.to))
                .flatten();
            return self
                .check_blocks
                .iter()
                .filter(|(day, _, v)| {
                    if from.is_some_and(|f| *day < f) || to.is_some_and(|t| *day > t) {
                        return false;
                    }
                    v.get("tags")
                        .to_string_list()
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case(&tag))
                })
                .map(|(_, _, v)| v.clone())
                .collect();
        }
        Vec::new()
    }

    fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
        Vec::new()
    }

    fn query(&mut self, source: &str, limit: usize) -> Result<VariantMap, HostError> {
        let tokens: Vec<&str> = source.split_whitespace().collect();
        let wants_pages = tokens.iter().any(|t| t.eq_ignore_ascii_case("type:pages"));
        let date_filter = tokens
            .iter()
            .find_map(|t| t.strip_prefix("date:"))
            .and_then(parse_iso_date);
        if wants_pages
            && let Some(day) = date_filter
            && tokens.len() == 2
        {
            let day_iso = iso_date(day);
            let mut items = Vec::new();
            for (path, meta) in &self.page_meta {
                if journal_date_from_path(path, &self.dialect) == Some(day)
                    || meta.get("date").is_some_and(|v| v.to_qstring() == day_iso)
                {
                    let mut item = VariantMap::new();
                    let name = meta
                        .get("name")
                        .map(Variant::to_qstring)
                        .unwrap_or_else(|| paths::page_title(path).to_string());
                    item.insert("page".into(), vtext(name));
                    item.insert("path".into(), vtext(path));
                    items.push(Variant::Map(item));
                    if limit > 0 && items.len() >= limit {
                        break;
                    }
                }
            }
            let mut out = VariantMap::new();
            out.insert("items".into(), Variant::List(items));
            return Ok(out);
        }
        Err("not available here".into())
    }

    fn write(&mut self, _ext: &str, _page: &str, _content: &str) -> Result<(), HostError> {
        Err("not available here".into())
    }

    fn append_to_journal(
        &mut self,
        _ext: &str,
        date: &str,
        markdown: &str,
    ) -> Result<(), HostError> {
        let day = parse_iso_date(date).ok_or_else(|| format!("bad date: {date}"))?;
        if self.encrypted_target_day == Some(day) {
            return Err(format!(
                "the daily note of {date} is encrypted: nothing was written"
            ));
        }
        let existing_path = self
            .dry_writes
            .iter()
            .find(|w| journal_date_from_path(&w.path, &self.dialect) == Some(day))
            .map(|w| w.path.clone())
            .or_else(|| {
                self.page_texts
                    .keys()
                    .find(|p| journal_date_from_path(p, &self.dialect) == Some(day))
                    .cloned()
            });
        let (path, existed, before) = if let Some(path) = existing_path {
            let text = self.current_text(&path).unwrap_or_default().to_string();
            let existed = !self
                .dry_write_idx
                .get(&path)
                .is_some_and(|&i| !self.dry_writes[i].existed);
            (path, existed, text)
        } else if let Some((target_day, day_file, rendered)) = self.new_journal_content.clone()
            && target_day == day
        {
            (day_file, false, rendered)
        } else {
            return Err(format!("cannot open the daily note of {date}"));
        };
        let after = if markdown.is_empty() {
            before.clone()
        } else {
            append_block(&before, markdown)
        };
        let orig_before = if existed {
            self.page_texts.get(&path).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        self.record_write(&path, existed, orig_before, after);
        Ok(())
    }

    fn replace_block(
        &mut self,
        _ext: &str,
        _reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, HostError> {
        Err("not available here".into())
    }

    fn insert_block(
        &mut self,
        _ext: &str,
        reference: &str,
        markdown: &str,
        at: InsertAt,
    ) -> Result<String, HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let (start_line, end_line) = self
            .block_of_line(&path, &content, line)
            .ok_or_else(|| format!("stale: {reference}"))?;
        let placement = match at {
            InsertAt::Before => Placement::Before,
            InsertAt::After => Placement::After,
            InsertAt::Child => Placement::Child,
        };
        let (edited, first) =
            insert_block_lines(&content, start_line, end_line, markdown, placement, "")
                .ok_or_else(|| "nothing to insert".to_string())?;
        let existed = !self
            .dry_write_idx
            .get(&path)
            .is_some_and(|&i| !self.dry_writes[i].existed);
        let orig_before = if existed {
            self.page_texts.get(&path).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        self.record_write(&path, existed, orig_before, edited.clone());
        let line_text = split_lines(&edited)
            .get(first)
            .map(|l| l.text.to_string())
            .unwrap_or_default();
        Ok(format_line_ref(&path, first, &line_text))
    }

    fn set_task(&mut self, _ext: &str, reference: &str, status: &str) -> Result<String, HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let wanted = status_from_checkbox(status.chars().next().unwrap_or(' '));
        let line_text = split_lines(&content)
            .get(line)
            .map(|l| l.text.to_string())
            .unwrap_or_default();
        let current = task_character(&line_text);
        let differs = match current {
            None => true,
            Some(c) => status_from_checkbox(c.chars().next().unwrap_or(' ')) != wanted,
        };
        let edited = if differs {
            // Update repeating habit checks in place (matching `docs/SYNTAX.md`).
            set_habit_check_status(&content, line, wanted, self.today)
        } else {
            content.clone()
        };
        if edited != content {
            let existed = !self
                .dry_write_idx
                .get(&path)
                .is_some_and(|&i| !self.dry_writes[i].existed);
            let orig_before = if existed {
                self.page_texts.get(&path).cloned().unwrap_or_default()
            } else {
                String::new()
            };
            self.record_write(&path, existed, orig_before, edited.clone());
        }
        let after_line = split_lines(&edited)
            .get(line)
            .map(|l| l.text.to_string())
            .unwrap_or_default();
        Ok(format_line_ref(&path, line, &after_line))
    }

    fn today(&mut self) -> String {
        iso_date(self.today)
    }

    fn now(&mut self) -> String {
        format!(
            "{} {:02}:{:02}",
            iso_date(self.now_local.date()),
            self.now_local.hour(),
            self.now_local.minute()
        )
    }

    fn week_start(&mut self) -> i64 {
        self.week_start
    }

    fn language(&mut self) -> String {
        lang_code(self.language).to_string()
    }

    fn ui_language(&mut self) -> String {
        lang_code(self.language).to_string()
    }

    fn timer(&mut self, _ext: &str, _seconds: i64, _label: &str) {}
    fn log(&mut self, _ext: &str, _message: &str) {}

    fn app(
        &mut self,
        _ext: &str,
        operation: &str,
        args: &VariantMap,
    ) -> Result<Variant, HostError> {
        if operation == "get" {
            let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
            return match key.as_str() {
                "journalsFolder" => Ok(vtext(&self.journals_folder)),
                "journalFileFormat" => Ok(vtext(&self.journal_file_format)),
                "journalTemplate" => Ok(vtext(&self.journal_template)),
                _ => Ok(Variant::Null),
            };
        }
        Ok(Variant::Null)
    }
}

fn run_habits_plugin_stateless(
    plugin: &ResolvedHabitsPlugin,
    command: &str,
    args: VariantMap,
    today: Date,
    language: UiLanguage,
    week_start: Weekday,
) -> Result<VariantMap, RpcError> {
    let module = compile_habits_module(&plugin.id, &plugin.hash, &plugin.bytes)?;
    let host = Rc::new(RefCell::new(StatelessHabitsHost {
        today,
        language,
        week_start: week_start.to_monday_one_offset() as i64,
    }));
    let engine = WasmEngine::new();
    let limits = WasmLimits {
        fuel: HABITS_LIST_FUEL,
        ..WasmLimits::default()
    };
    engine
        .start_with_engine(
            habits_wasmi_engine().clone(),
            host as Rc<RefCell<dyn Host>>,
            limits,
        )
        .map_err(|e| RpcError::internal(format!("Habits WASM engine failed to start: {e}")))?;
    let mut wp = WasmPlugin::new(&plugin.id, Vec::new()).permissions(plugin.permissions.clone());
    wp.name = plugin.title.clone();
    wp.data = plugin.data.clone();
    let loaded = engine.load_compiled(&wp, module);
    if !loaded.ok() {
        return Err(RpcError::internal(format!(
            "Habits plugin failed to load: {}",
            loaded.error
        )));
    }
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(""));
    ctx.insert("selection".into(), vtext(""));
    ctx.insert("args".into(), Variant::Map(args));
    let res = engine.run_command(&plugin.id, command, &ctx);
    if !res.ok() {
        return Err(RpcError::internal(format!(
            "Habits plugin command `{command}` failed: {}",
            res.error
        )));
    }
    Ok(res.value.to_map())
}

#[allow(clippy::too_many_arguments)]
fn run_habits_plugin_indexed(
    plugin: &ResolvedHabitsPlugin,
    vault: &mut Vault,
    index: &VaultIndex,
    command: &str,
    args: VariantMap,
    target_day: Option<Date>,
    now_local: DateTime,
    tz: &TimeZone,
    language: UiLanguage,
) -> Result<(VariantMap, Vec<DryWrite>), RpcError> {
    let module = compile_habits_module(&plugin.id, &plugin.hash, &plugin.bytes)?;
    let limits = WasmLimits {
        fuel: HABITS_LIST_FUEL,
        ..WasmLimits::default()
    };
    let mut wp = WasmPlugin::new(&plugin.id, Vec::new()).permissions(plugin.permissions.clone());
    wp.name = plugin.title.clone();
    wp.data = plugin.data.clone();
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(""));
    ctx.insert("selection".into(), vtext(""));
    ctx.insert("args".into(), Variant::Map(args));

    if plugin.is_override {
        // User overrides get a full dry-run `NotebookHost` so they can inspect any page/block.
        let mut host_vault = Vault::new(
            vault.root_path(),
            vault.device_state_path(),
            vault.fs(),
            Arc::new(FixedVaultClock {
                now_ms: 0,
                time_zone: tz.clone(),
            }),
        );
        host_vault
            .open()
            .map_err(|e| RpcError::internal(format!("Habits override vault open failed: {e}")))?;
        let host_index = build_index(&mut host_vault);
        let cfg = vault.config().clone();
        let rc_vault = Rc::new(RefCell::new(host_vault));
        let rc_index = Rc::new(RefCell::new(host_index));
        let mut raw_host = NotebookHost::new(
            rc_vault,
            rc_index,
            HostOptions {
                now: Some(Rc::new(move || now_local)),
                language: lang_code(language).to_string(),
                ui_language: lang_code(language).to_string(),
                dry_run: true,
                update_index: false,
                ..HostOptions::default()
            },
        );
        raw_host.on_app = Some(Box::new(move |_, operation, op_args| {
            if operation == "get" {
                let key = op_args
                    .get("key")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                return match key.as_str() {
                    "journalsFolder" => Ok(vtext(&cfg.journals_folder)),
                    "journalFileFormat" => Ok(vtext(&cfg.journal_file_format)),
                    "journalTemplate" => Ok(vtext(&cfg.journal_template)),
                    _ => Ok(Variant::Null),
                };
            }
            Ok(Variant::Null)
        }));
        let host = Rc::new(RefCell::new(raw_host));
        let engine = WasmEngine::new();
        engine
            .start_with_engine(
                habits_wasmi_engine().clone(),
                Rc::clone(&host) as Rc<RefCell<dyn Host>>,
                limits,
            )
            .map_err(|e| RpcError::internal(format!("Habits WASM engine failed to start: {e}")))?;
        let loaded = engine.load_compiled(&wp, module);
        if !loaded.ok() {
            return Err(RpcError::internal(format!(
                "Habits override plugin failed to load: {}",
                loaded.error
            )));
        }
        let res = engine.run_command(&plugin.id, command, &ctx);
        if !res.ok() {
            return Err(RpcError::internal(format!(
                "Habits override command `{command}` failed: {}",
                res.error
            )));
        }
        let writes = host.borrow().dry_writes().to_vec();
        return Ok((res.value.to_map(), writes));
    }

    let host = Rc::new(RefCell::new(HabitsPluginHost::from_index(
        vault, index, now_local, tz, language, target_day,
    )));
    let engine = WasmEngine::new();
    engine
        .start_with_engine(
            habits_wasmi_engine().clone(),
            Rc::clone(&host) as Rc<RefCell<dyn Host>>,
            limits,
        )
        .map_err(|e| RpcError::internal(format!("Habits WASM engine failed to start: {e}")))?;
    let loaded = engine.load_compiled(&wp, module);
    if !loaded.ok() {
        return Err(RpcError::internal(format!(
            "Habits plugin failed to load: {}",
            loaded.error
        )));
    }
    let res = engine.run_command(&plugin.id, command, &ctx);
    if !res.ok() {
        return Err(RpcError::internal(format!(
            "Habits plugin command `{command}` failed: {}",
            res.error
        )));
    }
    let writes = host.borrow().dry_writes.clone();
    Ok((res.value.to_map(), writes))
}

fn map_override_list_to_summary(listed: &VariantMap, today: Date) -> HabitsSummaryResult {
    let today_iso = iso_date(today);
    let items = listed
        .get("habits")
        .map(Variant::to_list)
        .unwrap_or_default();
    let mut habits = Vec::with_capacity(items.len());
    for item in items {
        let m = item.to_map();
        let id = m.get("id").map(Variant::to_qstring).unwrap_or_default();
        let name = m.get("name").map(Variant::to_qstring).unwrap_or_default();
        if id.is_empty() && name.is_empty() {
            continue;
        }
        let valid = m.get("valid").map(Variant::to_bool).unwrap_or(true);
        let streak_obj = m.get("streak").map(Variant::to_map).unwrap_or_default();
        let streak = streak_obj
            .get("current")
            .map(Variant::to_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let best_streak = streak_obj
            .get("longest")
            .map(Variant::to_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let streak_unit = match streak_obj.get("unit").map(Variant::to_qstring).as_deref() {
            Some("days") => Some(HabitStreakUnit::Days),
            Some("times") => Some(HabitStreakUnit::Times),
            Some("weeks") => Some(HabitStreakUnit::Weeks),
            Some("months") => Some(HabitStreakUnit::Months),
            Some("years") => Some(HabitStreakUnit::Years),
            _ => None,
        };
        let completed_today = m
            .get("today")
            .map(|t| t.get("mark").to_qstring() == "done")
            .unwrap_or(false);
        let completion_rate = m.get("rate").and_then(|v| {
            let r = v.to_f64();
            (v.is_number() && r.is_finite()).then(|| (r * 100.0).round().clamp(0.0, 100.0) as u32)
        });
        let days = m.get("days").map(Variant::to_list).unwrap_or_default();
        let last14_days: Vec<bool> = days
            .iter()
            .rev()
            .take(14)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|d| d.get("state").to_qstring() == "done")
            .collect();
        let completed_dates: Vec<String> = m
            .get("completedDates")
            .map(|v| {
                v.to_list()
                    .into_iter()
                    .map(|x| x.to_qstring())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let skipped_dates: Vec<String> = m
            .get("skippedDates")
            .map(|v| {
                v.to_list()
                    .into_iter()
                    .map(|x| x.to_qstring())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let schedule_kind = if !valid {
            HabitScheduleKind::Invalid
        } else {
            HabitScheduleKind::Daily
        };
        let schedule_raw = (!valid)
            .then(|| m.get("schedule").map(Variant::to_qstring))
            .flatten();
        habits.push(HabitEntry {
            id,
            name,
            target_per_week: if valid { 7 } else { 0 },
            streak,
            completed_today,
            last14_days,
            schedule_kind,
            weekdays: Vec::new(),
            schedule_interval: None,
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_label: m
                .get("scheduleText")
                .map(Variant::to_qstring)
                .filter(|s| !s.is_empty()),
            schedule_raw,
            kind: HabitKind::Boolean,
            target_value: None,
            unit: None,
            today_value: None,
            best_streak,
            streak_unit,
            completion_rate_30d: completion_rate.unwrap_or(0),
            completion_rate,
            scheduled_dates: None,
            completed_dates,
            skipped_dates,
            values_by_date: BTreeMap::new(),
        });
    }
    HabitsSummaryResult {
        today: listed
            .get("date")
            .map(Variant::to_qstring)
            .filter(|s| !s.is_empty())
            .unwrap_or(today_iso),
        habits,
        file_problem: None,
    }
}

/// Build the `habits.summary` snapshot relative to `today`, delegating habit discovery,
/// schedule parsing/formatting, and statistics to the active `nawyki` WASM plugin (or an
/// approved `overrides: nawyki` user WASM plugin) while reconciling `.brulion/habits.json`,
/// sync-conflict copies, and encrypted days in the host.
pub fn build_habits_summary(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    today: Date,
    language: UiLanguage,
) -> HabitsSummaryResult {
    clear_pending_toggle();
    let plugin = match resolve_habits_plugin(fs, vault.root_path(), index, language) {
        Ok(p) => p,
        Err(err) => {
            return HabitsSummaryResult {
                today: iso_date(today),
                habits: Vec::new(),
                file_problem: Some(err.message),
            };
        }
    };
    if plugin.is_override {
        let mut args = VariantMap::new();
        args.insert("date".into(), vtext(iso_date(today)));
        args.insert("days".into(), Variant::Int(14));
        args.insert("includeArchived".into(), Variant::Bool(false));
        args.insert("includeMarks".into(), Variant::Bool(true));
        return match run_habits_plugin_indexed(
            &plugin,
            vault,
            index,
            "list",
            args,
            None,
            today.at(12, 0, 0, 0),
            index.time_zone(),
            language,
        ) {
            Ok((listed, _)) => map_override_list_to_summary(&listed, today),
            Err(err) => HabitsSummaryResult {
                today: iso_date(today),
                habits: Vec::new(),
                file_problem: Some(err.message),
            },
        };
    }

    let week_start = sanitize_week_start(i64::from(vault.config().week_starts_on));
    // Without the file no habit has its ticks: none is shown rather than each with an empty
    // history.
    let (habits, file_problem) = match load_merged_habits(fs, vault, index) {
        Ok(merged) => {
            let names = shown_names(&merged.store, &merged.defined, None);
            let refs: Vec<&StoredHabit> = merged.store.habits.iter().map(|h| &**h).collect();
            match project_habits_via_plugin(&plugin, &refs, today, language, week_start) {
                Ok(projected) => {
                    let habits = projected
                        .into_iter()
                        .zip(names)
                        .map(|(habit, name)| HabitEntry { name, ..habit })
                        .collect();
                    (habits, None)
                }
                Err(err) => (Vec::new(), Some(err.message)),
            }
        }
        Err(unread) => (Vec::new(), Some(unread.message(language))),
    };
    HabitsSummaryResult {
        today: iso_date(today),
        habits,
        file_problem,
    }
}

fn habit_id(key: &str) -> String {
    format!("hab-{}", fnv1a64_hex(key.as_bytes()))
}

/// Create a new habit (daily / N times per week / specific weekdays; boolean or numeric target)
/// and persist it into `.brulion/habits.json` (and optionally append to `Habits.md` / `Nawyki.md`).
pub fn create_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsCreateParams,
    today: Date,
    language: UiLanguage,
) -> Result<HabitsToggleResult, RpcError> {
    clear_pending_toggle();
    let name = params.name.trim();
    if name.is_empty() {
        return Err(RpcError::invalid_params("Habit name cannot be empty"));
    }
    if params.schedule_kind == HabitScheduleKind::Invalid {
        return Err(RpcError::invalid_params("Habit schedule is not understood"));
    }

    let week_start = sanitize_week_start(i64::from(vault.config().week_starts_on));
    let merged = load_merged_habits(fs, vault, index).map_err(|e| e.refusal(language))?;
    let MergedHabits {
        mut store, defined, ..
    } = merged;
    let name = name_of_definition_shown_as(&store, &defined, name);
    let key = fold_key(name);
    let defined_id = habit_id(&key);
    let id = store.free_id(&key);

    let weekdays = normalize_weekdays(&params.weekdays);
    let (schedule_kind, target_per_week, norm_weekdays) = match params.schedule_kind {
        HabitScheduleKind::Daily => (HabitScheduleKind::Daily, 7, Vec::new()),
        HabitScheduleKind::TimesPerWeek => (
            HabitScheduleKind::TimesPerWeek,
            params.target_per_week.unwrap_or(3).clamp(1, 7),
            Vec::new(),
        ),
        HabitScheduleKind::Weekdays => {
            let wd = if weekdays.is_empty() {
                vec![1, 3, 5]
            } else {
                weekdays
            };
            (
                HabitScheduleKind::Weekdays,
                u32::try_from(wd.len()).unwrap_or(3).clamp(1, 7),
                wd,
            )
        }
        HabitScheduleKind::EveryNDays
        | HabitScheduleKind::MonthDay
        | HabitScheduleKind::TimesPerPeriod
        | HabitScheduleKind::Invalid => {
            return Err(RpcError::invalid_params(
                "Unsupported habit schedule kind for create",
            ));
        }
    };

    let (target_value, unit) = match params.kind {
        HabitKind::Boolean => (None, None),
        HabitKind::Numeric => {
            let tv = params
                .target_value
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(1.0);
            let u = params
                .unit
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            (Some(tv), u)
        }
    };

    let new_habit = StoredHabit {
        id,
        name: name.to_string(),
        target_per_week,
        schedule_kind,
        weekdays: norm_weekdays,
        schedule_interval: None,
        month_day: None,
        schedule_period: None,
        schedule_times: None,
        schedule_raw: None,
        start_date: None,
        schedule_edited: false,
        kind: params.kind,
        target_value,
        unit,
        completed_dates: BTreeSet::new(),
        skipped_dates: BTreeSet::new(),
        open_dates: BTreeSet::new(),
        cleared_dates: BTreeSet::new(),
        journal_dates: BTreeSet::new(),
        values_by_date: BTreeMap::new(),
    };

    if params.write_to_markdown {
        remember_schedule(&mut store.deleted_ids, &new_habit);
    }
    let schedule_text = format_habit_schedule_md(&new_habit, language);
    let def = defined.iter().find(|def| def.key == key);
    let is_new_page = def.is_some_and(|def| def.new_to_view);
    let is_held_back = def.is_some_and(|def| store.is_held_back(def));
    let follower = store.follower(&defined_id, &key);
    let habit_idx = store.habits.len();
    store.keep_days_of_name(name);
    store.habits.push(new_habit.into());

    let mut to_write = None;
    match (def, follower) {
        // No note defines the name: the first definition written is this habit's, also when a habit
        // of the same name was made without one. A hidden one may be in a note that is not here
        // yet: it stays hidden from a habit that writes none.
        // If an active definition is already shown under this plain name (e.g. `- Bieg #zdrowie`
        // or `- [[Bieg]]`), recognize it instead of appending a duplicate block.
        (None, _) => {
            let mut others = store.habits[..habit_idx].iter();
            let is_free = !store.deleted_ids.contains(&hidden_name(&key))
                && !others.any(|h| fold_key(&h.name) == key);
            let already_defined_as_shown = defined.iter().any(|d| {
                !store.is_held_back(d)
                    && fold_key(&d.shown_name) == key
                    && store.follower(&d.habit.id, &d.key).is_some()
            });
            if (params.write_to_markdown && !already_defined_as_shown) || is_free {
                store.follow(habit_idx, &defined_id, &key);
            }
            if params.write_to_markdown && !already_defined_as_shown {
                to_write = Some(DefinitionWrite::Append);
            }
        }
        // It is another habit's, of this name or renamed in the view: one definition stays, for
        // nothing would read a second one, and this habit has its own schedule.
        (Some(_), Some(_)) => {}
        // A deleted habit's: it stays hidden from this one until it says what was chosen here. A
        // page that is held back is nobody's, and nobody deleted it: it is not changed.
        (Some(def), None) => {
            if is_held_back {
                store.hold_back(&key);
            }
            if params.write_to_markdown {
                let habit = &store.habits[habit_idx];
                match definition_in_line(vault, def, habit, &schedule_text) {
                    Some(change) if change.before == change.after => {
                        store.follow(habit_idx, &defined_id, &key);
                        store.note_page(habit_idx, def);
                    }
                    change => {
                        if !is_held_back {
                            store.hide_definitions(&key);
                            to_write = change.map(DefinitionWrite::InLine);
                        }
                    }
                }
            }
        }
    }

    // The notes may have checks of this name already.
    apply_journal_checks(&mut store, vault, index);
    let habit = &store.habits[habit_idx];
    let mut projected = project_habit_entry_checked(habit, today, language, week_start)?;
    save_habits_store(fs, vault.root_path(), &store, language)?;

    // Best effort: a note that cannot be read or written, or is not UTF-8, is left as it is. The
    // habit is in `.brulion/habits.json` all the same, with the schedule chosen here.
    let mut is_appended = false;
    match to_write {
        Some(DefinitionWrite::Append) => {
            let block = format!("- {}\n  habit:: {schedule_text}", habit.name);
            is_appended = append_definition(vault, habits_page(language), &block);
        }
        Some(DefinitionWrite::InLine(change)) => {
            let written = vault.write_text_if_unchanged(
                &change.path,
                &change.after,
                &change.before,
                ChangeSource::User,
            );
            if written == WriteOutcome::Written {
                let id = habit.id.clone();
                // Should this fail, the habit follows no note and keeps what it has.
                let _ = with_newest(|| {
                    let store = load_habits_file(fs, vault.root_path());
                    let mut store = store.map_err(|e| e.refusal(language))?;
                    let idx = store.habits.iter().position(|h| h.id == id);
                    if let Some(idx) = idx {
                        store.follow(idx, &defined_id, &key);
                        if is_new_page {
                            store.deleted_ids.insert(page_entry(&id));
                        }
                        save_habits_store(fs, vault.root_path(), &store, language)?;
                    }
                    Ok(())
                });
            }
        }
        None => {}
    }

    // The block written just now shows the name as any other does.
    let shown = is_appended.then(|| (key, plain_words(&store.habits[habit_idx].name)));
    projected.name = shown_names(&store, &defined, shown).swap_remove(habit_idx);
    Ok(HabitsToggleResult { habit: projected })
}

/// The name of the habit to make for `typed`: a definition no habit follows, which the view shows
/// under that name (without its tags, a link as its label), is that habit's, and it takes its whole
/// name with the days checked under it. Where two are shown so, the view shows their tags, and what
/// was typed stands for itself; so does a name that was itself deleted or renamed in the view. A page
/// that is held back beside such a definition is not shown, and has no say.
fn name_of_definition_shown_as<'a>(
    store: &HabitsStoreFile,
    defined: &'a [NoteHabit],
    typed: &'a str,
) -> &'a str {
    let key = fold_key(typed);
    let was_typed = [hidden_name(&key), format!("{FORMER_NAME_PREFIX}{key}")];
    if was_typed
        .iter()
        .any(|entry| store.deleted_ids.contains(entry))
    {
        return typed;
    }
    let is_shown = defined.iter().filter(|def| !store.is_held_back(def));
    if is_shown.clone().any(|def| def.key == key) {
        return typed;
    }
    let mut shown_so = is_shown.filter(|def| fold_key(&def.shown_name) == key);
    match (shown_so.next(), shown_so.next()) {
        (Some(def), None) if store.follower(&def.habit.id, &def.key).is_none() => &def.habit.name,
        _ => typed,
    }
}

/// The page new habits are defined on.
fn habits_page(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "Nawyki.md",
        UiLanguage::En | UiLanguage::De => "Habits.md",
    }
}

/// How the definition of a new habit comes into the notes.
enum DefinitionWrite {
    /// As the last block of the page new habits are defined on.
    Append,
    /// By changing the one that stands there.
    InLine(DefinitionChange),
}

/// A change of a note that brings a habit's definition in line with the habit.
struct DefinitionChange {
    path: String,
    before: String,
    after: String,
}

/// The change with which `def` says what `habit` shows, its schedule written as `schedule`: none
/// when it says so already. `None`: it cannot be made (the note is not UTF-8, the text is no
/// definition to the parser, has a comment or is gone by now, or would be read as something else).
fn definition_in_line(
    vault: &mut Vault,
    def: &NoteHabit,
    habit: &StoredHabit,
    schedule: &str,
) -> Option<DefinitionChange> {
    let before = read_utf8_for_edit(vault, &def.path).ok()??;
    let dialect = dialect_config(vault.config());
    let find = |text: &str| {
        let defs = scan_markdown_habit_defs(&def.path, text, &def.page_title, &dialect);
        defs.into_iter()
            .find(|found| found.key == def.key && found.is_proper && found.is_page == def.is_page)
    };
    let note_of = |text: &str| parse_note(&def.path, text, &dialect, &TimeZone::UTC);
    // What a page is as a habit, its two blocks of properties taken together.
    let of_page = |text: &str| page_habit(&note_of(text)).map(|page| page.to_habit());
    let is_page = def.is_page && def.is_proper;
    // A page's leading line that the frontmatter overrules is not the one to change.
    let changeable =
        |text: &str| find(text).filter(|found| !is_page || makes_the_page(found, &note_of(text)));
    let after = if is_page && shows_same(&of_page(&before)?, habit) {
        before.clone()
    } else if let Some(standing) = changeable(&before) {
        if standing.has_comment {
            return None;
        }
        if shows_same(&standing.to_habit(), habit) && !is_page {
            before.clone()
        } else {
            let after = update_habit_definition_in_text(&before, &standing, schedule)?;
            let read_back = find(&after)?;
            if read_back.block_id != standing.block_id || !shows_same(&read_back.to_habit(), habit)
            {
                return None;
            }
            after
        }
    } else if is_page {
        update_habit_in_frontmatter(&before, schedule)?
    } else {
        return None;
    };
    // The other block of properties has a say in what the page is: a `start:` there, say.
    if is_page && !shows_same(&of_page(&after)?, habit) {
        return None;
    }
    Some(DefinitionChange {
        path: def.path.clone(),
        before,
        after,
    })
}

/// `content` with `schedule` in place of the value of `habit` (else `nawyk`) in its frontmatter,
/// no other byte changed: the value stands on the key's line, plain or in quotes, which stay.
/// `None`: it is written otherwise (a list, over several lines, twice, with a comment or an anchor).
fn update_habit_in_frontmatter(content: &str, schedule: &str) -> Option<String> {
    let block = find_frontmatter(content)?;
    let lines = split_lines(content);
    let inner = lines.get(1..block.end_line)?;
    let of_key = |name: &str| -> Vec<usize> {
        let found = inner.iter().enumerate().filter(|(_, line)| {
            !line.text.starts_with([' ', '\t', '#'])
                && split_yaml_key_line(line.text)
                    .is_some_and(|key| key.key.eq_ignore_ascii_case(name))
        });
        found.map(|(at, _)| at + 1).collect()
    };
    let mut found = of_key("habit");
    if found.is_empty() {
        found = of_key("nawyk");
    }
    let [at] = found[..] else {
        return None;
    };
    let line = lines[at].text;
    let key = split_yaml_key_line(line)?;
    if yaml_comment_start(line, key.rest) < line.len() {
        return None;
    }
    let end = line.trim_end().len();
    // An anchor, an alias or a tag before the value (`&a pn`, `*a`, `!!str pn`) is none of it, and
    // another line may need it.
    let value = line
        .get(key.rest..end)
        .filter(|value| !value.is_empty() && !value.starts_with(['&', '*', '!']))?;
    let quote = ['"', '\'']
        .into_iter()
        .find(|&q| value.len() > 1 && value.starts_with(q) && value.ends_with(q))
        .map_or("", |q| if q == '"' { "\"" } else { "'" });
    let changed = format!(
        "{}{quote}{schedule}{quote}{}",
        &line[..key.rest],
        &line[end..]
    );
    let mut after = lines.clone();
    after[at].text = &changed;
    let after = join_lines(&after);

    // Read back: the value was all of the key's, and the new one is the schedule. Every other
    // property stays as it was.
    let text_of = |content: &str| {
        let properties = parse_frontmatter(content).data;
        let mut rest = properties.clone();
        let value = rest.remove(key.key.as_str()).map(|v| v.to_qstring());
        (value, rest)
    };
    let (old, rest_before) = text_of(content);
    let (new, rest_after) = text_of(&after);
    let inner = &value[quote.len()..value.len() - quote.len()];
    (old.as_deref() == Some(inner) && new.as_deref() == Some(schedule) && rest_before == rest_after)
        .then_some(after)
}

/// Puts `block` at the end of the note `path`, once more when another program changed the note
/// between the reading and the writing.
fn append_definition(vault: &mut Vault, path: &str, block: &str) -> bool {
    for _ in 0..2 {
        let Ok(existing) = read_utf8_for_edit(vault, path) else {
            return false;
        };
        let before = existing.unwrap_or_default();
        let after = append_block(&before, block);
        let outcome = vault.write_text_if_unchanged(path, &after, &before, ChangeSource::User);
        if outcome != WriteOutcome::Changed {
            return outcome == WriteOutcome::Written;
        }
    }
    false
}

/// Update an existing habit's name, schedule, or numeric goal in `.brulion/habits.json`.
pub fn update_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsUpdateParams,
    today: Date,
    language: UiLanguage,
) -> Result<HabitsToggleResult, RpcError> {
    clear_pending_toggle();
    if let Some(sk) = params.schedule_kind {
        match sk {
            HabitScheduleKind::Daily
            | HabitScheduleKind::TimesPerWeek
            | HabitScheduleKind::Weekdays => {}
            HabitScheduleKind::Invalid => {
                return Err(RpcError::invalid_params("Habit schedule is not understood"));
            }
            HabitScheduleKind::EveryNDays
            | HabitScheduleKind::MonthDay
            | HabitScheduleKind::TimesPerPeriod => {
                return Err(RpcError::invalid_params(
                    "Unsupported habit schedule kind for update",
                ));
            }
        }
    }
    let validated_name = if let Some(raw_name) = params.name.as_deref().map(str::trim) {
        if raw_name.is_empty() {
            return Err(RpcError::invalid_params("Habit name cannot be empty"));
        }
        Some(raw_name.to_string())
    } else {
        None
    };

    let week_start = sanitize_week_start(i64::from(vault.config().week_starts_on));
    let merged = load_merged_habits(fs, vault, index).map_err(|e| e.refusal(language))?;
    let MergedHabits {
        mut store,
        defined,
        passed_over,
    } = merged;
    let habit_idx = store
        .habits
        .iter()
        .position(|h| h.id == params.habit_id)
        .ok_or_else(|| RpcError::not_found(format!("Habit not found: {}", params.habit_id)))?;
    let habit = &mut store.habits[habit_idx];

    let is_extended_schedule = matches!(
        habit.schedule_kind,
        HabitScheduleKind::EveryNDays
            | HabitScheduleKind::MonthDay
            | HabitScheduleKind::TimesPerPeriod
            | HabitScheduleKind::Invalid
    ) || (habit.schedule_kind == HabitScheduleKind::Weekdays
        && habit.schedule_interval.unwrap_or(1) > 1);
    if params.schedule_kind.is_none()
        && is_extended_schedule
        && (params.weekdays.is_some() || params.target_per_week.is_some())
    {
        return Err(RpcError::invalid_params(
            "Specify a basic scheduleKind when replacing an extended habit schedule",
        ));
    }

    // The form sends the name it shows: that is no other one.
    let shown = shown_names(&store, &defined, None).swap_remove(habit_idx);
    let habit = &mut store.habits[habit_idx];
    if let Some(name) = validated_name.filter(|name| *name != habit.name && *name != shown) {
        let former = habit.name.clone();
        let followers = store.followers(&defined);
        store.give_name(habit_idx, name);
        store.hold_pages_back(&defined, &former);
        store.keep_followers(&defined, &followers);
        store.remember_former_name(habit_idx, &former);
    }
    let habit = &mut store.habits[habit_idx];

    let has_schedule_change = params.schedule_kind.is_some()
        || params.weekdays.is_some()
        || params.target_per_week.is_some();
    if has_schedule_change {
        let before_schedule = (
            habit.schedule_kind,
            habit.target_per_week,
            habit.weekdays.clone(),
            habit.schedule_interval,
            habit.month_day,
            habit.schedule_period,
            habit.schedule_times,
            habit.schedule_raw.clone(),
        );
        if let Some(sk) = params.schedule_kind {
            habit.schedule_kind = sk;
            if matches!(
                sk,
                HabitScheduleKind::Daily
                    | HabitScheduleKind::TimesPerWeek
                    | HabitScheduleKind::Weekdays
            ) {
                habit.schedule_interval = None;
                habit.month_day = None;
                habit.schedule_period = None;
                habit.schedule_times = None;
                habit.schedule_raw = None;
            }
        }
        if let Some(wd) = &params.weekdays {
            habit.weekdays = normalize_weekdays(wd);
        }
        match habit.schedule_kind {
            HabitScheduleKind::Daily => {
                habit.target_per_week = 7;
                habit.weekdays.clear();
            }
            HabitScheduleKind::TimesPerWeek => {
                if let Some(tpw) = params.target_per_week {
                    habit.target_per_week = tpw.clamp(1, 7);
                }
                habit.weekdays.clear();
            }
            HabitScheduleKind::Weekdays => {
                if habit.weekdays.is_empty() {
                    habit.weekdays = vec![1, 3, 5];
                }
                habit.target_per_week = if habit.schedule_interval.unwrap_or(1) > 1 {
                    0
                } else {
                    u32::try_from(habit.weekdays.len()).unwrap_or(3).clamp(1, 7)
                };
            }
            HabitScheduleKind::EveryNDays
            | HabitScheduleKind::MonthDay
            | HabitScheduleKind::TimesPerPeriod
            | HabitScheduleKind::Invalid => {}
        }
        let after_schedule = (
            habit.schedule_kind,
            habit.target_per_week,
            habit.weekdays.clone(),
            habit.schedule_interval,
            habit.month_day,
            habit.schedule_period,
            habit.schedule_times,
            habit.schedule_raw.clone(),
        );
        if after_schedule != before_schedule {
            // The one the definition it follows writes, chosen again, is no other one: an edit of
            // the note is followed from here on. A page the older view did not read counts when
            // the habit says what it says by now.
            let taken = passed_over.iter().find(|page| {
                store.follower(&page.habit.id, &page.key) == Some(habit_idx)
                    && shows_same(&page.habit, &store.habits[habit_idx])
            });
            if let Some(page) = taken {
                store.note_page(habit_idx, page);
            }
            let followed = taken.or_else(|| {
                defined
                    .iter()
                    .find(|def| store.follower(&def.habit.id, &def.key) == Some(habit_idx))
            });
            let is_its_own =
                followed.is_some_and(|def| same_schedule(&def.habit, &store.habits[habit_idx]));
            let habit = &mut store.habits[habit_idx];
            habit.schedule_edited = !is_its_own;
            remember_schedule(&mut store.deleted_ids, habit);
        }
    }
    let habit = &mut store.habits[habit_idx];

    if let Some(kind) = params.kind {
        habit.kind = kind;
    }
    if habit.kind == HabitKind::Boolean {
        habit.target_value = None;
        habit.unit = None;
    } else {
        if let Some(tv) = params.target_value
            && tv.is_finite()
            && tv > 0.0
        {
            habit.target_value = Some(tv);
        }
        if habit.target_value.is_none() {
            habit.target_value = Some(1.0);
        }
        if let Some(u) = &params.unit {
            let trimmed = u.trim();
            habit.unit = (!trimmed.is_empty()).then(|| trimmed.to_string());
        }
    }

    apply_journal_checks(&mut store, vault, index);
    let mut projected =
        project_habit_entry_checked(&store.habits[habit_idx], today, language, week_start)?;
    projected.name = shown_names(&store, &defined, None).swap_remove(habit_idx);
    save_habits_store(fs, vault.root_path(), &store, language)?;
    Ok(HabitsToggleResult { habit: projected })
}

/// A page's habit, read before the page is renamed ([`habit_of_page`]).
pub(crate) struct HabitOfPage {
    /// The habits as they were then, with the days checked in the notes.
    store: HabitsStoreFile,
    idx: usize,
    /// The page's name as names are compared.
    key: String,
}

/// The habit of `.brulion/habits.json` that follows the page `path`, before that page is renamed.
/// `None` also when the file has no such habit yet: the page then is one under its new name.
pub(crate) fn habit_of_page(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    path: &str,
) -> Option<HabitOfPage> {
    index.note(path).and_then(page_habit)?;
    let stored = load_habits_file(fs, vault.root_path()).ok()?;
    let in_file = stored.habits.len();
    let MergedHabits { store, defined, .. } = merged_with_notes(stored, vault, index, None);
    let def = defined.iter().find(|def| def.is_page && def.path == path)?;
    let idx = store.follower(&def.habit.id, &def.key)?;
    let key = def.key.clone();
    (idx < in_file).then_some(HabitOfPage { store, idx, key })
}

/// After its page was renamed to `title`: the habit goes on following it, is called so as well and
/// keeps its days. One that was renamed in the view keeps the name typed there. Nothing is changed
/// where another habit has the page's new name.
pub(crate) fn rename_habit_of_page(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    habit: HabitOfPage,
    title: &str,
    language: UiLanguage,
) -> Result<(), RpcError> {
    let HabitOfPage {
        mut store,
        idx,
        key: old_key,
    } = habit;
    let title = title.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    let key = fold_key(&title);
    let mut others = store.habits.iter().enumerate();
    if key.is_empty() || others.any(|(at, h)| at != idx && fold_key(&h.name) == key) {
        return Ok(());
    }
    let former = store.habits[idx].name.clone();
    // A habit renamed in the view keeps the name typed there, but the page's checks, which may be
    // its as well ("Bieg #rano" of the page "Bieg"), have another one now: its days stay with it.
    let is_named_like_the_page = fold_key(&former) == old_key;
    let name = if is_named_like_the_page {
        title
    } else {
        former.clone()
    };
    store.give_name(idx, name);
    if is_named_like_the_page {
        store.remember_former_name(idx, &former);
    }
    if key != old_key {
        // A page that gets the old name later defines another habit.
        let old = habit_id(&old_key);
        if store.habits[idx].id == old {
            let id = store.free_id(&key);
            store.give_id(idx, id);
        }
        let followed = follows_entry(&store.habits[idx].id, &old);
        store.deleted_ids.remove(&followed);
        store.follow(idx, &habit_id(&key), &key);
    }
    // The checks that were links to the page have its new name by now: they are the habit's, and
    // their days are copies again, not the file's own.
    apply_journal_checks(&mut store, vault, index);
    save_habits_store(fs, vault.root_path(), &store, language).map(|_| ())
}

/// Delete a habit by id from `.brulion/habits.json`.
pub fn delete_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsDeleteParams,
    language: UiLanguage,
) -> Result<HabitsDeleteResult, RpcError> {
    clear_pending_toggle();
    let merged = load_merged_habits(fs, vault, index).map_err(|e| e.refusal(language))?;
    let MergedHabits {
        mut store,
        defined,
        passed_over,
    } = merged;
    let followers = store.followers(&defined);
    let beside_pages = store.followers(&passed_over);
    let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut store.habits)
        .into_iter()
        .partition(|h| h.id == params.habit_id);
    store.habits = kept;
    let deleted = !gone.is_empty();
    if deleted {
        // The definitions it followed bring no habit back.
        for (def, follower) in defined.iter().zip(&followers) {
            let is_gone = store.habits.iter().all(|h| h.id != def.habit.id);
            if is_gone && follower.as_ref() == Some(&params.habit_id) {
                store.deleted_ids.insert(def.habit.id.clone());
            }
        }
        store.deleted_ids.insert(params.habit_id.clone());
        let memories = [
            schedule_memory_prefix(&params.habit_id),
            follows_entry(&params.habit_id, ""),
            page_entry(&params.habit_id),
        ];
        store
            .deleted_ids
            .retain(|entry| !memories.iter().any(|memory| entry.starts_with(memory)));
        for key in gone.iter().map(|h| fold_key(&h.name)) {
            if key.is_empty() || store.habits.iter().any(|h| fold_key(&h.name) == key) {
                continue;
            }
            // A renamed habit may follow the definition of this name: it goes on doing so.
            let def = defined.iter().find(|def| def.key == key);
            if def.is_some_and(|def| store.follower(&def.habit.id, &key).is_some()) {
                let former = format!("{FORMER_NAME_PREFIX}{key}");
                store.deleted_ids.insert(former);
            } else {
                store.hide_definitions(&key);
            }
        }
        // It followed another definition of the name than this page: added again, it does so again.
        for (page, follower) in passed_over.iter().zip(&beside_pages) {
            if follower.as_ref() == Some(&params.habit_id) {
                store.hold_back(&page.key);
            }
        }
        for habit in &gone {
            store.hold_pages_back(&defined, &habit.name);
        }
        store.keep_followers(&defined, &followers);
        save_habits_store(fs, vault.root_path(), &store, language)?;
    }
    Ok(HabitsDeleteResult {
        deleted,
        habit_id: params.habit_id.clone(),
    })
}

/// Remembered toggle decision across a single `with_newest` retry so a concurrent sync bringing
/// the same tick in between does not make `habits.toggle` flip the day back.
struct PendingToggle {
    fs: Weak<dyn VaultFs>,
    vault_root: String,
    habit_id: String,
    target_iso: String,
    now_local: DateTime,
    state: HabitLogState,
}

thread_local! {
    static PENDING_TOGGLE: RefCell<Option<PendingToggle>> = const { RefCell::new(None) };
}

fn clear_pending_toggle() {
    PENDING_TOGGLE.with(|slot| {
        slot.borrow_mut().take();
    });
}

fn take_matching_pending_toggle(
    vault: &Vault,
    habit_id: &str,
    target_iso: &str,
    now_local: DateTime,
) -> Option<HabitLogState> {
    let pending = PENDING_TOGGLE.with(|slot| slot.borrow_mut().take())?;
    let fs_weak = Arc::downgrade(&vault.fs());
    if pending.fs.strong_count() > 0
        && Weak::ptr_eq(&pending.fs, &fs_weak)
        && pending.vault_root == vault.root_path()
        && pending.habit_id == habit_id
        && pending.target_iso == target_iso
        && pending.now_local == now_local
    {
        Some(pending.state)
    } else {
        None
    }
}

/// Log a habit check-in state (`done | skipped | clear`) or numeric `value` for any date, writing
/// the day's check into its daily note(s) per `docs/SYNTAX.md` ("Habits", "What Brulion writes").
/// Returns the updated [`HabitsToggleResult`] together with any modified daily-note `(path, text)`
/// pairs so open editor sessions can stay synchronized.
pub fn log_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &HabitsLogParams,
    now_local: DateTime,
    tz: &TimeZone,
    language: UiLanguage,
) -> Result<(HabitsToggleResult, Vec<(String, String)>), RpcError> {
    let today = now_local.date();
    let target_date = match params.date.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => parse_iso_date(raw)
            .ok_or_else(|| RpcError::invalid_params(format!("Invalid habit date: {raw}")))?,
        _ => today,
    };
    let target_iso = iso_date(target_date);

    if params.state.is_some() || params.value.is_some() {
        clear_pending_toggle();
        let merged = load_merged_habits(fs, vault, index).map_err(|e| e.refusal(language))?;
        return log_habit_with_merged(
            fs,
            vault,
            index,
            merged,
            params,
            params.state,
            target_date,
            now_local,
            tz,
            language,
        );
    }

    let pending = take_matching_pending_toggle(vault, &params.habit_id, &target_iso, now_local);
    let is_retry = pending.is_some();
    let merged = load_merged_habits(fs, vault, index).map_err(|e| e.refusal(language))?;
    let decided_state = match pending {
        Some(state) => state,
        None => {
            let habit = merged
                .store
                .habits
                .iter()
                .find(|h| h.id == params.habit_id)
                .ok_or_else(|| {
                    RpcError::not_found(format!("Habit not found: {}", params.habit_id))
                })?;
            if habit.schedule_kind == HabitScheduleKind::Invalid {
                return Err(RpcError::invalid_params("Habit schedule is not understood"));
            }
            if habit.completed_dates.contains(&target_iso) {
                HabitLogState::Clear
            } else {
                HabitLogState::Done
            }
        }
    };

    let result = log_habit_with_merged(
        fs,
        vault,
        index,
        merged,
        params,
        Some(decided_state),
        target_date,
        now_local,
        tz,
        language,
    );
    if !is_retry && matches!(&result, Err(e) if e.code == STORE_CHANGED) {
        PENDING_TOGGLE.with(|slot| {
            *slot.borrow_mut() = Some(PendingToggle {
                fs: Arc::downgrade(&vault.fs()),
                vault_root: vault.root_path().to_string(),
                habit_id: params.habit_id.clone(),
                target_iso,
                now_local,
                state: decided_state,
            });
        });
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn log_habit_with_merged(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    merged: MergedHabits,
    params: &HabitsLogParams,
    explicit_state: Option<HabitLogState>,
    target_date: Date,
    now_local: DateTime,
    tz: &TimeZone,
    language: UiLanguage,
) -> Result<(HabitsToggleResult, Vec<(String, String)>), RpcError> {
    let today = now_local.date();
    let target_iso = iso_date(target_date);
    let week_start = sanitize_week_start(i64::from(vault.config().week_starts_on));
    let MergedHabits {
        mut store, defined, ..
    } = merged;
    let habit_idx = store
        .habits
        .iter()
        .position(|h| h.id == params.habit_id)
        .ok_or_else(|| RpcError::not_found(format!("Habit not found: {}", params.habit_id)))?;
    let habit_name = store.habits[habit_idx].name.clone();
    let habit_kind = store.habits[habit_idx].kind;
    let target_value = store.habits[habit_idx].target_value;
    let schedule_kind = store.habits[habit_idx].schedule_kind;
    let was_done = store.habits[habit_idx]
        .completed_dates
        .contains(&target_iso);
    let was_recorded = store.habits[habit_idx].is_recorded(&target_iso);
    if schedule_kind == HabitScheduleKind::Invalid {
        return Err(RpcError::invalid_params("Habit schedule is not understood"));
    }

    let mut value_update: Option<Option<f64>> = None;
    let desired_state = if let Some(val) = params.value
        && val.is_finite()
    {
        if val <= 0.0 {
            value_update = Some(None);
            HabitDayState::Open
        } else {
            let rounded = (val * 100.0).round() / 100.0;
            value_update = Some(Some(rounded));
            let target = target_value.unwrap_or(1.0);
            if rounded >= target {
                HabitDayState::Done
            } else {
                HabitDayState::Open
            }
        }
    } else if let Some(state) = explicit_state {
        match state {
            HabitLogState::Done => {
                if habit_kind == HabitKind::Numeric
                    && let Some(tv) = target_value
                {
                    let existing_val = store.habits[habit_idx]
                        .values_by_date
                        .get(&target_iso)
                        .copied();
                    if existing_val.is_none_or(|v| v < tv) {
                        value_update = Some(Some(tv));
                    }
                }
                HabitDayState::Done
            }
            HabitLogState::Skipped => {
                value_update = Some(None);
                HabitDayState::Skipped
            }
            HabitLogState::Clear => {
                value_update = Some(None);
                HabitDayState::Open
            }
        }
    } else {
        // Default toggle semantics when neither value nor state is supplied.
        if !was_done {
            if habit_kind == HabitKind::Numeric
                && let Some(tv) = target_value
            {
                value_update = Some(Some(tv));
            }
            HabitDayState::Done
        } else {
            value_update = Some(None);
            HabitDayState::Open
        }
    };

    let checks = HabitChecks::new(&store);
    let wanted = WantedCheck {
        habit_idx,
        is_page: defined
            .iter()
            .any(|def| def.is_page && def.key == fold_key(&habit_name)),
        habit_name: &habit_name,
        day: target_date,
        state: desired_state,
    };
    let has_conflict_copy_for_day = conflict_copies_of_days(vault)
        .iter()
        .any(|(day, _)| *day == target_date);
    let has_former_collision = checks
        .former
        .iter()
        .any(|(k, _)| *k == habit_check_key(&habit_name));
    let defined_in_notes = defined.iter().any(|def| def.key == fold_key(&habit_name));
    let is_encrypted_day = encrypted_note_of(vault, target_date).is_some();
    let plugin = resolve_habits_plugin(fs, vault.root_path(), index, language)?;

    let planned = if plugin.is_override {
        let state_word = match desired_state {
            HabitDayState::Done => "done",
            HabitDayState::Skipped => "skipped",
            HabitDayState::Open => "open",
        };
        let mut args = VariantMap::new();
        args.insert("name".into(), vtext(&habit_name));
        args.insert("state".into(), vtext(state_word));
        args.insert("date".into(), vtext(&target_iso));
        let (resp, dry_writes) = run_habits_plugin_indexed(
            &plugin,
            vault,
            index,
            "set",
            args,
            Some(target_date),
            now_local,
            tz,
            language,
        )?;
        let error = resp
            .get("error")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if error == "bad_name" {
            None
        } else if !error.is_empty() {
            plan_habit_check(
                vault,
                &checks,
                &wanted,
                &Now::new(now_local, tz.clone()),
                language,
            )?
        } else if is_encrypted_day && dry_writes.iter().any(|w| !w.existed) {
            None
        } else {
            let edits: Vec<NoteEdit> = dry_writes
                .into_iter()
                .filter(|w| w.before != w.after || !w.existed)
                .map(|w| NoteEdit {
                    path: w.path,
                    before: w.existed.then_some(w.before),
                    after: w.after,
                })
                .collect();
            Some(PlannedCheck {
                in_note: desired_state != HabitDayState::Open || !edits.is_empty(),
                edits,
            })
        }
    } else if !is_encrypted_day
        && !has_conflict_copy_for_day
        && !has_former_collision
        && defined_in_notes
    {
        let state_word = match desired_state {
            HabitDayState::Done => "done",
            HabitDayState::Skipped => "skipped",
            HabitDayState::Open => "open",
        };
        let mut args = VariantMap::new();
        args.insert("name".into(), vtext(&habit_name));
        args.insert("state".into(), vtext(state_word));
        args.insert("date".into(), vtext(&target_iso));
        let (resp, dry_writes) = run_habits_plugin_indexed(
            &plugin,
            vault,
            index,
            "set",
            args,
            Some(target_date),
            now_local,
            tz,
            language,
        )?;
        let error = resp
            .get("error")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if error == "bad_name" {
            None
        } else if error == "habit_not_found" {
            plan_habit_check(
                vault,
                &checks,
                &wanted,
                &Now::new(now_local, tz.clone()),
                language,
            )?
        } else if !error.is_empty() {
            return Err(RpcError::internal(format!(
                "Habits plugin `set` failed: {error}"
            )));
        } else {
            let existed_check = resp
                .get("before")
                .is_some_and(|v| !v.to_qstring().is_empty());
            let dialect = dialect_config(vault.config());
            let edits: Vec<NoteEdit> = dry_writes
                .into_iter()
                .filter(|w| w.before != w.after)
                .map(|w| NoteEdit {
                    path: w.path,
                    before: w.existed.then_some(w.before),
                    after: w.after,
                })
                .collect();
            let read_back_ok = desired_state == HabitDayState::Open
                || if edits.is_empty() {
                    existed_check
                } else {
                    edits.iter().any(|edit| {
                        parse_note(&edit.path, &edit.after, &dialect, tz)
                            .blocks
                            .iter()
                            .filter_map(check_of)
                            .any(|(name, state)| {
                                state == wanted.state
                                    && checks.owner(name) == Some(wanted.habit_idx)
                                    && (!wanted.is_page
                                        || fold_key(&plain_words(name))
                                            == fold_key(wanted.habit_name))
                            })
                    })
                };
            if !read_back_ok {
                None
            } else {
                Some(PlannedCheck {
                    in_note: desired_state != HabitDayState::Open
                        || existed_check
                        || !edits.is_empty(),
                    edits,
                })
            }
        }
    } else {
        plan_habit_check(
            vault,
            &checks,
            &wanted,
            &Now::new(now_local, tz.clone()),
            language,
        )?
    };

    let in_note = planned.as_ref().is_some_and(|p| p.in_note);
    if planned
        .iter()
        .flat_map(|p| p.edits.iter())
        .any(|note| note.before.is_none())
    {
        // The day's first note has only this check: what other habits have on that day, copied from
        // a note that is not here (deleted, not synced yet), is the file's own from now on.
        store.own_day(&target_iso);
    }
    let habit = &mut store.habits[habit_idx];
    match desired_state {
        HabitDayState::Open if !in_note => {
            // Of a note that cannot be read the copy stays; else the day is the file's own.
            habit.completed_dates.remove(&target_iso);
            habit.skipped_dates.remove(&target_iso);
            habit.journal_dates.remove(&target_iso);
            if was_recorded && !habit.open_dates.contains(&target_iso) {
                habit.cleared_dates.insert(target_iso.clone());
            }
        }
        _ => habit.set_day(&target_iso, desired_state, in_note),
    }
    match value_update {
        Some(Some(v)) => {
            habit.values_by_date.insert(target_iso, v);
        }
        Some(None) => {
            habit.values_by_date.remove(&target_iso);
        }
        None => {}
    }
    let mut projected = project_habit_entry_checked(habit, today, language, week_start)?;
    projected.name = shown_names(&store, &defined, None).swap_remove(habit_idx);

    // The file first, for it can be put back without touching a note of the person: the day is set
    // in both or in neither.
    let in_file = save_habits_store(fs, vault.root_path(), &store, language)?;
    let edits = planned.map_or_else(Vec::new, |p| p.edits);
    let in_notes = write_note_edits(vault, &edits);
    sync_vault_events(vault, index);
    if let Err(error) = in_notes {
        // Failing as well, it leaves a copy no check of the note bears out: the note wins.
        if let Some(before) = &store.kept.mark {
            put_back_store(fs, vault.root_path(), HABITS_FILE, before, &in_file);
        }
        return Err(error);
    }
    let modified = edits.into_iter().map(|note| (note.path, note.after));
    Ok((HabitsToggleResult { habit: projected }, modified.collect()))
}

/// Before the daily note `path` is encrypted: its checks go into `.brulion/habits.json`, also those
/// written by hand since the last tick in the view. The index does not read an encrypted note. A
/// file that cannot take them keeps the note as it is: its ticks would be gone from the view. The
/// file is plain: a habit defined in that note alone is not put into it.
pub(crate) fn keep_habit_days_of(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    path: &str,
    language: UiLanguage,
) -> Result<(), RpcError> {
    let Some(day) = day_of_note(path, &dialect_config(vault.config())).map(iso_date) else {
        return Ok(());
    };
    let store = match load_habits_file(fs, vault.root_path()) {
        Ok(store) => store,
        Err(unread) if has_ticks(index, path) => return Err(unread.refusal(language)),
        Err(_) => return Ok(()),
    };
    // A copy whose check was taken out by hand goes now: nothing contradicts it later.
    let had = (store.has_copies(&day), store.has_open_copies(&day));
    let store = merged_with_notes(store, vault, index, Some(path)).store;
    if had.0 || store.has_copies(&day) {
        save_habits_store(fs, vault.root_path(), &store, language)?;
    } else if had.1 || store.has_open_copies(&day) {
        // An open check is no tick: without its copy only a start may move, so a file that cannot
        // take it does not keep the note from being encrypted.
        let saved = save_habits_store(fs, vault.root_path(), &store, language);
        if let Err(error) = saved
            && error.code == STORE_CHANGED
        {
            return Err(error);
        }
    }
    Ok(())
}

/// Whether the note `path` has a done or skipped check of a habit.
fn has_ticks(index: &VaultIndex, path: &str) -> bool {
    index.note(path).is_some_and(|note| {
        let mut checks = note.blocks.iter().filter_map(check_of);
        checks.any(|(_, state)| state != HabitDayState::Open)
    })
}

/// The day of a sync conflict copy of a daily note.
fn conflict_day_of_note(path: &str, dialect: &DialectConfig) -> Option<Date> {
    let original = conflict_original(path)?;
    day_of_note(&original, dialect)
}

/// If exactly one plain daily note exists in `vault` that is not yet in `index`, returns its day.
fn renamed_to_daily_note(
    vault: &mut Vault,
    index: &VaultIndex,
    dialect: &DialectConfig,
) -> Option<Date> {
    let candidates: Vec<(String, Date)> = vault
        .markdown_files()
        .into_iter()
        .filter(|file| !is_any_conflict_copy(&file.path) && index.note(&file.path).is_none())
        .filter_map(|file| Some((file.path.clone(), day_of_note(&file.path, dialect)?)))
        .collect();
    let mut readable = None;
    for (path, date) in candidates {
        if vault.read_text(&path).is_some() {
            if readable.is_some() {
                return None;
            }
            readable = Some(date);
        }
    }
    readable
}

/// Non-open habit checks from a conflict copy that has just been deleted or moved out of conflict.
fn checks_of_gone_conflict_copy(
    vault: &mut Vault,
    trash: &[brulion_vault::FileStat],
    copy_path: &str,
    dialect: &DialectConfig,
) -> Vec<(String, HabitDayState)> {
    let norm = paths::normalize(copy_path);
    let trashed = trash
        .iter()
        .filter_map(|item| {
            let info = vault.trash_info(&item.path);
            (info.original == norm).then_some((info.deleted_at_ms.unwrap_or(0), &item.path))
        })
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)))
        .map(|(_, path)| path.clone());
    let cached = take_cached_conflict_copy_checks(vault, copy_path);
    let checks = if let Some(trash_path) = trashed
        && let Some(text) = vault.read_text(&trash_path)
    {
        extract_checks_from_text(copy_path, &text, dialect)
    } else {
        cached.unwrap_or_default()
    };
    invalidate_conflict_copy_cache(vault, copy_path);
    checks
        .into_iter()
        .filter(|(_, state)| *state != HabitDayState::Open)
        .collect()
}

/// After the notes `paths` were deleted or given other names, before the index hears of it: the
/// days ticked in the daily ones are `.brulion/habits.json`'s own from now on, as a new note of
/// such a day says nothing of them. When a single plain daily note is renamed to another day, its
/// own journal-backed ticks move off the old day while leaving file-owned ticks and sibling notes
/// untouched. Deleting a conflict copy preserves ticks that only that copy carried. A file that
/// cannot take them stays as it is: the checks are in the notes still, in the trash or under their
/// other names.
pub(crate) fn own_habit_days_of(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    paths: &[String],
) {
    let dialect = dialect_config(vault.config());
    let gone: Vec<&String> = paths.iter().filter(|path| !vault.exists(path)).collect();
    let language = UiLanguage::default(); // Of a reason nobody hears.

    // A single plain daily note renamed to another day moves its own ticks off the old day.
    if gone.len() == 1
        && let Some(old_path) = gone.first().copied()
        && !is_encrypted_note_path(old_path)
        && let Some(old_date) = day_of_note(old_path, &dialect)
        && let Some(new_date) = renamed_to_daily_note(vault, index, &dialect)
    {
        if new_date == old_date {
            return;
        }
        let old_day = iso_date(old_date);
        let _ = with_newest(|| {
            let store = load_habits_file(fs, vault.root_path());
            let store = store.map_err(|e| e.refusal(language))?;
            let mentions_old = store.habits.iter().any(|h| {
                h.completed_dates.contains(&old_day)
                    || h.skipped_dates.contains(&old_day)
                    || h.open_dates.contains(&old_day)
                    || h.journal_dates.contains(&old_day)
            });
            if !mentions_old {
                return Ok(());
            }
            let mut store = merged_with_notes(store, vault, index, None).store;
            if encrypted_days(vault).contains(&old_date) {
                return Ok(());
            }
            for habit in &mut store.habits {
                if habit.journal_dates.remove(&old_day) {
                    habit.completed_dates.remove(&old_day);
                    habit.skipped_dates.remove(&old_day);
                }
                habit.open_dates.remove(&old_day);
                habit.follow_notes(&DAYS_FROM_NOTES);
            }
            // Restore checks from any sibling notes or conflict copies still standing on old_date.
            let checks = HabitChecks::new(&store);
            let mut owners: HashMap<String, Option<usize>> = HashMap::new();
            let mut found: Vec<Option<HabitDayState>> = vec![None; store.habits.len()];
            for journal in index.journals().iter() {
                if journal.date == old_date
                    && journal.path.as_ref() != old_path.as_str()
                    && let Some(note) = index.note(&journal.path)
                {
                    for (text, state) in note.blocks.iter().filter_map(check_of) {
                        let owner = *owners
                            .entry(text.to_string())
                            .or_insert_with(|| checks.owner(text));
                        if let Some(owner) = owner {
                            found[owner] = Some(found[owner].map_or(state, |prev| state.max(prev)));
                        }
                    }
                }
            }
            for (date, copy_checks) in conflict_copy_checks_of_days(vault, &dialect) {
                if date == old_date {
                    for (text, state) in copy_checks {
                        let owner = *owners
                            .entry(text.clone())
                            .or_insert_with(|| checks.owner(&text));
                        if let Some(owner) = owner {
                            found[owner] = Some(found[owner].map_or(state, |prev| state.max(prev)));
                        }
                    }
                }
            }
            for (owner, state) in found.into_iter().enumerate() {
                if let Some(state) = state {
                    let habit = &mut store.habits[owner];
                    let is_done = habit.completed_dates.contains(&old_day);
                    let is_taken = match state {
                        HabitDayState::Open => !is_done && !habit.skipped_dates.contains(&old_day),
                        HabitDayState::Skipped => !is_done,
                        HabitDayState::Done => true,
                    };
                    if is_taken {
                        habit.set_day(&old_day, state, true);
                    }
                    habit.follow_notes(&DAYS_FROM_NOTES);
                }
            }
            save_habits_store(fs, vault.root_path(), &store, language)?;
            Ok(())
        });
        return;
    }

    let mut days: Vec<(String, &String)> = Vec::new();
    let mut conflict_days: Vec<(Date, &String)> = Vec::new();
    for path in gone {
        if let Some(date) = day_of_note(path, &dialect) {
            days.push((iso_date(date), path));
        } else if let Some(date) = conflict_day_of_note(path, &dialect) {
            conflict_days.push((date, path));
        }
    }
    if days.is_empty() && conflict_days.is_empty() {
        return;
    }
    let deleted_conflict_checks: Vec<(Date, Vec<(String, HabitDayState)>)> =
        if conflict_days.is_empty() {
            Vec::new()
        } else {
            let trash = vault.trash();
            conflict_days
                .iter()
                .map(|(date, path)| {
                    (
                        *date,
                        checks_of_gone_conflict_copy(vault, &trash, path, &dialect),
                    )
                })
                .collect()
        };
    let _ = with_newest(|| {
        let store = load_habits_file(fs, vault.root_path());
        let mut store = store.map_err(|e| e.refusal(language))?;
        let had_copies = days.iter().any(|(day, _)| store.has_copies(day))
            || conflict_days
                .iter()
                .any(|(day, _)| store.has_copies(&iso_date(*day)));
        let any_regular_ticks = days.iter().any(|(_, path)| has_ticks(index, path));
        let any_conflict_ticks = deleted_conflict_checks
            .iter()
            .any(|(_, checks)| !checks.is_empty());
        // Merging reads every note: not for days without a tick.
        if !had_copies && !any_regular_ticks && !any_conflict_ticks {
            return Ok(());
        }
        // The index has no encrypted note: what was ticked in it is in the file alone.
        for (day, _) in days.iter().filter(|(_, path)| is_encrypted_note_path(path)) {
            store.own_day(day);
        }
        let mut store = merged_with_notes(store, vault, index, None).store;
        let owned = days.iter().filter(|(day, _)| store.own_day(day)).count();
        let mut conflict_owned = false;
        if any_conflict_ticks {
            let checks = HabitChecks::new(&store);
            for (date, checks_in_copy) in &deleted_conflict_checks {
                if checks_in_copy.is_empty() {
                    continue;
                }
                let mut best_by_owner: HashMap<usize, HabitDayState> = HashMap::new();
                for (text, state) in checks_in_copy {
                    if let Some(owner) = checks.owner(text) {
                        best_by_owner
                            .entry(owner)
                            .and_modify(|prev| *prev = (*prev).max(*state))
                            .or_insert(*state);
                    }
                }
                let day = iso_date(*date);
                for (owner, state) in best_by_owner {
                    let habit = &mut store.habits[owner];
                    let current = if habit.completed_dates.contains(&day) {
                        HabitDayState::Done
                    } else if habit.skipped_dates.contains(&day) {
                        HabitDayState::Skipped
                    } else {
                        HabitDayState::Open
                    };
                    if state > current {
                        habit.set_day(&day, state, false);
                        habit.follow_notes(&DAYS_FROM_NOTES);
                        conflict_owned = true;
                    }
                }
            }
        }
        // A copy whose check was taken out by hand goes, or it would count again without the note.
        if had_copies || owned > 0 || conflict_owned {
            save_habits_store(fs, vault.root_path(), &store, language)?;
        }
        Ok(())
    });
}

/// Toggle one habit completion for `params.date` (or `today` when omitted) and write the check
/// into that day's daily note(s) and `.brulion/habits.json` over `VaultFs`.
pub fn toggle_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &HabitsToggleParams,
    now_local: DateTime,
    tz: &TimeZone,
    language: UiLanguage,
) -> Result<(HabitsToggleResult, Vec<(String, String)>), RpcError> {
    log_habit(
        fs,
        vault,
        index,
        &HabitsLogParams {
            habit_id: params.habit_id.clone(),
            date: params.date.clone(),
            state: None,
            value: None,
        },
        now_local,
        tz,
        language,
    )
}

fn format_habit_schedule_md(habit: &StoredHabit, language: UiLanguage) -> String {
    if habit.schedule_kind == HabitScheduleKind::Invalid {
        return habit.schedule_raw.clone().unwrap_or_default();
    }
    if let Ok(plugin) = resolve_builtin_habits_plugin() {
        let mut item = VariantMap::new();
        item.insert("id".into(), vtext(&habit.id));
        item.insert("scheduleSpec".into(), schedule_spec_variant(habit));
        let mut args = VariantMap::new();
        args.insert("date".into(), vtext("2026-01-01"));
        args.insert("lang".into(), vtext(lang_code(language)));
        args.insert("habits".into(), Variant::List(vec![Variant::Map(item)]));
        if let Ok(resp) = run_habits_plugin_stateless(
            &plugin,
            "stats",
            args,
            jiff::civil::date(2026, 1, 1),
            language,
            Weekday::Monday,
        ) && let Some(first) = resp
            .get("habits")
            .and_then(|v| v.to_list().into_iter().next())
        {
            let label = first.get("scheduleLabel").to_qstring();
            if !label.is_empty() {
                return label;
            }
        }
    }
    habit.schedule_raw.clone().unwrap_or_default()
}

/// The habits of `.brulion/habits.json`; an empty store only when there is no such file.
fn load_habits_file(fs: &dyn VaultFs, vault_root: &str) -> Result<HabitsStoreFile, UnreadStore> {
    let read = read_store(fs, vault_root, HABITS_FILE)?;
    let mut store = HabitsStoreFile::default();
    store.kept.mark = Some(read.mark);
    let Some(json) = read.json else {
        return Ok(store);
    };
    let (file, unread): (HabitsFileJson<serde_json::Value>, _) =
        understand_store(HABITS_FILE, &json, &["habits"])?;
    store.kept.file = unread;
    store.habits = store.kept.read_list(file.habits, &["id", "name"]);
    for id in file.deleted_ids {
        if let serde_json::Value::String(id) = id {
            store.deleted_ids.insert(id);
        } else {
            store.unread_ids.push(id);
        }
    }
    Ok(store)
}

/// Writes the habits and gives what the file holds now ([`write_store`]).
fn save_habits_store(
    fs: &dyn VaultFs,
    vault_root: &str,
    store: &HabitsStoreFile,
    language: UiLanguage,
) -> Result<Vec<u8>, RpcError> {
    // Keep `.brulion/habits.json` readable by Brulion 0.53.0, whose `HabitScheduleKind` knows
    // only `daily`, `timesPerWeek`, and `weekdays`. Newer kinds come from the note on every load,
    // so writing `daily` here preserves history on older synced devices without losing anything.
    let mut compat = store.clone();
    for h in &mut compat.habits {
        if !matches!(
            h.schedule_kind,
            HabitScheduleKind::Daily
                | HabitScheduleKind::TimesPerWeek
                | HabitScheduleKind::Weekdays
        ) {
            h.schedule_kind = HabitScheduleKind::Daily;
            h.target_per_week = default_target_per_week();
            h.weekdays.clear();
        }
    }
    let file = HabitsFileJson {
        habits: compat.kept.write_list(&compat.habits),
        deleted_ids: compat
            .deleted_ids
            .iter()
            .map(|id| serde_json::Value::from(id.as_str()))
            .chain(compat.unread_ids.iter().cloned())
            .collect(),
    };
    write_store(
        fs,
        vault_root,
        HABITS_FILE,
        compat.kept.mark.as_ref(),
        &written(&file, &compat.kept.file),
        language,
    )
}

/// What a day is for a habit, the weakest first: of several checks of one day the strongest counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum HabitDayState {
    Open,
    Skipped,
    Done,
}

/// The state of a day a block of its daily note tells, when it is a habit's check: a task tagged
/// `#nawyk` / `#habit` that does not define a habit itself (docs/SYNTAX.md "Habits").
fn check_of(block: &Block) -> Option<(&str, HabitDayState)> {
    let task = block.task.as_ref()?;
    let defines = |property: &str| block.properties.contains_key(property);
    if !block.tags.iter().any(|tag| is_check_tag(tag)) || defines("habit") || defines("nawyk") {
        return None;
    }
    let state = match task.status {
        TaskStatus::Done => HabitDayState::Done,
        TaskStatus::Cancelled => HabitDayState::Skipped,
        _ => HabitDayState::Open,
    };
    Some((&task.text, state))
}

fn is_check_tag(tag: &str) -> bool {
    tag.eq_ignore_ascii_case("nawyk") || tag.eq_ignore_ascii_case("habit")
}

/// What a check and a habit are compared by: the name without its tags, links as their labels.
fn habit_check_key(name: &str) -> String {
    fold_key(&plain_words(name))
}

/// The tags of a habit's name, or of a check beside the one that makes it a check.
fn tags_of_name(name: &str) -> BTreeSet<String> {
    find_tags(name)
        .iter()
        .filter(|tag| !is_check_tag(&tag.name))
        .map(|tag| fold_key(&tag.name))
        .collect()
}

/// Whose check a task of a daily note is. By docs/SYNTAX.md a tag is no part of a name, yet the
/// form lets "Leki #rano" and "Leki #wieczór" be two habits: such a check is that of the habit with
/// its very tags, else of the first one, unless it has the name and tags of a habit that was deleted
/// or renamed. A habit no check is of (the second one of one name, one named by a tag alone) has its
/// days in `.brulion/habits.json`.
struct HabitChecks {
    by_name: HashMap<String, Vec<(usize, BTreeSet<String>)>>,
    /// The names of deleted and renamed habits, as `by_name` has them.
    former: HashSet<(String, BTreeSet<String>)>,
}

/// What an entry of [`HabitsStoreFile::deleted_ids`] with a renamed habit's former name begins with.
const FORMER_NAME_PREFIX: &str = "renamed:";

impl HabitChecks {
    fn new(store: &HabitsStoreFile) -> Self {
        let former = store.deleted_ids.iter().filter_map(|entry| {
            let deleted = entry.strip_prefix("name:");
            let name = deleted.or_else(|| entry.strip_prefix(FORMER_NAME_PREFIX))?;
            Some((habit_check_key(name), tags_of_name(name)))
        });
        let former = former.collect();
        let mut by_name: HashMap<_, Vec<_>> = HashMap::new();
        for (idx, habit) in store.habits.iter().enumerate() {
            let key = habit_check_key(&habit.name);
            if !key.is_empty() {
                let of_one_name = by_name.entry(key).or_default();
                of_one_name.push((idx, tags_of_name(&habit.name)));
            }
        }
        HabitChecks { by_name, former }
    }

    fn owner(&self, check_text: &str) -> Option<usize> {
        let name = (habit_check_key(check_text), tags_of_name(check_text));
        let habits = self.by_name.get(&name.0)?;
        let of_its_tags = habits.iter().find(|(_, own)| *own == name.1);
        let of_its_name = habits.first().filter(|_| !self.former.contains(&name));
        of_its_tags.or(of_its_name).map(|(idx, _)| *idx)
    }
}

impl HabitsStoreFile {
    /// Whether a habit has a copy of a done or skipped check of `day`.
    fn has_copies(&self, day: &str) -> bool {
        self.habits.iter().any(|h| h.journal_dates.contains(day))
    }

    /// Whether a habit has a copy of an open check of `day`.
    fn has_open_copies(&self, day: &str) -> bool {
        self.habits.iter().any(|h| h.open_dates.contains(day))
    }

    /// The copies of done and skipped checks of `day` are days of the file's own from now on;
    /// `false`: it has none. An open check goes with its note.
    fn own_day(&mut self, day: &str) -> bool {
        let mut had_copies = false;
        for habit in &mut self.habits {
            had_copies |= habit.journal_dates.remove(day);
            habit.open_dates.remove(day);
            habit.follow_notes(&DAYS_FROM_NOTES);
        }
        had_copies
    }

    /// Before a habit gets `name`, and with it the checks that have its very tags: the habit of the
    /// same name but for a tag they were of keeps those days as the file's own. Open checks are no
    /// days of its own: they go with the check.
    fn keep_days_of_name(&mut self, name: &str) {
        let key = habit_check_key(name);
        for habit in &mut self.habits {
            if habit_check_key(&habit.name) == key {
                habit.journal_dates.clear();
                habit.forget_unread(JOURNAL_DATES);
            }
        }
    }

    /// An id for a new habit of the name `key`: a deleted habit's, or that of an entry that could
    /// not be read, is not free.
    fn free_id(&self, key: &str) -> String {
        let taken = |id: &str| {
            self.habits.iter().any(|h| h.id == id)
                || self.deleted_ids.contains(id)
                || self.kept.entries.iter().any(|raw| raw["id"] == *id)
        };
        let mut id = habit_id(key);
        let mut number = 1;
        while taken(&id) {
            number += 1;
            id = habit_id(&format!("{key}#{number}"));
        }
        id
    }

    /// The habit at `idx` is called `name` from now on. The checks in the notes keep the old name:
    /// its days become the file's own, and none of another habit that is called the same but for a
    /// tag. So does its start.
    fn give_name(&mut self, idx: usize, name: String) {
        self.keep_days_of_name(&name);
        let habit = &mut self.habits[idx];
        habit.name = name;
        habit.journal_dates.clear();
        habit.forget_unread(JOURNAL_DATES);
        let ticked = [&habit.completed_dates, &habit.skipped_dates];
        let ticked = ticked.iter().filter_map(|days| days.first()).min().cloned();
        if let Some(first) = habit.open_dates.first().cloned()
            && ticked.is_none_or(|day| first < day)
        {
            habit.cleared_dates.insert(first);
        }
    }

    /// After [`Self::give_name`]: the checks of the name `former` are no other habit's.
    fn remember_former_name(&mut self, idx: usize, former: &str) {
        if HabitChecks::new(self).owner(former) != Some(idx) {
            let former = format!("{FORMER_NAME_PREFIX}{}", fold_key(former));
            self.deleted_ids.insert(former);
        }
    }

    /// The habit at `idx` has the id `id` from now on, also in what is kept of it beside the
    /// tombstones.
    fn give_id(&mut self, idx: usize, id: String) {
        let old = std::mem::replace(&mut self.habits[idx].id, id.clone());
        let page = page_entry(&old);
        let prefixes = [
            (schedule_memory_prefix(&old), schedule_memory_prefix(&id)),
            (follows_entry(&old, ""), follows_entry(&id, "")),
        ];
        let entries = std::mem::take(&mut self.deleted_ids).into_iter();
        let entries = entries.map(|entry| {
            if entry == page {
                return page_entry(&id);
            }
            let mut of_old = prefixes.iter().filter_map(|(old, new)| {
                let rest = entry.strip_prefix(old.as_str())?;
                Some(format!("{new}{rest}"))
            });
            of_old.next().unwrap_or(entry)
        });
        self.deleted_ids = entries.collect();
    }

    /// The habit that takes its schedule and start from the notes' definition of the name `key`,
    /// whose habit has the id `definition`: the one that was given it ([`Self::follow`]), else the
    /// first one with that id, also under another name, or with that name. No habit does while the
    /// name is hidden or its page is held back, nor by itself when that id is a deleted habit's.
    fn follower(&self, definition: &str, key: &str) -> Option<usize> {
        let set_aside = [hidden_name(key), held_back_page(key)];
        if set_aside.iter().any(|e| self.deleted_ids.contains(e)) {
            return None;
        }
        let mut habits = self.habits.iter();
        let given = habits.position(|h| {
            let entry = follows_entry(&h.id, definition);
            self.deleted_ids.contains(&entry)
        });
        given.or_else(|| {
            let mut habits = self.habits.iter();
            habits
                .position(|h| h.id == definition || fold_key(&h.name) == key)
                .filter(|_| !self.deleted_ids.contains(definition))
        })
    }

    /// The id of the follower of each of `defined`.
    fn followers(&self, defined: &[NoteHabit]) -> Vec<Option<String>> {
        let follower = |def: &NoteHabit| self.follower(&def.habit.id, &def.key);
        defined
            .iter()
            .map(|def| follower(def).map(|idx| self.habits[idx].id.clone()))
            .collect()
    }

    /// The habit at `idx`, and no other, follows the notes' definition of the name `key` from now
    /// on, also when that is the one of a deleted habit.
    fn follow(&mut self, idx: usize, definition: &str, key: &str) {
        self.deleted_ids.remove(&hidden_name(key));
        self.deleted_ids.remove(&held_back_page(key));
        let given = format!(":{definition}");
        self.deleted_ids
            .retain(|entry| !(entry.starts_with(FOLLOWS_PREFIX) && entry.ends_with(&given)));
        if self.follower(definition, key) != Some(idx) {
            let entry = follows_entry(&self.habits[idx].id, definition);
            self.deleted_ids.insert(entry);
        }
    }

    /// The habit at `idx` follows `def`: of a page the older view did not read, that is kept.
    fn note_page(&mut self, idx: usize, def: &NoteHabit) {
        if def.new_to_view {
            let entry = page_entry(&self.habits[idx].id);
            self.deleted_ids.insert(entry);
        }
    }

    /// No habit follows the notes' definitions of the name `key`, and they bring none.
    fn hide_definitions(&mut self, key: &str) {
        self.deleted_ids.insert(hidden_name(key));
    }

    /// Whether `def`, read with these habits, is a page that brings no habit because another one is
    /// called so but for a tag or a link, or was when it was deleted or renamed. The view has never
    /// shown it. (A page that is neither followed nor hidden is one [`merged_with_notes`] held back.)
    fn is_held_back(&self, def: &NoteHabit) -> bool {
        def.new_to_view
            && (self.deleted_ids.contains(&held_back_page(&def.key))
                || (self.follower(&def.habit.id, &def.key).is_none() && self.was_never_shown(def)))
    }

    /// Whether `def` is a page older versions did not read, whose habit was not deleted either.
    fn was_never_shown(&self, def: &NoteHabit) -> bool {
        def.new_to_view
            && !self.deleted_ids.contains(&def.habit.id)
            && !self.deleted_ids.contains(&hidden_name(&def.key))
    }

    /// The page of the name `key` stays held back whatever other habits there are.
    fn hold_back(&mut self, key: &str) {
        self.deleted_ids.insert(held_back_page(key));
    }

    /// The names of the pages older versions did not read that a habit would follow for its name
    /// alone, although it follows another definition of `defined`: it was renamed to that name.
    fn pages_named_like_a_follower(&self, defined: &[NoteHabit]) -> Vec<String> {
        let of = |def: &NoteHabit| self.follower(&def.habit.id, &def.key);
        let by_name_alone = defined.iter().filter(|def| {
            def.new_to_view
                && def.before.is_none()
                && of(def).is_some_and(|idx| {
                    let id = &self.habits[idx].id;
                    let mut others = defined.iter().filter(|other| other.key != def.key);
                    *id != def.habit.id
                        && !self.deleted_ids.contains(&follows_entry(id, &def.habit.id))
                        && others.any(|other| of(other) == Some(idx))
                })
        });
        by_name_alone.map(|def| def.key.clone()).collect()
    }

    /// After the habit `former` was renamed or deleted: a page that was held back beside it takes
    /// no place of it.
    fn hold_pages_back(&mut self, defined: &[NoteHabit], former: &str) {
        let name = habit_check_key(former);
        if self.has_check_name(&name) {
            return;
        }
        for def in defined {
            if habit_check_key(&def.key) == name && self.is_held_back(def) {
                self.hold_back(&def.key);
            }
        }
    }

    /// Whether a habit is called `name`, as checks have it.
    fn has_check_name(&self, name: &str) -> bool {
        let mut habits = self.habits.iter();
        habits.any(|h| habit_check_key(&h.name) == name)
    }

    /// After a habit was renamed or deleted: each of `defined` is followed by the habit that did so
    /// `before`. When that one is gone, another one of the name takes its place only if it shows
    /// what the definition says; else it keeps what it has, and the definition is hidden.
    fn keep_followers(&mut self, defined: &[NoteHabit], before: &[Option<String>]) {
        for (def, before) in defined.iter().zip(before) {
            let definition = &def.habit.id;
            let now = self.follower(definition, &def.key);
            if now.map(|idx| &self.habits[idx].id) == before.as_ref() {
                continue;
            }
            let standing = before
                .as_ref()
                .and_then(|id| self.habits.iter().position(|h| h.id == *id));
            if let Some(idx) = standing {
                self.follow(idx, definition, &def.key);
                continue;
            }
            let next = now.or_else(|| {
                let mut habits = self.habits.iter();
                habits.position(|h| fold_key(&h.name) == def.key)
            });
            let Some(next) = next else {
                continue;
            };
            if shows_same(&def.habit, &self.habits[next]) {
                self.follow(next, definition, &def.key);
                self.note_page(next, def);
                self.habits[next].schedule_edited = false;
                remember_schedule(&mut self.deleted_ids, &self.habits[next]);
            } else if before.is_none() && self.was_never_shown(def) {
                self.hold_back(&def.key);
            } else {
                self.hide_definitions(&def.key);
            }
        }
    }
}

/// The entry of [`HabitsStoreFile::deleted_ids`] that hides the notes' definitions of the name `key`
/// from every habit: it was deleted, or a habit of that name keeps what it has. Brulion 0.54.0 and
/// older leave it there when a habit is added again.
fn hidden_name(key: &str) -> String {
    format!("name:{key}")
}

/// What [`follows_entry`] begins with.
const FOLLOWS_PREFIX: &str = "follows:";

/// The entry of [`HabitsStoreFile::deleted_ids`] that says that the habit `habit_id` follows the
/// definition whose habit has the id `definition`, where that does not go without saying: that one
/// was deleted, or another habit has the name as well. Older versions carry it along; to them a
/// habit in the place of a deleted one follows no note.
fn follows_entry(habit_id: &str, definition: &str) -> String {
    format!("{FOLLOWS_PREFIX}{habit_id}:{definition}")
}

/// The entry of [`HabitsStoreFile::deleted_ids`] that says that the habit `habit_id` has followed
/// a page's frontmatter. Brulion 0.54.0 and older did not read one, and carry the entry along.
fn page_entry(habit_id: &str) -> String {
    format!("page:{habit_id}")
}

/// The entry of [`HabitsStoreFile::deleted_ids`] that says that the page of the name `key` is held
/// back ([`HabitsStoreFile::is_held_back`]). Not [`hidden_name`]: no habit was deleted here, so the
/// page is not to be changed for a new one. Older versions, which read no such page, carry it along.
fn held_back_page(key: &str) -> String {
    format!("held:{key}")
}

/// Whether two habits have the same schedule and the same `start::`.
fn shows_same(a: &StoredHabit, b: &StoredHabit) -> bool {
    same_schedule(a, b) && a.start_date == b.start_date
}

fn same_schedule(a: &StoredHabit, b: &StoredHabit) -> bool {
    let schedule = |h: &StoredHabit| {
        let is_invalid = h.schedule_kind == HabitScheduleKind::Invalid;
        (
            h.schedule_kind,
            schedule_in_file(h.schedule_kind, h.target_per_week, &h.weekdays),
            h.schedule_interval,
            h.month_day,
            h.schedule_period,
            h.schedule_times,
            h.schedule_raw.clone().filter(|_| is_invalid),
        )
    };
    schedule(a) == schedule(b)
}

impl StoredHabit {
    /// Whether anything is known of `day`: a check of any state, or a number.
    fn is_recorded(&self, day: &str) -> bool {
        let days = [
            &self.completed_dates,
            &self.skipped_dates,
            &self.open_dates,
            &self.cleared_dates,
        ];
        let number = self.values_by_date.get(day);
        days.iter().any(|days| days.contains(day))
            || number.is_some_and(|value| value.is_finite() && *value > 0.0)
    }

    /// Set `day` to `state`; `in_journal`: as the copy of a check in the day's note, as every open
    /// one is.
    fn set_day(&mut self, day: &str, state: HabitDayState, in_journal: bool) {
        for days in [
            &mut self.completed_dates,
            &mut self.skipped_dates,
            &mut self.open_dates,
            &mut self.cleared_dates,
            &mut self.journal_dates,
        ] {
            days.remove(day);
        }
        match state {
            HabitDayState::Done => self.completed_dates.insert(day.to_string()),
            HabitDayState::Skipped => self.skipped_dates.insert(day.to_string()),
            HabitDayState::Open => self.open_dates.insert(day.to_string()),
        };
        if in_journal && state != HabitDayState::Open {
            self.journal_dates.insert(day.to_string());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ConflictCopyStamp {
    size: i64,
    mtime_ms: i64,
    fine_mtime: Option<i64>,
    ctime_ms: Option<i64>,
}

type HabitCheckList = Vec<(String, HabitDayState)>;

struct CachedConflictChecks {
    stamp: ConflictCopyStamp,
    checks: HabitCheckList,
}

struct VaultConflictCache {
    fs: Weak<dyn VaultFs>,
    vault_root: String,
    journal_mode: NoteMode,
    entries: HashMap<String, CachedConflictChecks>,
}

const MAX_CACHED_CONFLICT_VAULTS: usize = 16;
const MAX_CACHED_CONFLICT_COPIES: usize = 4096;

static CONFLICT_COPY_CACHE: OnceLock<Mutex<Vec<VaultConflictCache>>> = OnceLock::new();

fn conflict_copy_cache() -> &'static Mutex<Vec<VaultConflictCache>> {
    CONFLICT_COPY_CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let needle_bytes = needle.as_bytes();
    if needle_bytes.is_empty() {
        return true;
    }
    haystack
        .as_bytes()
        .windows(needle_bytes.len())
        .any(|window| window.eq_ignore_ascii_case(needle_bytes))
}

fn conflict_copy_stamp(vault: &Vault, path: &str) -> Option<ConflictCopyStamp> {
    let abs = vault.absolute_path(path);
    let meta = vault.fs().metadata(&abs)?;
    if meta.is_symlink {
        return None;
    }
    let target = meta.target?;
    Some(ConflictCopyStamp {
        size: target.size,
        mtime_ms: target.mtime_ms,
        fine_mtime: target.fine_mtime,
        ctime_ms: target.ctime_ms,
    })
}

fn extract_checks_from_text(
    path: &str,
    text: &str,
    dialect: &DialectConfig,
) -> Vec<(String, HabitDayState)> {
    if !contains_ascii_ci(text, "nawyk") && !contains_ascii_ci(text, "habit") {
        return Vec::new();
    }
    let note = parse_note(path, text, dialect, &TimeZone::UTC);
    note.blocks
        .iter()
        .filter_map(check_of)
        .map(|(text, state)| (text.to_string(), state))
        .collect()
}

fn invalidate_conflict_copy_cache(vault: &Vault, path: &str) {
    let fs_weak = Arc::downgrade(&vault.fs());
    let vault_root = vault.root_path();
    if let Ok(mut buckets) = conflict_copy_cache().lock() {
        buckets.retain(|b| b.fs.strong_count() > 0);
        for bucket in buckets.iter_mut() {
            if Weak::ptr_eq(&bucket.fs, &fs_weak) && bucket.vault_root == vault_root {
                bucket.entries.remove(path);
            }
        }
    }
}

fn take_cached_conflict_copy_checks(
    vault: &Vault,
    path: &str,
) -> Option<Vec<(String, HabitDayState)>> {
    let fs_weak = Arc::downgrade(&vault.fs());
    let vault_root = vault.root_path();
    let mut found = None;
    if let Ok(mut buckets) = conflict_copy_cache().lock() {
        buckets.retain(|b| b.fs.strong_count() > 0);
        for bucket in buckets.iter_mut() {
            if Weak::ptr_eq(&bucket.fs, &fs_weak)
                && bucket.vault_root == vault_root
                && let Some(entry) = bucket.entries.remove(path)
            {
                found = Some(entry.checks);
            }
        }
    }
    found
}

fn conflict_copy_checks_of_days(
    vault: &mut Vault,
    dialect: &DialectConfig,
) -> Vec<(Date, Vec<(String, HabitDayState)>)> {
    let copies = conflict_copies_of_days(vault);
    let fs_weak = Arc::downgrade(&vault.fs());
    let vault_root = vault.root_path().to_string();
    let journal_mode = dialect.journal_mode;

    if copies.is_empty() {
        if let Ok(mut buckets) = conflict_copy_cache().lock() {
            buckets.retain(|b| {
                b.fs.strong_count() > 0
                    && !(Weak::ptr_eq(&b.fs, &fs_weak)
                        && b.vault_root == vault_root
                        && b.journal_mode == journal_mode)
            });
        }
        return Vec::new();
    }

    let mut results: Vec<(Date, Option<HabitCheckList>)> = Vec::with_capacity(copies.len());
    let mut misses: Vec<(usize, String, Option<ConflictCopyStamp>)> = Vec::new();
    if let Ok(mut buckets) = conflict_copy_cache().lock() {
        buckets.retain(|b| b.fs.strong_count() > 0);
        let bucket = buckets.iter().find(|b| {
            Weak::ptr_eq(&b.fs, &fs_weak)
                && b.vault_root == vault_root
                && b.journal_mode == journal_mode
        });
        for (date, path) in &copies {
            let stamp = conflict_copy_stamp(vault, path);
            if let (Some(stamp), Some(entry)) = (stamp, bucket.and_then(|b| b.entries.get(path)))
                && entry.stamp == stamp
            {
                results.push((*date, Some(entry.checks.clone())));
            } else {
                let idx = results.len();
                results.push((*date, None));
                misses.push((idx, path.clone(), stamp));
            }
        }
    } else {
        for (date, path) in &copies {
            let idx = results.len();
            results.push((*date, None));
            misses.push((idx, path.clone(), None));
        }
    }

    let mut to_store: Vec<(String, ConflictCopyStamp, HabitCheckList)> =
        Vec::with_capacity(misses.len());
    for (idx, path, stamp) in misses {
        let Some(text) = vault.read_text(&path) else {
            continue;
        };
        let checks = extract_checks_from_text(&path, &text, dialect);
        results[idx].1 = Some(checks.clone());
        if let Some(stamp) = stamp {
            to_store.push((path, stamp, checks));
        }
    }

    if let Ok(mut buckets) = conflict_copy_cache().lock() {
        buckets.retain(|b| b.fs.strong_count() > 0);
        let pos = buckets.iter().position(|b| {
            Weak::ptr_eq(&b.fs, &fs_weak)
                && b.vault_root == vault_root
                && b.journal_mode == journal_mode
        });
        let bucket = match pos {
            Some(pos) => &mut buckets[pos],
            None => {
                if buckets.len() >= MAX_CACHED_CONFLICT_VAULTS {
                    buckets.remove(0);
                }
                buckets.push(VaultConflictCache {
                    fs: fs_weak,
                    vault_root,
                    journal_mode,
                    entries: HashMap::new(),
                });
                buckets.last_mut().expect("just pushed bucket")
            }
        };
        let live: HashSet<&str> = copies.iter().map(|(_, p)| p.as_str()).collect();
        bucket
            .entries
            .retain(|path, _| live.contains(path.as_str()));
        for (path, stamp, checks) in to_store {
            if bucket.entries.contains_key(&path)
                || bucket.entries.len() < MAX_CACHED_CONFLICT_COPIES
            {
                bucket
                    .entries
                    .insert(path, CachedConflictChecks { stamp, checks });
            }
        }
    }

    results
        .into_iter()
        .filter_map(|(date, checks)| Some((date, checks?)))
        .collect()
}

/// Bring the checks of the daily notes into `store`, the open ones too: without `start::` the first
/// check of any state starts the habit. An open check takes nothing from a day
/// `.brulion/habits.json` has of its own: a journal template writes `- [ ] Name #nawyk` into every
/// day, also into those ticked in an older version, which wrote no notes. Nor does a skipped one
/// from a day that is done there. A copy goes with its check; it stays while its day has no note, or
/// one that cannot be read — that of an open check only for the latter.
fn apply_journal_checks(store: &mut HabitsStoreFile, vault: &mut Vault, index: &VaultIndex) {
    if store.habits.is_empty() {
        return;
    }
    let checks = HabitChecks::new(store);
    let journals = index.journals();
    let notes: Vec<_> = journals
        .iter()
        .filter_map(|day| Some((day.date, index.note(&day.path)?)))
        .collect();
    let dialect = dialect_config(vault.config());
    let copies = conflict_copy_checks_of_days(vault, &dialect);
    // A habit's checks have the same text in all the notes: whose they are is asked once.
    let mut owners: HashMap<&str, Option<usize>> = HashMap::new();
    let mut found: Vec<BTreeMap<Date, HabitDayState>> = vec![BTreeMap::new(); store.habits.len()];
    for (date, note) in notes.iter().copied() {
        for (text, state) in note.blocks.iter().filter_map(check_of) {
            let owner = owners.entry(text).or_insert_with(|| checks.owner(text));
            if let Some(owner) = *owner {
                let known = found[owner].entry(date).or_insert(state);
                *known = state.max(*known);
            }
        }
    }
    for (date, copy_checks) in &copies {
        for (text, state) in copy_checks {
            let owner = owners
                .entry(text.as_str())
                .or_insert_with(|| checks.owner(text));
            if let Some(owner) = *owner {
                let known = found[owner].entry(*date).or_insert(*state);
                *known = (*state).max(*known);
            }
        }
    }
    let encrypted = encrypted_days(vault);
    let read: HashSet<String> = notes
        .iter()
        .filter(|(date, _)| !encrypted.contains(date))
        .map(|(date, _)| iso_date(*date))
        .collect();
    // Listing the notes that are not read is for an open copy without a note alone.
    let mut unread: Option<HashSet<String>> = None;
    for (habit, found) in store.habits.iter_mut().zip(found) {
        for day in std::mem::take(&mut habit.journal_dates) {
            if read.contains(&day) {
                habit.completed_dates.remove(&day);
                habit.skipped_dates.remove(&day);
            } else {
                habit.journal_dates.insert(day);
            }
        }
        habit.open_dates.retain(|day| {
            !read.contains(day)
                && unread
                    .get_or_insert_with(|| unread_days(vault, index, &encrypted))
                    .contains(day)
        });
        for (date, state) in found {
            let day = iso_date(date);
            let is_done = habit.completed_dates.contains(&day);
            let is_taken = match state {
                HabitDayState::Open => !is_done && !habit.skipped_dates.contains(&day),
                HabitDayState::Skipped => !is_done,
                HabitDayState::Done => true,
            };
            if is_taken {
                habit.set_day(&day, state, true);
            }
        }
        // An older version, which carries these lists along, may have ticked such a day.
        let StoredHabit {
            completed_dates: done,
            skipped_dates: skipped,
            open_dates,
            cleared_dates,
            ..
        } = &mut **habit;
        for days in [open_dates, cleared_dates] {
            days.retain(|day| !done.contains(day) && !skipped.contains(day));
        }
        habit.follow_notes(&DAYS_FROM_NOTES);
    }
}

/// The days that have a daily note nobody can read: the `encrypted` ones, and those of notes the
/// index does not have.
fn unread_days(vault: &Vault, index: &VaultIndex, encrypted: &HashSet<Date>) -> HashSet<String> {
    let dialect = dialect_config(vault.config());
    let files = vault.markdown_files().into_iter();
    files
        .filter(|file| index.note(&file.path).is_none())
        .filter_map(|file| journal_date_from_path(&file.path, &dialect))
        .chain(encrypted.iter().copied())
        .map(iso_date)
        .collect()
}

/// The copies a sync left of daily notes that two devices changed; the index has none of them. A
/// tick may be in such a copy alone until somebody puts the two into one.
fn conflict_copies_of_days(vault: &Vault) -> Vec<(Date, String)> {
    let dialect = dialect_config(vault.config());
    let files = vault.markdown_files().into_iter();
    files
        .filter_map(|file| {
            let original = conflict_original(&file.path)?;
            Some((journal_date_from_path(&original, &dialect)?, file.path))
        })
        .collect()
}

/// The day of the daily note `path`, also of an encrypted one.
fn day_of_note(path: &str, dialect: &DialectConfig) -> Option<Date> {
    if !is_encrypted_note_path(path) {
        return journal_date_from_path(path, dialect);
    }
    let (stem, _) = path.rsplit_once('.')?;
    journal_date_from_path(&format!("{stem}.md"), dialect)
}

/// The days that have an encrypted note, under any name a daily note may have.
fn encrypted_days(vault: &Vault) -> HashSet<Date> {
    let dialect = dialect_config(vault.config());
    let files = vault.files().into_iter();
    files
        .filter(|file| is_encrypted_note_path(&file.path))
        .filter_map(|file| day_of_note(&file.path, &dialect))
        .collect()
}

fn journal_paths_for_date(vault: &mut Vault, date: Date) -> Vec<String> {
    let config = vault.config();
    let dialect = dialect_config(config);
    let preferred = if config.journals_folder.is_empty() {
        String::new()
    } else {
        format!("{}/", config.journals_folder)
    };
    let in_preferred = |path: &str| !preferred.is_empty() && path.starts_with(&preferred);
    let mut paths: Vec<String> = vault
        .markdown_files()
        .into_iter()
        .filter(|f| journal_date_from_path(&f.path, &dialect) == Some(date))
        .map(|f| f.path)
        .collect();
    paths.sort_by(|a, b| (!in_preferred(a), a).cmp(&(!in_preferred(b), b)));
    if paths.is_empty() {
        let candidate = journal_file_for(vault, date);
        if !candidate.is_empty() && (vault.exists(&candidate) || on_disk(vault, &candidate)) {
            paths.push(candidate);
        }
    }
    paths
}

/// What the Habits view asks of a day's note.
struct WantedCheck<'a> {
    habit_idx: usize,
    habit_name: &'a str,
    /// The habit is a page: its check is written `[[Name]]`.
    is_page: bool,
    day: Date,
    state: HabitDayState,
}

/// A change of a daily note, not written yet.
struct NoteEdit {
    path: String,
    /// `None`: the day has no note.
    before: Option<String>,
    after: String,
}

impl NoteEdit {
    /// The note `path` as it is; `None` when it is not there.
    fn of(vault: &mut Vault, path: String) -> Result<Option<Self>, RpcError> {
        let text = read_utf8_for_edit(vault, &path)?;
        Ok(text.map(|text| NoteEdit {
            path,
            before: Some(text.clone()),
            after: text,
        }))
    }

    fn text_before(&self) -> &str {
        self.before.as_deref().unwrap_or("")
    }
}

/// A check of any habit in the notes of a day.
struct DayCheck {
    /// Its note, as an index in the notes of the day.
    note: usize,
    line: usize,
    end_line: usize,
    state: HabitDayState,
    is_mine: bool,
}

/// Outcome of planning daily-note edits for a habit check.
struct PlannedCheck {
    edits: Vec<NoteEdit>,
    /// Whether at least one daily note holds a check of this habit for the day after `edits`.
    in_note: bool,
}

/// The changes that give the day's notes the check asked for, by docs/SYNTAX.md ("What Brulion
/// writes"); nothing is written here. `None`: the notes have no place for it, the day belongs in
/// `.brulion/habits.json`. So it is when the day's note is encrypted (nothing plain goes beside
/// it), and when the new line would not be read as this habit's check: at the end of an unclosed
/// code block or comment, or because of the name ("Leki ⏫" is a task "Leki" of a high priority).
fn plan_habit_check(
    vault: &mut Vault,
    checks: &HabitChecks,
    wanted: &WantedCheck<'_>,
    now: &Now,
    language: UiLanguage,
) -> Result<Option<PlannedCheck>, RpcError> {
    let dialect = dialect_config(vault.config());
    let mut notes: Vec<NoteEdit> = Vec::new();
    for path in journal_paths_for_date(vault, wanted.day) {
        notes.extend(NoteEdit::of(vault, path)?);
    }
    let takes_new_line =
        wanted.state != HabitDayState::Open && encrypted_note_of(vault, wanted.day).is_none();
    let day_file = journal_file_for(vault, wanted.day);
    if notes.is_empty() && takes_new_line {
        // The day begins with the journal template, which may list the habit already.
        notes.push(NoteEdit {
            path: day_file.clone(),
            before: None,
            after: new_journal_text(vault, wanted.day, now, language.to_dates_locale()),
        });
    }
    // A check in a conflict copy is taken back with the others, but nothing new goes there.
    let own_notes = notes.len();
    for (day, path) in conflict_copies_of_days(vault) {
        if day == wanted.day {
            notes.extend(NoteEdit::of(vault, path)?);
        }
    }

    let mut day_checks: Vec<DayCheck> = Vec::new();
    for (note, edit) in notes.iter().enumerate() {
        let parsed = parse_note(&edit.path, &edit.after, &dialect, &now.time_zone);
        for block in &parsed.blocks {
            if let Some((text, state)) = check_of(block)
                && !habit_check_key(text).is_empty()
            {
                day_checks.push(DayCheck {
                    note,
                    line: block.line,
                    end_line: block.end_line,
                    state,
                    is_mine: checks.owner(text) == Some(wanted.habit_idx),
                });
            }
        }
    }

    let mine: Vec<&DayCheck> = day_checks.iter().filter(|c| c.is_mine).collect();
    let status = match wanted.state {
        HabitDayState::Open => TaskStatus::Todo,
        HabitDayState::Skipped => TaskStatus::Cancelled,
        HabitDayState::Done => TaskStatus::Done,
    };
    // Done wins over skipped, skipped over open: a check stronger than the state asked for would
    // still be the day's.
    let mut to_set: Vec<&DayCheck> = mine
        .iter()
        .copied()
        .filter(|c| c.state > wanted.state)
        .collect();
    let is_so_already = mine.iter().any(|c| c.state == wanted.state);
    if to_set.is_empty() && !is_so_already {
        to_set.extend(mine.iter().find(|c| c.note < own_notes));
    }
    // From the last line up: a repeating check is updated in place without spawning a new copy.
    for check in to_set.iter().rev() {
        let edit = &mut notes[check.note];
        edit.after = set_habit_check_status(&edit.after, check.line, status, now.date());
    }

    if to_set.is_empty() && !is_so_already && wanted.state != HabitDayState::Open {
        if !takes_new_line {
            return Ok(None);
        }
        let line = new_check_line(wanted, now.date(), language);
        // After the last check of any habit in the first note that has one, else as the last block
        // of the day's note.
        let anchor = day_checks
            .first()
            .filter(|first| first.note < own_notes)
            .and_then(|first| day_checks.iter().rfind(|c| c.note == first.note));
        let at = match anchor {
            Some(anchor) => anchor.note,
            None => notes.iter().position(|n| n.path == day_file).unwrap_or(0),
        };
        let edit = &mut notes[at];
        let text = match anchor {
            Some(c) => {
                insert_block_lines(&edit.after, c.line, c.end_line, &line, Placement::After, "")
                    .map(|(text, _)| text)
            }
            None => Some(append_block(&edit.after, &line)),
        };
        let read_back = |text: &String| {
            parse_note(&edit.path, text, &dialect, &now.time_zone)
                .blocks
                .iter()
                .filter_map(check_of)
                .any(|(name, state)| {
                    // The extension knows a page by its whole title.
                    state == wanted.state
                        && checks.owner(name) == Some(wanted.habit_idx)
                        && (!wanted.is_page
                            || fold_key(&plain_words(name)) == fold_key(wanted.habit_name))
                })
        };
        let Some(text) = text.filter(read_back) else {
            return Ok(None);
        };
        edit.after = text;
    }
    let in_note = wanted.state != HabitDayState::Open || !mine.is_empty();
    // The day's first note is not made for a check that stands in a conflict copy alone.
    let mut standing = mine.iter().filter(|c| c.state >= wanted.state);
    let is_in_a_copy = standing.next().is_some_and(|c| c.note >= own_notes);
    notes.retain(|note| match &note.before {
        Some(before) => *before != note.after,
        None => !is_in_a_copy,
    });
    Ok(Some(PlannedCheck {
        edits: notes,
        in_note,
    }))
}

fn new_check_line(wanted: &WantedCheck<'_>, today: Date, language: UiLanguage) -> String {
    let name = simplified(wanted.habit_name);
    let shown = if wanted.is_page {
        format!("[[{name}]]")
    } else {
        name
    };
    let tag = if language == UiLanguage::Pl {
        "nawyk"
    } else {
        "habit"
    };
    let (mark, sign) = if wanted.state == HabitDayState::Done {
        ("[x]", "✅")
    } else {
        ("[-]", "❌")
    };
    format!("- {mark} {shown} #{tag} {sign} {}", iso_date(today))
}

/// Like [`set_task_status`], except a repeating habit check is updated in place instead of
/// inserting a fresh open occurrence above it on every completion.
fn set_habit_check_status(content: &str, line: usize, status: TaskStatus, today: Date) -> String {
    let after = set_task_status(content, line, status, today);
    if status != TaskStatus::Done {
        return after;
    }
    let before_lines = split_lines(content);
    let after_lines = split_lines(&after);
    if after_lines.len() <= before_lines.len() {
        return after;
    }
    let inserted = after_lines.len() - before_lines.len();
    if line >= before_lines.len()
        || line + inserted >= after_lines.len()
        || !before_lines[..line]
            .iter()
            .zip(&after_lines[..line])
            .all(|(a, b)| a.text == b.text)
    {
        return after;
    }
    let orig = &before_lines[line];
    let updated_text = after_lines[line + inserted].text;
    let body = updated_text
        .strip_prefix('\u{feff}')
        .unwrap_or(updated_text);
    let bom = if line == 0 && content.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    format!(
        "{}{bom}{body}{}",
        &content[..orig.start],
        &content[orig.start + orig.text.len()..]
    )
}

/// Write `edits`, all or none: a note that cannot be written, or that another program has just
/// changed, leaves the others as they were.
fn write_note_edits(vault: &mut Vault, edits: &[NoteEdit]) -> Result<(), RpcError> {
    for (at, edit) in edits.iter().enumerate() {
        let there = edit.text_before();
        match vault.write_text_if_unchanged(&edit.path, &edit.after, there, ChangeSource::User) {
            WriteOutcome::Written => {
                if is_any_conflict_copy(&edit.path) {
                    invalidate_conflict_copy_cache(vault, &edit.path);
                }
            }
            outcome => {
                let error = not_written(vault, &edit.path, outcome);
                for done in &edits[..at] {
                    vault.write_text_if_unchanged(
                        &done.path,
                        done.text_before(),
                        &done.after,
                        ChangeSource::User,
                    );
                    if is_any_conflict_copy(&done.path) {
                        invalidate_conflict_copy_cache(vault, &done.path);
                    }
                }
                return Err(error);
            }
        }
    }
    Ok(())
}

fn load_merged_habits(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
) -> Result<MergedHabits, UnreadStore> {
    let store = load_habits_file(fs, vault.root_path())?;
    Ok(merged_with_notes(store, vault, index, None))
}

/// The names, as checks have them, of the habits there are without the pages whose frontmatter older
/// versions did not read: those of `store`, and those a definition of `defined` is about to bring.
fn names_beside_pages(store: &HabitsStoreFile, defined: &[NoteHabit]) -> HashSet<String> {
    let new = defined.iter().filter(|def| {
        !def.new_to_view
            && def.is_proper
            && !store.deleted_ids.contains(&def.habit.id)
            && !store.deleted_ids.contains(&hidden_name(&def.key))
            && store.follower(&def.habit.id, &def.key).is_none()
    });
    let new = new.map(|def| habit_check_key(&def.key));
    let stored = store.habits.iter().map(|h| habit_check_key(&h.name));
    stored.chain(new).collect()
}

/// The name each habit of `store` is shown with: that of its definition's block without tags, as
/// `brulion-cli habit list` has it. A habit renamed in the view keeps what was typed, and so does
/// one that only its tags tell apart from another habit, also a deleted or renamed one. The file
/// and the checks keep the whole name. `appended`: the key and shown name of a definition written
/// after the notes were read.
fn shown_names(
    store: &HabitsStoreFile,
    defined: &[NoteHabit],
    appended: Option<(String, String)>,
) -> Vec<String> {
    let mut shown: HashMap<&str, &str> = defined
        .iter()
        .map(|def| (def.key.as_str(), def.shown_name.as_str()))
        .collect();
    if let Some((key, name)) = &appended {
        shown.entry(key).or_insert(name);
    }
    let keys: Vec<String> = store
        .habits
        .iter()
        .map(|habit| habit_check_key(&habit.name))
        .collect();
    let mut of_key: HashMap<&str, usize> = HashMap::new();
    for key in &keys {
        *of_key.entry(key).or_default() += 1;
    }
    let former = HabitChecks::new(store).former;
    let habits = store.habits.iter().zip(&keys);
    habits
        .map(|(habit, key)| {
            let of_definition = shown.get(fold_key(&habit.name).as_str());
            let alone = of_key.get(key.as_str()) == Some(&1)
                && !former
                    .iter()
                    .any(|(other, tags)| other == key && *tags != tags_of_name(&habit.name));
            of_definition
                .filter(|_| alone)
                .map_or_else(|| habit.name.clone(), |name| (*name).to_string())
        })
        .collect()
}

/// The habits of the notebook and where the notes define them, read in one pass over the notes.
struct MergedHabits {
    store: HabitsStoreFile,
    /// The first definition of each name, by path and then document order; one that only looks like
    /// a definition ([`MarkdownHabitDef::is_proper`]) only where the name has no other.
    defined: Vec<NoteHabit>,
    /// The frontmatters that count before a definition of `defined`, which a habit follows that
    /// was made before the view read them.
    passed_over: Vec<NoteHabit>,
}

/// What `habit` says once it follows `def`: the note is the source of truth for `start::` and
/// (unless another one was chosen in the habit form) for the schedule.
fn follow_definition(
    habit: &mut Stored<StoredHabit>,
    def: &NoteHabit,
    deleted_ids: &BTreeSet<String>,
) {
    let candidate = &def.habit;
    habit.schedule_edited =
        schedule_chosen_in_form(habit, candidate, &def.read_by_053, deleted_ids);
    habit.start_date.clone_from(&candidate.start_date);
    if !habit.schedule_edited {
        habit.target_per_week = candidate.target_per_week;
        habit.schedule_kind = candidate.schedule_kind;
        habit.weekdays.clone_from(&candidate.weekdays);
        habit.schedule_interval = candidate.schedule_interval;
        habit.month_day = candidate.month_day;
        habit.schedule_period = candidate.schedule_period;
        habit.schedule_times = candidate.schedule_times;
        habit.schedule_raw.clone_from(&candidate.schedule_raw);
    }
}

/// `store` with the habits the notes define, except for the note `except`, and with the checks of
/// the daily notes.
fn merged_with_notes(
    mut store: HabitsStoreFile,
    vault: &mut Vault,
    index: &VaultIndex,
    except: Option<&str>,
) -> MergedHabits {
    let mut defined = discover_markdown_habits(vault, index, except);
    let mut passed_over = Vec::new();
    let initial_len = store.habits.len();
    let mut matched = vec![false; initial_len];
    let beside_pages = names_beside_pages(&store, &defined);
    for key in store.pages_named_like_a_follower(&defined) {
        store.hold_back(&key);
    }

    for def in &mut defined {
        // A habit that was there before the view read a page's frontmatter goes on with the
        // definition it had until that one and the page say the same, schedule and start: nothing
        // of it is lost.
        if def.before.is_some()
            && let Some(idx) = store.follower(&def.habit.id, &def.key)
            && idx < initial_len
            && !store
                .deleted_ids
                .contains(&page_entry(&store.habits[idx].id))
            && let Some(before) = def.before.take()
        {
            let mut followed = store.habits[idx].clone();
            follow_definition(&mut followed, &before, &store.deleted_ids);
            if !shows_same(&def.habit, &followed) {
                passed_over.push(std::mem::replace(def, *before));
            }
        }
        // A page called like another habit but for a tag or a link brings no second one. That it
        // overrules a block of its very name is then void as well. (One that was deleted stays the
        // definition to change when it is added again.)
        let is_held = def.new_to_view && store.deleted_ids.contains(&held_back_page(&def.key));
        if is_held
            || (store.was_never_shown(def)
                && store.follower(&def.habit.id, &def.key).is_none()
                && beside_pages.contains(&habit_check_key(&def.key)))
        {
            match def.before.take() {
                Some(before) => passed_over.push(std::mem::replace(def, *before)),
                None => continue,
            }
        }
        // The page alone is held back: a block of its name defines a habit as ever, unless one was
        // deleted that followed it. (Then the page stays apart for when it is added again.)
        if !def.new_to_view
            && !store.deleted_ids.contains(&def.habit.id)
            && !store.deleted_ids.contains(&hidden_name(&def.key))
        {
            store.deleted_ids.remove(&held_back_page(&def.key));
        }
        let candidate = &def.habit;
        if let Some(idx) = store.follower(&candidate.id, &def.key) {
            if idx < matched.len() {
                matched[idx] = true;
            }
            let existing = &mut store.habits[idx];
            follow_definition(existing, def, &store.deleted_ids);
            remember_schedule(&mut store.deleted_ids, existing);
            store.note_page(idx, def);
        } else if !store.deleted_ids.contains(&candidate.id)
            && !store.deleted_ids.contains(&hidden_name(&def.key))
            && !store.deleted_ids.contains(&held_back_page(&def.key))
        {
            remember_schedule(&mut store.deleted_ids, candidate);
            store.habits.push(candidate.clone().into());
            store.note_page(store.habits.len() - 1, def);
        }
    }

    // Stored habits whose note definition is missing (deleted, renamed, or synced habits.json
    // arriving before the note) still carry `schedule_raw` from when they were saved under the
    // 0.53.0-compatible `daily` kind; re-parse `schedule_raw` so extended and invalid schedules
    // do not silently turn into daily habits.
    for (idx, habit) in store.habits.iter_mut().enumerate() {
        if idx >= initial_len || matched[idx] {
            continue;
        }
        if habit.schedule_kind == HabitScheduleKind::Daily
            && !habit.schedule_edited
            && let Some(raw) = habit.schedule_raw.clone()
        {
            let parsed = parse_habit_schedule(&raw);
            habit.target_per_week = parsed.target_per_week;
            habit.schedule_kind = parsed.schedule_kind;
            habit.weekdays = parsed.weekdays;
            habit.schedule_interval = parsed.schedule_interval;
            habit.month_day = parsed.month_day;
            habit.schedule_period = parsed.schedule_period;
            habit.schedule_times = parsed.schedule_times;
            habit.schedule_raw = if matches!(
                parsed.schedule_kind,
                HabitScheduleKind::EveryNDays
                    | HabitScheduleKind::MonthDay
                    | HabitScheduleKind::TimesPerPeriod
                    | HabitScheduleKind::Invalid
            ) {
                Some(raw)
            } else {
                None
            };
        }
    }
    apply_journal_checks(&mut store, vault, index);

    MergedHabits {
        store,
        defined,
        passed_over,
    }
}

/// A habit's schedule as `.brulion/habits.json` holds it for Brulion 0.53.0, which knows three
/// kinds ([`save_habits_store`] writes `daily` for the others).
fn schedule_in_file(kind: HabitScheduleKind, target_per_week: u32, weekdays: &[u8]) -> String {
    match kind {
        HabitScheduleKind::TimesPerWeek => format!("{target_per_week}x"),
        HabitScheduleKind::Weekdays => weekdays
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(","),
        _ => "daily".to_string(),
    }
}

/// The start of the entry [`remember_schedule`] keeps for a habit; no tombstone starts like it.
fn schedule_memory_prefix(habit_id: &str) -> String {
    format!("schedule:{habit_id}:")
}

/// Keep beside the tombstones where the schedule of `habit` comes from: `form`, or, as the note
/// gave it, what is written in the file. A record that comes back from a device with 0.53.0 has
/// lost `scheduleEdited`; with this a choice made here is not undone by it, and a schedule chosen
/// there is told from an older one of the note.
fn remember_schedule(deleted_ids: &mut BTreeSet<String>, habit: &StoredHabit) {
    let prefix = schedule_memory_prefix(&habit.id);
    let source = if habit.schedule_edited {
        "form".to_string()
    } else {
        schedule_in_file(habit.schedule_kind, habit.target_per_week, &habit.weekdays)
    };
    deleted_ids.retain(|entry| !entry.starts_with(&prefix));
    deleted_ids.insert(format!("{prefix}{source}"));
}

/// Whether the schedule stored for a habit was chosen in the habit form and is another one than
/// the note's (`candidate`). A record this version has never written says nothing about that:
/// there, a schedule that is not what 0.53.0 read in the note (`read_by_053`) was chosen.
fn schedule_chosen_in_form(
    stored: &Stored<StoredHabit>,
    candidate: &StoredHabit,
    read_by_053: &str,
    deleted_ids: &BTreeSet<String>,
) -> bool {
    let prefix = schedule_memory_prefix(&stored.id);
    let remembered = deleted_ids
        .iter()
        .find_map(|entry| entry.strip_prefix(&prefix));
    // Of a schedule that is not understood `stored` has a default, which nobody chose.
    if ["scheduleKind", "targetPerWeek", "weekdays"]
        .iter()
        .any(|key| stored.is_unread(key))
    {
        return stored.schedule_edited || remembered == Some("form");
    }
    let of = |h: &StoredHabit| schedule_in_file(h.schedule_kind, h.target_per_week, &h.weekdays);
    let in_file = of(stored);
    if stored.schedule_kind == candidate.schedule_kind
        && stored.schedule_interval == candidate.schedule_interval
        && in_file == of(candidate)
    {
        return false;
    }
    let from_note = remembered.unwrap_or(read_by_053);
    // Brulion 0.43.0 and older had no form and stored the times a week alone, read as `daily`.
    let before_the_form = stored.schedule_kind == HabitScheduleKind::Daily
        && stored.target_per_week != default_target_per_week();
    stored.schedule_edited || (in_file != from_note && !before_the_form)
}

/// A definition of a habit in the text of a note.
struct MarkdownHabitDef {
    name: String,
    /// The name as it is shown: of a block's definition without tags, links as their labels.
    shown_name: String,
    key: String,
    /// The value of `habit::` / `nawyk::`, without the block's id.
    schedule: String,
    /// That value with everything on its line, as Brulion 0.53.0 read it.
    written: String,
    start_date: Option<String>,
    is_page: bool,
    /// 0-based line index of the `habit::` / `nawyk::` line.
    habit_line: usize,
    /// 0-based line indices of all `start::` / `od::` property lines belonging to this definition.
    start_lines: Vec<usize>,
    /// The block's id (`^id`), "" for none.
    block_id: String,
    /// The line that gets that id when the `start::` line it stands on goes.
    id_moves_to: Option<usize>,
    /// The parser has the property too, in a block with this name or as a page's: so it defines a
    /// habit for the habits extension (`brulion-cli habit list`). Others are shown as they always
    /// were (a table's cell, a sentence, code in a list item, a line below a heading), but the text
    /// is no definition, and nothing is written into it.
    is_proper: bool,
    /// A line that would change has a comment or stands in one (`<!-- … -->`, `%%…%%`).
    has_comment: bool,
    /// Its line is a `nawyk::` one.
    is_nawyk: bool,
}

/// The `<!-- … -->` of `text`, over any number of lines.
fn html_comment_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find("<!--") {
        let from = at + open;
        let Some(close) = text[from + 4..].find("-->") else {
            break;
        };
        at = from + 4 + close + 3;
        ranges.push((from, at));
    }
    ranges
}

/// `line` without the id of its block at its end; with any other text there it stays as it is.
fn without_block_id<'a>(line: &'a str, block_id: &str) -> &'a str {
    match block_id_at_end(line) {
        Some(found) if found.id == block_id => &line[..found.from],
        _ => line,
    }
}

/// Strips an ATX heading prefix/suffix (`1..=6` `#` followed by space/tab, never a leading `#tag`)
/// and normalizes whitespace while keeping task signifiers and inline comments intact so
/// `new_check_line` / `read_back` refuses unroundtrippable names (matching `plugins/nawyki`).
fn clean_block_habit_name(raw_text: &str) -> String {
    let mut s = raw_text.trim();
    let hashes = s.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) && matches!(s.as_bytes().get(hashes), Some(b' ' | b'\t')) {
        s = s[hashes..].trim_start_matches([' ', '\t']);
        let trimmed = s.trim_end_matches([' ', '\t']);
        let without_hashes = trimmed.trim_end_matches('#');
        if without_hashes.len() < trimmed.len()
            && (without_hashes.is_empty()
                || without_hashes.ends_with(' ')
                || without_hashes.ends_with('\t'))
        {
            s = without_hashes.trim_end_matches([' ', '\t']);
        }
    }
    simplified(s)
}

/// Replaces byte ranges of `comments` overlapping `[line_start, line_start + line.len())` with
/// ASCII spaces while preserving valid UTF-8 boundaries.
fn mask_line_comments(line: &str, line_start: usize, comments: &[(usize, usize)]) -> String {
    let line_end = line_start + line.len();
    if !comments
        .iter()
        .any(|&(from, to)| from < line_end && line_start < to)
    {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    for (idx, ch) in line.char_indices() {
        let pos = line_start + idx;
        if comments.iter().any(|&(from, to)| from <= pos && pos < to) {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

fn strip_quote_prefix(s: &str) -> &str {
    let mut rest = s.trim_start();
    while let Some(after) = rest.strip_prefix('>') {
        rest = after.trim_start();
    }
    rest
}

fn parse_start_value(value: &Value) -> Option<String> {
    let written = match value {
        Value::StringList(items) => items.join(", "),
        other => other.to_qstring(),
    };
    let written = written.trim();
    let day = written
        .strip_prefix("[[")
        .and_then(|s| s.strip_suffix("]]"));
    parse_iso_date(day.unwrap_or(written).trim()).map(iso_date)
}

/// Scans `body` (the text of the note `path`, without any leading UTF-8 BOM) for block and
/// leading-property `habit::` / `nawyk::` definitions using `brulion_markdown::parse_note`,
/// matching `brulion-cli habit list` / `plugins/nawyki` semantics.
fn scan_markdown_habit_defs(
    path: &str,
    body: &str,
    page_title: &str,
    dialect: &DialectConfig,
) -> Vec<MarkdownHabitDef> {
    if !contains_ascii_ci(body, "habit::") && !contains_ascii_ci(body, "nawyk::") {
        return Vec::new();
    }
    let split = split_lines(body);
    let lines: Vec<&str> = split.iter().map(|line| line.text).collect();
    let fm_end = skip_frontmatter(&lines);
    let note = parse_note(path, body, dialect, &TimeZone::UTC);
    let mut comments = doc_comment_ranges(body, &split);
    comments.extend(html_comment_ranges(body));
    let math_spans = find_math_spans(body);

    let own_block_of = |line: usize| {
        note.blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| b.line <= line && line <= b.own_end_line)
            .max_by_key(|(_, b)| b.line)
            .map(|(at, _)| at)
    };

    let mut out: Vec<MarkdownHabitDef> = Vec::new();
    for (block_idx, block) in note.blocks.iter().enumerate() {
        if block.kind == BlockKind::Frontmatter && block.line < fm_end {
            continue;
        }
        let (prop_key, prop_val) = if let Some(v) = block.properties.get("habit") {
            ("habit", v)
        } else if let Some(v) = block.properties.get("nawyk") {
            ("nawyk", v)
        } else {
            continue;
        };

        let block_id = block.id.as_str();
        let is_page = block.kind == BlockKind::Frontmatter;
        let (name, shown_name) = if is_page {
            let name = page_title
                .split_ascii_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            (name.clone(), name)
        } else {
            let plain_source: &str = match &block.task {
                Some(task) => &task.text,
                None => &block.text,
            };
            let plain_first = plain_source.lines().next().unwrap_or_default().trim();
            let shown_name = plain_words(plain_first);
            if shown_name.is_empty() {
                continue;
            }
            let raw_first = lines
                .get(block.line)
                .copied()
                .map(|raw| {
                    let unquoted = strip_quote_prefix(raw);
                    let without_id = without_block_id(unquoted, block_id);
                    clean_block_habit_name(&block_line_text(without_id))
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| plain_first.to_string());
            (raw_first, shown_name)
        };
        let key = fold_key(&name);
        if key.is_empty() {
            continue;
        }

        let mut in_fence = None;
        let mut habit_match: Option<(usize, String)> = None;
        let mut start_lines: Vec<usize> = Vec::new();

        for (line_idx, split_line) in split
            .iter()
            .enumerate()
            .take(block.own_end_line.saturating_add(1))
            .skip(block.line)
        {
            if own_block_of(line_idx) != Some(block_idx) {
                continue;
            }
            let raw_line = split_line.text;
            let fence_text = strip_quote_prefix(raw_line);
            if let Some(open) = in_fence.as_ref() {
                if is_fence_close(fence_text, open) {
                    in_fence = None;
                }
                continue;
            }
            if let Some(open) = fence_open(fence_text) {
                in_fence = Some(open);
                continue;
            }
            let line_start = split_line.start;
            let line_end = line_start + raw_line.len();
            if math_spans
                .iter()
                .any(|span| span.from <= line_start && line_end <= span.to)
            {
                continue;
            }
            let uncommented = mask_line_comments(raw_line, line_start, &comments);
            let at_an_end = line_idx == block.line || line_idx == block.own_end_line;
            let id_for_line = if at_an_end { block_id } else { "" };
            let without_id = without_block_id(&uncommented, id_for_line);
            let trimmed = strip_quote_prefix(without_id).trim();
            if is_property_line_of(trimmed, prop_key) {
                let val = trimmed
                    .split_once("::")
                    .map(|(_, v)| v.trim())
                    .unwrap_or("");
                // `brulion-markdown` preserves inline comments in `block.properties` values, so
                // compare against the raw (comment-intact) value too while keeping `schedule`
                // comment-free and `has_comment` set so commented lines are never rewritten.
                let raw_without_id = without_block_id(raw_line, id_for_line);
                let raw_val = strip_quote_prefix(raw_without_id)
                    .trim()
                    .split_once("::")
                    .map(|(_, v)| v.trim())
                    .unwrap_or("");
                if parse_property_value(prop_key, val) == *prop_val
                    || parse_property_value(prop_key, raw_val) == *prop_val
                {
                    habit_match = Some((line_idx, val.to_string()));
                }
            }
            if (is_page || line_idx > block.line) && extract_habit_start_property(trimmed).is_some()
            {
                start_lines.push(line_idx);
            }
        }

        let Some((habit_line, schedule)) = habit_match else {
            continue;
        };
        let written = {
            let raw = lines[habit_line];
            let lower = raw.to_ascii_lowercase();
            let marker = format!("{prop_key}::");
            lower
                .rfind(&marker)
                .map_or(schedule.as_str(), |pos| raw[pos + marker.len()..].trim())
                .to_string()
        };
        let start_date = block
            .properties
            .get("start")
            .or_else(|| block.properties.get("od"))
            .and_then(parse_start_value);

        let has_id = |line: &usize| without_block_id(lines[*line], block_id) != lines[*line];
        let id_moves_to = (!block_id.is_empty() && start_lines.iter().any(has_id))
            .then(|| {
                (block.line..=block.own_end_line).rfind(|&line| {
                    own_block_of(line) == Some(block_idx) && !start_lines.contains(&line)
                })
            })
            .flatten();
        let has_comment = [habit_line]
            .iter()
            .chain(&start_lines)
            .chain(&id_moves_to)
            .any(|&line| {
                let (start, end) = (split[line].start, split[line].start + lines[line].len());
                comments.iter().any(|&(from, to)| from < end && start < to)
            });

        out.push(MarkdownHabitDef {
            name,
            shown_name,
            key,
            schedule,
            written,
            start_date,
            is_page,
            habit_line,
            start_lines,
            block_id: block_id.to_string(),
            id_moves_to,
            is_proper: true,
            has_comment,
            is_nawyk: prop_key != "habit",
        });
    }

    out
}

impl MarkdownHabitDef {
    /// The habit it defines, with nothing recorded.
    fn to_habit(&self) -> StoredHabit {
        defined_habit(
            &self.name,
            &self.key,
            &self.schedule,
            self.start_date.clone(),
        )
    }
}

/// The habit a definition with these says, with nothing recorded.
fn defined_habit(name: &str, key: &str, schedule: &str, start_date: Option<String>) -> StoredHabit {
    let parsed = parse_habit_schedule(schedule);
    // Retain the raw schedule text for extended/invalid kinds so `.brulion/habits.json`
    // (which writes `daily` for 0.53.0 compatibility) can restore the schedule if
    // the note definition disappears or syncs later.
    let schedule_raw = if matches!(
        parsed.schedule_kind,
        HabitScheduleKind::EveryNDays
            | HabitScheduleKind::MonthDay
            | HabitScheduleKind::TimesPerPeriod
            | HabitScheduleKind::Invalid
    ) {
        parsed
            .schedule_raw
            .or_else(|| Some(schedule.trim().to_string()))
    } else {
        None
    };
    // Always retain journal checks/skips in the store even when the schedule is
    // invalid so fixing the note restores history; `project_habit_entry` hides
    // statistics for invalid schedules.
    StoredHabit {
        id: habit_id(key),
        name: name.to_string(),
        target_per_week: parsed.target_per_week,
        schedule_kind: parsed.schedule_kind,
        weekdays: parsed.weekdays,
        schedule_interval: parsed.schedule_interval,
        month_day: parsed.month_day,
        schedule_period: parsed.schedule_period,
        schedule_times: parsed.schedule_times,
        schedule_raw,
        start_date,
        schedule_edited: false,
        kind: HabitKind::Boolean,
        target_value: None,
        unit: None,
        completed_dates: BTreeSet::new(),
        skipped_dates: BTreeSet::new(),
        open_dates: BTreeSet::new(),
        cleared_dates: BTreeSet::new(),
        journal_dates: BTreeSet::new(),
        values_by_date: BTreeMap::new(),
    }
}

/// Whether `def`, of the leading lines of `note`, is what makes its page a habit: of the two blocks
/// of properties `habit` counts before `nawyk`, and a leading line before the frontmatter's.
fn makes_the_page(def: &MarkdownHabitDef, note: &ParsedNote) -> bool {
    def.is_page
        && def.is_proper
        && (!def.is_nawyk || !frontmatter_properties(&note.frontmatter).contains_key("habit"))
}

/// The habit a page is by its properties.
struct PageHabit {
    name: String,
    key: String,
    schedule: String,
    start_date: Option<String>,
}

impl PageHabit {
    fn to_habit(&self) -> StoredHabit {
        defined_habit(
            &self.name,
            &self.key,
            &self.schedule,
            self.start_date.clone(),
        )
    }
}

/// The habit `note` is by its page properties (the frontmatter and the leading `key:: value`
/// lines, as the parser puts them together), read as the habits extension reads them: `habit`,
/// else `nawyk`; `start`, else `od`; the name is the page's title.
fn page_habit(note: &ParsedNote) -> Option<PageHabit> {
    let text = |key: &str| {
        note.properties.get(key).map(|value| match value {
            Value::StringList(items) => items.join(", "),
            other => other.to_qstring(),
        })
    };
    let schedule = text("habit").or_else(|| text("nawyk"))?;
    let name = note.title.split_ascii_whitespace().collect::<Vec<_>>();
    let name = name.join(" ");
    let key = fold_key(&name);
    let start_date = text("start")
        .or_else(|| text("od"))
        .and_then(|written| parse_start_value(&Value::String(written)));
    (!key.is_empty()).then(|| PageHabit {
        name,
        key,
        schedule: schedule.trim().to_string(),
        start_date,
    })
}

/// `line` with `new` in place of `old`, the value of its `habit::` / `nawyk::`; what is around the
/// value stays, also the block's id at the end.
fn replace_habit_property_value(line: &str, old: &str, new: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let after_marker = ["habit::", "nawyk::"]
        .into_iter()
        .find_map(|marker| Some(lower.find(marker)? + marker.len()))?;
    let (head, rest) = line.split_at(after_marker);
    if old.is_empty() {
        let behind = if rest.trim().is_empty() { "" } else { rest };
        return Some(format!("{head} {new}{behind}"));
    }
    let value = rest.trim_start();
    let blank = &rest[..rest.len() - value.len()];
    Some(format!("{head}{blank}{new}{}", value.strip_prefix(old)?))
}

/// Replaces `def`'s `habit::` / `nawyk::` value in `content` with `new_schedule` and removes its
/// `start::` / `od::` property lines, keeping every other byte (CRLF, missing trailing newline,
/// tables, code blocks) intact; the block's id on a removed line goes to the block's last line.
/// `None`: there is no place for that id.
fn update_habit_definition_in_text(
    content: &str,
    def: &MarkdownHabitDef,
    new_schedule: &str,
) -> Option<String> {
    let lines = split_lines(content);
    let is_removed = |line: usize| def.start_lines.contains(&line);
    let habit_line = lines.get(def.habit_line)?.text;
    let mut changed = vec![(
        def.habit_line,
        replace_habit_property_value(habit_line, &def.schedule, new_schedule)?,
    )];

    if let Some(last) = def.id_moves_to {
        let text = lines.get(last)?.text;
        if block_id_at_end(text).is_some() {
            return None;
        }
        if last != def.habit_line {
            changed.push((last, text.to_string()));
        }
        let (_, text) = changed.last_mut()?;
        *text = format!("{} ^{}", text.trim_end(), def.block_id);
    }

    let removes_last = is_removed(lines.len() - 1);
    let mut kept: Vec<Line<'_>> = Vec::with_capacity(lines.len());
    for (at, line) in lines.into_iter().enumerate() {
        if is_removed(at) {
            continue;
        }
        let new = changed.iter().find(|(changed, _)| *changed == at);
        let text = new.map_or(line.text, |(_, text)| text.as_str());
        kept.push(Line { text, ..line });
    }
    if removes_last && let Some(last) = kept.last_mut() {
        last.eol = Eol::None;
    }
    Some(join_lines(&kept))
}

/// A habit as a note defines it, and where.
#[derive(Clone)]
struct NoteHabit {
    /// With nothing recorded; its id is the one a habit made of the definition has.
    habit: StoredHabit,
    /// Its name as names are compared.
    key: String,
    /// See [`MarkdownHabitDef::shown_name`].
    shown_name: String,
    /// The schedule Brulion 0.53.0 read in its text ([`schedule_in_file`]).
    read_by_053: String,
    /// It is a page: `[[Name]]` in journal checks.
    is_page: bool,
    /// See [`MarkdownHabitDef::is_proper`].
    is_proper: bool,
    path: String,
    page_title: String,
    /// A page's frontmatter, which the view of Brulion 0.54.0 and older did not read.
    new_to_view: bool,
    /// The definition of the name the view read before this one, which counts first by path.
    before: Option<Box<NoteHabit>>,
}

/// The habits defined in notes, except for the note `except`: the first definition of each name, a
/// proper one before one that is not. A page's own goes before those of its blocks.
fn discover_markdown_habits(
    vault: &mut Vault,
    index: &VaultIndex,
    except: Option<&str>,
) -> Vec<NoteHabit> {
    let dialect = dialect_config(vault.config());
    let mut files = vault.markdown_files();
    files.sort_by(|a, b| a.path.cmp(&b.path));

    // Of each note, in the order of their paths: its own as a page, then its definitions.
    let mut of_notes: Vec<(Option<NoteHabit>, Vec<NoteHabit>)> = Vec::new();

    for stat in files {
        let path = &stat.path;
        if is_any_conflict_copy(path) || Some(path.as_str()) == except {
            continue;
        }
        let Some(content) = vault.read_text(path) else {
            continue;
        };
        let note = index.note(path);
        let page_title = note
            .map(|n| n.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| paths::page_title(path).to_string());
        let body = content.strip_prefix('\u{feff}').unwrap_or(&content);
        let defs = scan_markdown_habit_defs(path, body, &page_title, &dialect);
        let note_habit = |def: &MarkdownHabitDef| {
            let (kind, target, weekdays) = parse_habit_schedule_053(&def.written);
            NoteHabit {
                habit: def.to_habit(),
                key: def.key.clone(),
                shown_name: def.shown_name.clone(),
                read_by_053: schedule_in_file(kind, target, &weekdays),
                is_page: def.is_page,
                is_proper: def.is_proper,
                path: path.clone(),
                page_title: page_title.clone(),
                new_to_view: false,
                before: None,
            }
        };

        let own = note.and_then(|note| {
            let page = page_habit(note)?;
            // Its leading lines, the older view read as well.
            let leading = defs.iter().find(|def| makes_the_page(def, note));
            let leading = leading.map(note_habit);
            Some(NoteHabit {
                habit: page.to_habit(),
                shown_name: page.name,
                key: page.key,
                // 0.53.0 read no frontmatter: no schedule of a file is taken for its reading.
                new_to_view: leading.is_none(),
                read_by_053: leading.map_or_else(|| "-".to_string(), |def| def.read_by_053),
                is_page: true,
                is_proper: true,
                path: path.clone(),
                page_title: page_title.clone(),
                before: None,
            })
        });
        of_notes.push((own, defs.iter().map(note_habit).collect()));
    }

    // Without the frontmatters: what the older view read.
    let mut before = FirstOfName::default();
    for def in of_notes.iter().flat_map(|(_, defs)| defs) {
        before.add(def.clone());
    }
    let mut found = FirstOfName::default();
    for (own, defs) in of_notes {
        for def in own.into_iter().chain(defs) {
            found.add(def);
        }
    }

    let mut out = found.habits;
    for def in &mut out {
        if def.new_to_view {
            def.before = before
                .at
                .get(&def.key)
                .map(|&at| Box::new(before.habits[at].clone()));
        }
    }
    out
}

/// The first definition of each name, a proper one before one that is not.
#[derive(Default)]
struct FirstOfName {
    habits: Vec<NoteHabit>,
    /// The index in `habits` of each name.
    at: HashMap<String, usize>,
}

impl FirstOfName {
    fn add(&mut self, found: NoteHabit) {
        match self.at.get(&found.key) {
            Some(&at) => {
                if !self.habits[at].is_proper && found.is_proper {
                    self.habits[at] = found;
                }
            }
            None => {
                self.at.insert(found.key.clone(), self.habits.len());
                self.habits.push(found);
            }
        }
    }
}

fn extract_habit_start_property(trimmed: &str) -> Option<String> {
    let lower = trimmed.to_ascii_lowercase();
    for marker in ["start::", "od::"] {
        if let Some(rest) = lower.strip_prefix(marker) {
            let raw = trimmed[trimmed.len() - rest.len()..].trim();
            let cleaned = raw
                .strip_prefix("[[")
                .and_then(|s| s.strip_suffix("]]"))
                .unwrap_or(raw)
                .trim();
            if let Some(d) = parse_iso_date(cleaned) {
                return Some(iso_date(d));
            }
        }
    }
    None
}

/// Parsed habit schedule matching `docs/SYNTAX.md` "Habits" and `plugins/nawyki/src/schedule.rs`,
/// delegated to the `nawyki` WASM plugin rather than re-implemented in the host.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedHabitSchedule {
    schedule_kind: HabitScheduleKind,
    target_per_week: u32,
    weekdays: Vec<u8>,
    schedule_interval: Option<u32>,
    month_day: Option<u8>,
    schedule_period: Option<HabitSchedulePeriod>,
    schedule_times: Option<u32>,
    schedule_raw: Option<String>,
}

impl ParsedHabitSchedule {
    fn daily() -> Self {
        Self {
            schedule_kind: HabitScheduleKind::Daily,
            target_per_week: 7,
            weekdays: Vec::new(),
            schedule_interval: None,
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_raw: None,
        }
    }

    fn every_n_days(interval: u32) -> Self {
        if interval <= 1 {
            return Self::daily();
        }
        Self {
            schedule_kind: HabitScheduleKind::EveryNDays,
            target_per_week: 0,
            weekdays: Vec::new(),
            schedule_interval: Some(interval),
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_raw: None,
        }
    }

    fn weekdays(weekdays: Vec<u8>, interval: u32) -> Self {
        let interval = interval.max(1);
        let target_per_week = if interval == 1 {
            u32::try_from(weekdays.len()).unwrap_or(1).clamp(1, 7)
        } else {
            0
        };
        Self {
            schedule_kind: HabitScheduleKind::Weekdays,
            target_per_week,
            weekdays,
            schedule_interval: (interval > 1).then_some(interval),
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_raw: None,
        }
    }

    fn month_day(month_day: u8, interval: u32) -> Self {
        let interval = interval.max(1);
        Self {
            schedule_kind: HabitScheduleKind::MonthDay,
            target_per_week: 0,
            weekdays: Vec::new(),
            schedule_interval: (interval > 1).then_some(interval),
            month_day: Some(month_day),
            schedule_period: None,
            schedule_times: None,
            schedule_raw: None,
        }
    }

    fn times(times: u32, period: HabitSchedulePeriod, interval: u32) -> Self {
        let interval = interval.max(1);
        if period == HabitSchedulePeriod::Week && interval == 1 {
            return Self {
                schedule_kind: HabitScheduleKind::TimesPerWeek,
                target_per_week: times.clamp(1, 7),
                weekdays: Vec::new(),
                schedule_interval: None,
                month_day: None,
                schedule_period: None,
                schedule_times: None,
                schedule_raw: None,
            };
        }
        Self {
            schedule_kind: HabitScheduleKind::TimesPerPeriod,
            target_per_week: 0,
            weekdays: Vec::new(),
            schedule_interval: (interval > 1).then_some(interval),
            month_day: None,
            schedule_period: Some(period),
            schedule_times: Some(times),
            schedule_raw: None,
        }
    }

    fn invalid(raw: &str) -> Self {
        Self {
            schedule_kind: HabitScheduleKind::Invalid,
            target_per_week: 0,
            weekdays: Vec::new(),
            schedule_interval: None,
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_raw: Some(raw.trim().to_string()),
        }
    }
}

fn parsed_schedule_from_plugin_map(map: &VariantMap, raw: &str) -> ParsedHabitSchedule {
    if map.contains_key("error") {
        return ParsedHabitSchedule::invalid(raw);
    }
    let kind = map.get("kind").map(Variant::to_qstring).unwrap_or_default();
    let interval = map.get("interval").map(Variant::to_i64).unwrap_or(1).max(1) as u32;
    match kind.as_str() {
        "days" | "daily" => ParsedHabitSchedule::every_n_days(interval),
        "weekdays" => {
            let weekdays: Vec<u8> = map
                .get("weekdays")
                .map(|v| {
                    v.to_list()
                        .into_iter()
                        .filter_map(|d| {
                            u8::try_from(d.to_i64())
                                .ok()
                                .filter(|v| (1..=7).contains(v))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if weekdays.is_empty() {
                ParsedHabitSchedule::invalid(raw)
            } else {
                ParsedHabitSchedule::weekdays(weekdays, interval)
            }
        }
        "monthDay" => {
            let md = map
                .get("monthDay")
                .map(Variant::to_i64)
                .unwrap_or(0)
                .clamp(0, 31) as u8;
            ParsedHabitSchedule::month_day(md, interval)
        }
        "times" => {
            let period = match map.get("period").map(Variant::to_qstring).as_deref() {
                Some("week") => HabitSchedulePeriod::Week,
                Some("year") => HabitSchedulePeriod::Year,
                Some("month") => HabitSchedulePeriod::Month,
                _ => return ParsedHabitSchedule::invalid(raw),
            };
            let times = map.get("times").map(Variant::to_i64).unwrap_or(0);
            if times < 1 {
                return ParsedHabitSchedule::invalid(raw);
            }
            ParsedHabitSchedule::times(times as u32, period, interval)
        }
        _ => ParsedHabitSchedule::invalid(raw),
    }
}

fn parse_habit_schedule_via_plugin(
    plugin: &ResolvedHabitsPlugin,
    schedule: &str,
) -> ParsedHabitSchedule {
    let key = (plugin.hash.clone(), schedule.to_string());
    if let Ok(guard) = habits_schedule_cache().lock()
        && let Some(cached) = guard.get(&key)
    {
        return cached.clone();
    }
    let mut args = VariantMap::new();
    args.insert("text".into(), vtext(schedule));
    let parsed = match run_habits_plugin_stateless(
        plugin,
        "schedule",
        args,
        jiff::civil::date(2026, 1, 1),
        UiLanguage::En,
        Weekday::Monday,
    ) {
        Ok(resp) => parsed_schedule_from_plugin_map(&resp, schedule),
        Err(_) => ParsedHabitSchedule::invalid(schedule),
    };
    if let Ok(mut guard) = habits_schedule_cache().lock() {
        if guard.len() >= 512 {
            guard.clear();
        }
        guard.insert(key, parsed.clone());
    }
    parsed
}

fn parse_habit_schedule(schedule: &str) -> ParsedHabitSchedule {
    let Ok(plugin) = resolve_builtin_habits_plugin() else {
        return ParsedHabitSchedule::invalid(schedule);
    };
    parse_habit_schedule_via_plugin(&plugin, schedule)
}

/// The schedule parser of Brulion 0.44.0 to 0.53.0, unchanged. Its records do not say whether a
/// schedule was read in the note or chosen in the form; [`schedule_chosen_in_form`] compares.
fn parse_habit_schedule_053(schedule: &str) -> (HabitScheduleKind, u32, Vec<u8>) {
    let folded = fold_key(schedule);
    if folded.is_empty()
        || folded.contains("codziennie")
        || folded.contains("every day")
        || folded.contains("daily")
        || folded.contains("taglich")
    {
        return (HabitScheduleKind::Daily, 7, Vec::new());
    }

    if folded.contains("tygodn") || folded.contains("week") || folded.contains("woche") {
        for tok in folded.split(|c: char| !c.is_ascii_digit()) {
            if let Ok(n) = tok.parse::<u32>()
                && n > 0
            {
                return (HabitScheduleKind::TimesPerWeek, n.clamp(1, 7), Vec::new());
            }
        }
    }

    let mut days: BTreeSet<u8> = BTreeSet::new();
    for tok in folded.split(|c: char| !c.is_ascii_alphanumeric()) {
        let day_num = match tok {
            "pn" | "pon" | "mon" | "monday" | "mo" => Some(1),
            "wt" | "tue" | "tuesday" | "di" => Some(2),
            "sr" | "wed" | "wednesday" | "mi" => Some(3),
            "czw" | "thu" | "thursday" | "do" => Some(4),
            "pt" | "fri" | "friday" | "fr" => Some(5),
            "sob" | "sat" | "saturday" | "sa" => Some(6),
            "nd" | "sun" | "sunday" | "so" => Some(7),
            _ => None,
        };
        if let Some(d) = day_num {
            days.insert(d);
        }
    }
    if !days.is_empty() {
        let list: Vec<u8> = days.into_iter().collect();
        let count = u32::try_from(list.len()).unwrap_or(1).clamp(1, 7);
        return (HabitScheduleKind::Weekdays, count, list);
    }

    (HabitScheduleKind::Daily, 7, Vec::new())
}

fn schedule_spec_variant(habit: &StoredHabit) -> Variant {
    let mut spec = VariantMap::new();
    match habit.schedule_kind {
        HabitScheduleKind::Daily => {
            spec.insert("kind".into(), vtext("daily"));
        }
        HabitScheduleKind::EveryNDays => {
            spec.insert("kind".into(), vtext("everyNDays"));
            spec.insert(
                "interval".into(),
                Variant::Int(i64::from(habit.schedule_interval.unwrap_or(1).max(1))),
            );
        }
        HabitScheduleKind::Weekdays => {
            spec.insert("kind".into(), vtext("weekdays"));
            spec.insert(
                "interval".into(),
                Variant::Int(i64::from(habit.schedule_interval.unwrap_or(1).max(1))),
            );
            spec.insert(
                "weekdays".into(),
                Variant::List(
                    habit
                        .weekdays
                        .iter()
                        .map(|&d| Variant::Int(i64::from(d)))
                        .collect(),
                ),
            );
        }
        HabitScheduleKind::MonthDay => {
            spec.insert("kind".into(), vtext("monthDay"));
            spec.insert(
                "interval".into(),
                Variant::Int(i64::from(habit.schedule_interval.unwrap_or(1).max(1))),
            );
            spec.insert(
                "monthDay".into(),
                Variant::Int(i64::from(habit.month_day.unwrap_or(0))),
            );
        }
        HabitScheduleKind::TimesPerWeek => {
            spec.insert("kind".into(), vtext("timesPerWeek"));
            spec.insert(
                "times".into(),
                Variant::Int(i64::from(habit.target_per_week.clamp(1, 7))),
            );
        }
        HabitScheduleKind::TimesPerPeriod => {
            spec.insert("kind".into(), vtext("timesPerPeriod"));
            let period = match habit.schedule_period.unwrap_or(HabitSchedulePeriod::Month) {
                HabitSchedulePeriod::Week => "week",
                HabitSchedulePeriod::Month => "month",
                HabitSchedulePeriod::Year => "year",
            };
            spec.insert("period".into(), vtext(period));
            spec.insert(
                "interval".into(),
                Variant::Int(i64::from(habit.schedule_interval.unwrap_or(1).max(1))),
            );
            spec.insert(
                "times".into(),
                Variant::Int(i64::from(habit.schedule_times.unwrap_or(1).max(1))),
            );
        }
        HabitScheduleKind::Invalid => {
            spec.insert("kind".into(), vtext("invalid"));
        }
    }
    Variant::Map(spec)
}

fn habit_start_hint(habit: &StoredHabit, today: Date) -> Option<String> {
    if let Some(start) = habit.start_date.as_deref()
        && parse_iso_date(start).is_some()
    {
        return Some(start.to_string());
    }
    // Preserve host compatibility for habits whose earliest activity is a positive numeric value
    // without a corresponding mark date in completed/skipped/open/cleared.
    let earliest_value = habit
        .values_by_date
        .iter()
        .filter(|(_, v)| v.is_finite() && **v > 0.0)
        .find_map(|(s, _)| parse_iso_date(s));
    let val_date = earliest_value.filter(|&d| d <= today)?;
    let earliest_mark = [
        habit.completed_dates.iter().find_map(|s| parse_iso_date(s)),
        habit.skipped_dates.iter().find_map(|s| parse_iso_date(s)),
        habit.open_dates.iter().find_map(|s| parse_iso_date(s)),
        habit.cleared_dates.iter().find_map(|s| parse_iso_date(s)),
    ]
    .into_iter()
    .flatten()
    .min();
    match earliest_mark {
        Some(m) if m <= val_date => None,
        _ => Some(iso_date(val_date)),
    }
}

fn invalid_habit_entry(habit: &StoredHabit) -> HabitEntry {
    HabitEntry {
        id: habit.id.clone(),
        name: habit.name.clone(),
        target_per_week: 0,
        streak: 0,
        completed_today: false,
        last14_days: Vec::new(),
        schedule_kind: HabitScheduleKind::Invalid,
        weekdays: Vec::new(),
        schedule_interval: None,
        month_day: None,
        schedule_period: None,
        schedule_times: None,
        schedule_label: None,
        schedule_raw: habit.schedule_raw.clone(),
        kind: habit.kind,
        target_value: habit.target_value,
        unit: habit.unit.clone(),
        today_value: None,
        best_streak: 0,
        streak_unit: None,
        completion_rate_30d: 0,
        completion_rate: None,
        scheduled_dates: None,
        completed_dates: Vec::new(),
        skipped_dates: Vec::new(),
        values_by_date: BTreeMap::new(),
    }
}

fn project_habits_via_plugin(
    plugin: &ResolvedHabitsPlugin,
    habits: &[&StoredHabit],
    today: Date,
    language: UiLanguage,
    week_start: Weekday,
) -> Result<Vec<HabitEntry>, RpcError> {
    if habits.is_empty() {
        return Ok(Vec::new());
    }
    let today_iso = iso_date(today);
    let cutoff_365 = iso_date(add_days(today, -365).unwrap_or(today));
    let mut payload = Vec::with_capacity(habits.len());
    for habit in habits {
        let mut item = VariantMap::new();
        item.insert("id".into(), vtext(&habit.id));
        if habit.schedule_kind == HabitScheduleKind::Invalid {
            item.insert(
                "schedule".into(),
                vtext(habit.schedule_raw.as_deref().unwrap_or("")),
            );
        } else {
            item.insert("scheduleSpec".into(), schedule_spec_variant(habit));
        }
        if let Some(start) = habit_start_hint(habit, today) {
            item.insert("start".into(), vtext(start));
        }
        item.insert(
            "completedDates".into(),
            Variant::List(habit.completed_dates.iter().map(vtext).collect()),
        );
        item.insert(
            "skippedDates".into(),
            Variant::List(habit.skipped_dates.iter().map(vtext).collect()),
        );
        item.insert(
            "openDates".into(),
            Variant::List(habit.open_dates.iter().map(vtext).collect()),
        );
        item.insert(
            "clearedDates".into(),
            Variant::List(habit.cleared_dates.iter().map(vtext).collect()),
        );
        payload.push(Variant::Map(item));
    }

    let mut args = VariantMap::new();
    args.insert("date".into(), vtext(&today_iso));
    args.insert("lang".into(), vtext(lang_code(language)));
    args.insert(
        "weekStart".into(),
        Variant::Int(week_start.to_monday_one_offset() as i64),
    );
    args.insert("habits".into(), Variant::List(payload));

    let resp = run_habits_plugin_stateless(plugin, "stats", args, today, language, week_start)?;
    if resp.contains_key("error") {
        let msg = resp
            .get("message")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        return Err(RpcError::internal(if msg.is_empty() {
            "Habits plugin stats command failed".to_string()
        } else {
            msg
        }));
    }
    let stats_list = resp.get("habits").map(Variant::to_list).unwrap_or_default();

    let mut out = Vec::with_capacity(habits.len());
    for (habit, stats_val) in habits.iter().zip(stats_list) {
        if habit.schedule_kind == HabitScheduleKind::Invalid || !stats_val.get("valid").to_bool() {
            out.push(invalid_habit_entry(habit));
            continue;
        }
        let streak = stats_val.get("streak").to_i64().max(0) as u32;
        let best_streak = stats_val.get("bestStreak").to_i64().max(0) as u32;
        let streak_unit = match stats_val.get("streakUnit").to_qstring().as_str() {
            "days" => Some(HabitStreakUnit::Days),
            "times" => Some(HabitStreakUnit::Times),
            "weeks" => Some(HabitStreakUnit::Weeks),
            "months" => Some(HabitStreakUnit::Months),
            "years" => Some(HabitStreakUnit::Years),
            _ => None,
        };
        let completion_rate = {
            let v = stats_val.get("completionRate");
            v.is_number().then(|| v.to_i64().clamp(0, 100) as u32)
        };
        let completed_today = stats_val.get("completedToday").to_bool();
        let last14_days: Vec<bool> = stats_val
            .get("last14Days")
            .to_list()
            .into_iter()
            .map(|v| v.to_bool())
            .collect();
        let scheduled_dates = {
            let v = stats_val.get("scheduledDates");
            if v.is_null() {
                None
            } else {
                Some(
                    v.to_list()
                        .into_iter()
                        .map(|d| d.to_qstring())
                        .filter(|s| !s.is_empty())
                        .collect(),
                )
            }
        };
        let schedule_label = match habit.schedule_kind {
            HabitScheduleKind::Daily | HabitScheduleKind::TimesPerWeek => None,
            HabitScheduleKind::Weekdays if habit.schedule_interval.unwrap_or(1) <= 1 => None,
            _ => {
                let s = stats_val.get("scheduleLabel").to_qstring();
                (!s.is_empty()).then_some(s)
            }
        };
        let completed_dates: Vec<String> = habit
            .completed_dates
            .iter()
            .filter(|d| d.as_str() >= cutoff_365.as_str())
            .cloned()
            .collect();
        let skipped_dates: Vec<String> = habit
            .skipped_dates
            .iter()
            .filter(|d| d.as_str() >= cutoff_365.as_str() && !habit.completed_dates.contains(*d))
            .cloned()
            .collect();
        let values_by_date: BTreeMap<String, f64> = habit
            .values_by_date
            .iter()
            .filter(|(d, _)| d.as_str() >= cutoff_365.as_str())
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        let today_value = habit.values_by_date.get(&today_iso).copied();

        let target_per_week = match habit.schedule_kind {
            HabitScheduleKind::Daily | HabitScheduleKind::TimesPerWeek => {
                habit.target_per_week.clamp(1, 7)
            }
            HabitScheduleKind::Weekdays if habit.schedule_interval.unwrap_or(1) <= 1 => {
                habit.target_per_week.clamp(1, 7)
            }
            _ => 0,
        };

        out.push(HabitEntry {
            id: habit.id.clone(),
            name: habit.name.clone(),
            target_per_week,
            streak,
            completed_today,
            last14_days,
            schedule_kind: habit.schedule_kind,
            weekdays: habit.weekdays.clone(),
            schedule_interval: habit.schedule_interval,
            month_day: habit.month_day,
            schedule_period: habit.schedule_period,
            schedule_times: habit.schedule_times,
            schedule_label,
            schedule_raw: None,
            kind: habit.kind,
            target_value: habit.target_value,
            unit: habit.unit.clone(),
            today_value,
            best_streak,
            streak_unit,
            completion_rate_30d: completion_rate.unwrap_or(0),
            completion_rate,
            scheduled_dates,
            completed_dates,
            skipped_dates,
            values_by_date,
        });
    }
    if out.len() != habits.len() {
        return Err(RpcError::internal(format!(
            "Habits plugin returned {} entries for {} habits",
            out.len(),
            habits.len()
        )));
    }
    Ok(out)
}

fn project_habit_entry_checked(
    habit: &StoredHabit,
    today: Date,
    language: UiLanguage,
    week_start: Weekday,
) -> Result<HabitEntry, RpcError> {
    let plugin = resolve_builtin_habits_plugin()?;
    project_habits_via_plugin(&plugin, &[habit], today, language, week_start)?
        .into_iter()
        .next()
        .ok_or_else(|| RpcError::internal("Habits plugin returned no projected entry"))
}

#[cfg(test)]
fn project_habit_entry(
    habit: &StoredHabit,
    today: Date,
    language: UiLanguage,
    week_start: Weekday,
) -> HabitEntry {
    project_habit_entry_checked(habit, today, language, week_start).expect("nawyki stats command")
}

#[cfg(test)]
mod habit_schedule_tests {
    use super::*;

    #[test]
    fn parses_every_row_of_syntax_md_table_in_pl_en_and_de() {
        // Row 1: every (n-th) day from the start
        for daily in [
            "",
            "   ",
            "codziennie",
            "daily",
            "every day",
            "täglich",
            "tak",
            "yes",
        ] {
            assert_eq!(
                parse_habit_schedule(daily),
                ParsedHabitSchedule::daily(),
                "{daily:?}"
            );
        }
        assert_eq!(
            parse_habit_schedule("co 2 dni"),
            ParsedHabitSchedule::every_n_days(2)
        );
        assert_eq!(
            parse_habit_schedule("every 3 days"),
            ParsedHabitSchedule::every_n_days(3)
        );
        assert_eq!(
            parse_habit_schedule("alle 3 Tage"),
            ParsedHabitSchedule::every_n_days(3)
        );

        // Row 2: weekdays (every n-th week)
        assert_eq!(
            parse_habit_schedule("pn, śr, pt"),
            ParsedHabitSchedule::weekdays(vec![1, 3, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("poniedziałek i czwartek"),
            ParsedHabitSchedule::weekdays(vec![1, 4], 1)
        );
        assert_eq!(
            parse_habit_schedule("mon, fri"),
            ParsedHabitSchedule::weekdays(vec![1, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("w dni robocze"),
            ParsedHabitSchedule::weekdays(vec![1, 2, 3, 4, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("every weekday"),
            ParsedHabitSchedule::weekdays(vec![1, 2, 3, 4, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("werktags"),
            ParsedHabitSchedule::weekdays(vec![1, 2, 3, 4, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("co tydzień w poniedziałek, piątek"),
            ParsedHabitSchedule::weekdays(vec![1, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("every 2 weeks on Monday"),
            ParsedHabitSchedule::weekdays(vec![1], 2)
        );
        assert_eq!(
            parse_habit_schedule("Mo, Mi, Fr"),
            ParsedHabitSchedule::weekdays(vec![1, 3, 5], 1)
        );

        // Row 3: day of the month
        assert_eq!(
            parse_habit_schedule("co miesiąc 15."),
            ParsedHabitSchedule::month_day(15, 1)
        );
        assert_eq!(
            parse_habit_schedule("every month on the 15th"),
            ParsedHabitSchedule::month_day(15, 1)
        );
        assert_eq!(
            parse_habit_schedule("co miesiąc ostatniego"),
            ParsedHabitSchedule::month_day(0, 1)
        );
        assert_eq!(
            parse_habit_schedule("every month on the last"),
            ParsedHabitSchedule::month_day(0, 1)
        );
        assert_eq!(
            parse_habit_schedule("co 2 miesiące 31."),
            ParsedHabitSchedule::month_day(31, 2)
        );

        // Row 4: N times per week/month/year or block of n periods
        for three_wk in [
            "3 razy w tygodniu",
            "3x w tygodniu",
            "3/tydz",
            "3 dni w tygodniu",
            "3 times a week",
            "3x/week",
            "3-mal pro Woche",
        ] {
            assert_eq!(
                parse_habit_schedule(three_wk),
                ParsedHabitSchedule::times(3, HabitSchedulePeriod::Week, 1),
                "{three_wk:?}"
            );
        }
        assert_eq!(
            parse_habit_schedule("raz w miesiącu"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Month, 1)
        );
        assert_eq!(
            parse_habit_schedule("dwa razy w miesiącu"),
            ParsedHabitSchedule::times(2, HabitSchedulePeriod::Month, 1)
        );
        assert_eq!(
            parse_habit_schedule("twice a month"),
            ParsedHabitSchedule::times(2, HabitSchedulePeriod::Month, 1)
        );
        assert_eq!(
            parse_habit_schedule("einmal im Monat"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Month, 1)
        );
        assert_eq!(
            parse_habit_schedule("5 razy na 2 tygodnie"),
            ParsedHabitSchedule::times(5, HabitSchedulePeriod::Week, 2)
        );
        assert_eq!(
            parse_habit_schedule("5-mal in 2 Wochen"),
            ParsedHabitSchedule::times(5, HabitSchedulePeriod::Week, 2)
        );
        assert_eq!(
            parse_habit_schedule("co tydzień"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Week, 1)
        );
        assert_eq!(
            parse_habit_schedule("every week"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Week, 1)
        );
        assert_eq!(
            parse_habit_schedule("co miesiąc"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Month, 1)
        );
        assert_eq!(
            parse_habit_schedule("every year"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Year, 1)
        );

        // `when done` / `po wykonaniu` is ignored
        assert_eq!(
            parse_habit_schedule("co miesiąc 15. po wykonaniu"),
            ParsedHabitSchedule::month_day(15, 1)
        );
        assert_eq!(
            parse_habit_schedule("3 times a week when done"),
            ParsedHabitSchedule::times(3, HabitSchedulePeriod::Week, 1)
        );
    }

    #[test]
    fn rejects_unknown_and_impossible_schedules_without_defaulting_to_daily() {
        for bad in [
            "co drugi wtorek",
            "every other Tuesday",
            "8 razy w tygodniu",
            "8 times a week",
            "0 razy w tygodniu",
            "32 razy w miesiącu",
            "367 razy w roku",
            "every month on the 2nd Tuesday",
            "every 2 weekdays",
            "coś zupełnie nieznanego",
        ] {
            let parsed = parse_habit_schedule(bad);
            assert_eq!(
                parsed.schedule_kind,
                HabitScheduleKind::Invalid,
                "expected Invalid for {bad:?}, got {parsed:?}"
            );
            assert_eq!(parsed.target_per_week, 0, "{bad:?}");
            assert_eq!(parsed.schedule_raw.as_deref(), Some(bad), "{bad:?}");
        }
    }

    #[test]
    fn invalid_habit_projection_produces_no_statistics() {
        let mut completed = BTreeSet::new();
        completed.insert("2026-12-07".to_string());
        let habit = StoredHabit {
            id: "hab-bad".to_string(),
            name: "Zły nawyk".to_string(),
            target_per_week: 0,
            schedule_kind: HabitScheduleKind::Invalid,
            weekdays: Vec::new(),
            schedule_interval: None,
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_raw: Some("every other Tuesday".to_string()),
            start_date: None,
            schedule_edited: false,
            kind: HabitKind::Boolean,
            target_value: None,
            unit: None,
            completed_dates: completed,
            skipped_dates: BTreeSet::new(),
            open_dates: BTreeSet::new(),
            cleared_dates: BTreeSet::new(),
            journal_dates: BTreeSet::new(),
            values_by_date: BTreeMap::new(),
        };
        let entry = project_habit_entry(
            &habit,
            jiff::civil::date(2026, 12, 7),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(entry.schedule_kind, HabitScheduleKind::Invalid);
        assert_eq!(entry.schedule_raw.as_deref(), Some("every other Tuesday"));
        assert_eq!(entry.target_per_week, 0);
        assert_eq!(entry.streak, 0);
        assert_eq!(entry.best_streak, 0);
        assert_eq!(entry.completion_rate_30d, 0);
        assert!(!entry.completed_today);
        assert!(entry.last14_days.is_empty());
        assert!(entry.completed_dates.is_empty());
        assert!(entry.skipped_dates.is_empty());
    }

    #[test]
    fn monthly_day_and_interval_schedules_compute_due_days_and_labels() {
        // MonthDay(31) clamps to Feb 28 in non-leap 2026 and Feb 29 in leap 2028.
        let m31 = StoredHabit {
            id: "hab-m31".to_string(),
            name: "Rachunki".to_string(),
            target_per_week: 0,
            schedule_kind: HabitScheduleKind::MonthDay,
            weekdays: Vec::new(),
            schedule_interval: None,
            month_day: Some(31),
            schedule_period: None,
            schedule_times: None,
            schedule_raw: None,
            start_date: Some("2026-01-31".to_string()),
            schedule_edited: false,
            kind: HabitKind::Boolean,
            target_value: None,
            unit: None,
            completed_dates: BTreeSet::from(["2026-01-31".to_string(), "2026-02-28".to_string()]),
            skipped_dates: BTreeSet::new(),
            open_dates: BTreeSet::new(),
            cleared_dates: BTreeSet::new(),
            journal_dates: BTreeSet::new(),
            values_by_date: BTreeMap::new(),
        };
        let proj_pl = project_habit_entry(
            &m31,
            jiff::civil::date(2026, 2, 28),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(proj_pl.streak, 2);
        assert_eq!(
            proj_pl.scheduled_dates.as_deref(),
            Some(&["2026-01-31".to_string(), "2026-02-28".to_string()][..])
        );
        assert!(proj_pl.schedule_label.is_some());

        let proj_leap = project_habit_entry(
            &m31,
            jiff::civil::date(2028, 2, 29),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        let leap_dates = proj_leap.scheduled_dates.unwrap_or_default();
        assert!(leap_dates.iter().any(|d| d == "2028-02-29"));
        assert!(!leap_dates.iter().any(|d| d == "2028-02-28"));
    }

    #[test]
    fn trailing_period_in_recurrence_schedule_is_accepted() {
        assert_eq!(
            parse_habit_schedule("Codziennie."),
            ParsedHabitSchedule::daily()
        );
        assert_eq!(
            parse_habit_schedule("every day."),
            ParsedHabitSchedule::daily()
        );
        assert_eq!(
            parse_habit_schedule("co 2 dni."),
            ParsedHabitSchedule::every_n_days(2)
        );
        assert_eq!(
            parse_habit_schedule("co miesiąc 15."),
            ParsedHabitSchedule::month_day(15, 1)
        );
    }

    #[test]
    fn stats_count_from_start_ignore_off_days_and_handle_times_per_week() {
        let make = |parsed: ParsedHabitSchedule,
                    start: Option<&str>,
                    done: &[&str],
                    skipped: &[&str]| StoredHabit {
            id: "hab-test".to_string(),
            name: "Test".to_string(),
            target_per_week: parsed.target_per_week,
            schedule_kind: parsed.schedule_kind,
            weekdays: parsed.weekdays,
            schedule_interval: parsed.schedule_interval,
            month_day: parsed.month_day,
            schedule_period: parsed.schedule_period,
            schedule_times: parsed.schedule_times,
            schedule_raw: parsed.schedule_raw,
            start_date: start.map(ToOwned::to_owned),
            schedule_edited: false,
            kind: HabitKind::Boolean,
            target_value: None,
            unit: None,
            completed_dates: done.iter().map(|s| (*s).to_string()).collect(),
            skipped_dates: skipped.iter().map(|s| (*s).to_string()).collect(),
            open_dates: BTreeSet::new(),
            cleared_dates: BTreeSet::new(),
            journal_dates: BTreeSet::new(),
            values_by_date: BTreeMap::new(),
        };

        // Point 4a: `co 2 dni`, start 2026-12-18, done 18/20/22 on 2026-12-22 -> 100%, streak 3.
        let h_2d = make(
            parse_habit_schedule("co 2 dni"),
            Some("2026-12-18"),
            &["2026-12-18", "2026-12-20", "2026-12-22"],
            &[],
        );
        let p_2d = project_habit_entry(
            &h_2d,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(p_2d.streak, 3);
        assert_eq!(p_2d.best_streak, 3);
        assert_eq!(p_2d.streak_unit, Some(HabitStreakUnit::Times));
        assert_eq!(p_2d.completion_rate, Some(100));
        assert_eq!(p_2d.completion_rate_30d, 100);
        assert_eq!(
            p_2d.scheduled_dates.as_deref(),
            Some(
                &[
                    "2026-12-18".to_string(),
                    "2026-12-20".to_string(),
                    "2026-12-22".to_string(),
                    "2026-12-24".to_string(),
                    "2026-12-26".to_string(),
                    "2026-12-28".to_string(),
                    "2026-12-30".to_string(),
                ][..]
            )
        );

        // Point 4b: `co miesiąc 15.` done 13/14/15 Dec on 2026-12-22 -> streak 1 (off-days ignored).
        let h_m15 = make(
            parse_habit_schedule("co miesiąc 15."),
            None,
            &["2026-12-13", "2026-12-14", "2026-12-15"],
            &[],
        );
        let p_m15 = project_habit_entry(
            &h_m15,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(p_m15.streak, 1);
        assert_eq!(p_m15.best_streak, 1);
        assert_eq!(p_m15.streak_unit, Some(HabitStreakUnit::Times));
        assert_eq!(p_m15.completion_rate, Some(100));
        assert_eq!(p_m15.completion_rate_30d, 100);

        // Point 4c: `co 2 miesiące 1.` start 2026-09-01, done Sep 1 & Nov 1 on Dec 22 -> 100%, streak 2.
        let h_2m = make(
            parse_habit_schedule("co 2 miesiące 1."),
            Some("2026-09-01"),
            &["2026-09-01", "2026-11-01"],
            &[],
        );
        let p_2m = project_habit_entry(
            &h_2m,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(p_2m.streak, 2);
        assert_eq!(p_2m.best_streak, 2);
        assert_eq!(p_2m.streak_unit, Some(HabitStreakUnit::Times));
        assert_eq!(p_2m.completion_rate, Some(100));
        assert_eq!(p_2m.completion_rate_30d, 100);
        // December 2026 has NO due date for `co 2 miesiące 1.` anchored on Sep 1.
        assert_eq!(
            p_2m.scheduled_dates.as_deref(),
            Some(&["2026-09-01".to_string(), "2026-11-01".to_string()][..])
        );

        // Point 4d: No due date in the window -> `completion_rate: None` (not 0%).
        let h_no_due = make(
            parse_habit_schedule("co miesiąc 15."),
            Some("2026-12-16"),
            &[],
            &[],
        );
        let p_no_due = project_habit_entry(
            &h_no_due,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(p_no_due.completion_rate, None);
        assert_eq!(p_no_due.scheduled_dates.as_deref(), Some(&[][..]));

        // Point 5: `co tydzień` done 5 weeks running -> streak 5, 100%, unit = Weeks.
        let h_wk = make(
            parse_habit_schedule("co tydzień"),
            Some("2026-11-23"),
            &[
                "2026-11-25",
                "2026-12-02",
                "2026-12-09",
                "2026-12-16",
                "2026-12-22",
            ],
            &[],
        );
        let p_wk = project_habit_entry(
            &h_wk,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(p_wk.streak, 5);
        assert_eq!(p_wk.best_streak, 5);
        assert_eq!(p_wk.streak_unit, Some(HabitStreakUnit::Weeks));
        assert_eq!(p_wk.completion_rate, Some(100));
        assert_eq!(p_wk.completion_rate_30d, 100);
        assert_eq!(p_wk.scheduled_dates, None);
    }

    #[test]
    fn times_per_period_stats_cover_partial_periods_skips_year_turn_and_week_start() {
        let make = |parsed: ParsedHabitSchedule,
                    start: Option<&str>,
                    done: &[&str],
                    skipped: &[&str]| StoredHabit {
            id: "hab-tpp".to_string(),
            name: "Period".to_string(),
            target_per_week: parsed.target_per_week,
            schedule_kind: parsed.schedule_kind,
            weekdays: parsed.weekdays,
            schedule_interval: parsed.schedule_interval,
            month_day: parsed.month_day,
            schedule_period: parsed.schedule_period,
            schedule_times: parsed.schedule_times,
            schedule_raw: parsed.schedule_raw,
            start_date: start.map(ToOwned::to_owned),
            schedule_edited: false,
            kind: HabitKind::Boolean,
            target_value: None,
            unit: None,
            completed_dates: done.iter().map(|s| (*s).to_string()).collect(),
            skipped_dates: skipped.iter().map(|s| (*s).to_string()).collect(),
            open_dates: BTreeSet::new(),
            cleared_dates: BTreeSet::new(),
            journal_dates: BTreeSet::new(),
            values_by_date: BTreeMap::new(),
        };

        // 1. First partial week cut by start (Wed 2026-03-04): unmet partial week is not missed;
        //    met partial week counts toward streak and rate.
        let h_unmet_partial = make(
            parse_habit_schedule("2 times a week"),
            Some("2026-03-04"),
            &["2026-03-04", "2026-03-10", "2026-03-11"],
            &[],
        );
        let p = project_habit_entry(
            &h_unmet_partial,
            jiff::civil::date(2026, 3, 16),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(
            (p.streak, p.best_streak, p.completion_rate),
            (1, 1, Some(100))
        );
        assert_eq!(p.streak_unit, Some(HabitStreakUnit::Weeks));

        let h_met_partial = make(
            parse_habit_schedule("2 times a week"),
            Some("2026-03-04"),
            &["2026-03-04", "2026-03-06", "2026-03-10", "2026-03-11"],
            &[],
        );
        let p = project_habit_entry(
            &h_met_partial,
            jiff::civil::date(2026, 3, 16),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(
            (p.streak, p.best_streak, p.completion_rate),
            (2, 2, Some(100))
        );

        // 2. Skips lower the period target and excuse a period (never negative; excused keeps streak).
        let h_skips = make(
            parse_habit_schedule("2 razy w tygodniu"),
            Some("2026-03-02"),
            &["2026-03-02", "2026-03-23"],
            &[
                "2026-03-03", // week 1: 1 done + 1 skip -> target 1, met
                "2026-03-09",
                "2026-03-10", // week 2: 2 skips -> excused
                "2026-03-16",
                "2026-03-17",
                "2026-03-18", // week 3: 3 skips -> excused (never negative)
                "2026-03-30", // week 5 (current): pending
            ],
        );
        // On 2026-03-22 (end of week 3): week 1 met, weeks 2 & 3 excused -> streak 1, 100%.
        let p_w3 = project_habit_entry(
            &h_skips,
            jiff::civil::date(2026, 3, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(
            (p_w3.streak, p_w3.best_streak, p_w3.completion_rate),
            (1, 1, Some(100))
        );
        // On 2026-04-01 (week 5): week 4 had 1/2 -> missed -> streak 0, best 1, rate 50% (1/2).
        let p_w5 = project_habit_entry(
            &h_skips,
            jiff::civil::date(2026, 4, 1),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(
            (p_w5.streak, p_w5.best_streak, p_w5.completion_rate),
            (0, 1, Some(50))
        );

        // 3. Turn of the year & leap February (2027-12 -> 2028-01 -> 2028-02-29).
        let h_turn = make(
            parse_habit_schedule("once a month"),
            Some("2027-12-10"),
            &["2027-12-20", "2028-01-15", "2028-02-29"],
            &[],
        );
        let p_leap = project_habit_entry(
            &h_turn,
            jiff::civil::date(2028, 3, 1),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(
            (p_leap.streak, p_leap.best_streak, p_leap.completion_rate),
            (3, 3, Some(100))
        );
        assert_eq!(p_leap.streak_unit, Some(HabitStreakUnit::Months));

        // Yearly habit across year boundary.
        let h_yr = make(
            parse_habit_schedule("every year"),
            Some("2024-01-01"),
            &["2024-06-01", "2025-07-01"],
            &[],
        );
        let p_yr = project_habit_entry(
            &h_yr,
            jiff::civil::date(2026, 12, 16),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(
            (p_yr.streak, p_yr.best_streak, p_yr.completion_rate),
            (2, 2, Some(100))
        );
        assert_eq!(p_yr.streak_unit, Some(HabitStreakUnit::Years));

        // 4. Week start: Monday vs Sunday (Saturday 2026-03-07 and Sunday 2026-03-08).
        let h_ws = make(
            parse_habit_schedule("every week"),
            Some("2026-03-02"),
            &["2026-03-07", "2026-03-08"],
            &[],
        );
        // Monday weeks: Sat 03-07 and Sun 03-08 are in the SAME week -> streak 1.
        let p_mon = project_habit_entry(
            &h_ws,
            jiff::civil::date(2026, 3, 8),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(p_mon.streak, 1);
        // Sunday weeks: Sun 03-08 opens a NEW week -> streak 2.
        let p_sun = project_habit_entry(
            &h_ws,
            jiff::civil::date(2026, 3, 8),
            UiLanguage::En,
            Weekday::Sunday,
        );
        assert_eq!(p_sun.streak, 2);

        // 5. Future start -> zero streak, no completion rate.
        let h_future = make(
            parse_habit_schedule("once a month"),
            Some("2027-01-01"),
            &["2026-12-20"],
            &[],
        );
        let p_fut = project_habit_entry(
            &h_future,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(
            (p_fut.streak, p_fut.best_streak, p_fut.completion_rate),
            (0, 0, None)
        );
    }

    #[test]
    fn save_habits_store_writes_all_new_kinds_readable_by_0_53_0_struct() {
        use brulion_vault::MemFs;

        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "camelCase")]
        enum OldScheduleKind {
            Daily,
            TimesPerWeek,
            Weekdays,
        }

        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct OldStoredHabit {
            id: String,
            schedule_kind: OldScheduleKind,
        }

        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct OldStore {
            habits: Vec<OldStoredHabit>,
        }

        let kinds = [
            ("daily", parse_habit_schedule("codziennie")),
            ("everyNDays", parse_habit_schedule("co 3 dni")),
            ("timesPerWeek", parse_habit_schedule("3 razy w tygodniu")),
            ("weekdays", parse_habit_schedule("pn, śr, pt")),
            (
                "weekdays2w",
                parse_habit_schedule("every 2 weeks on Monday"),
            ),
            ("monthDay", parse_habit_schedule("co miesiąc 15.")),
            ("timesPerPeriod", parse_habit_schedule("raz w miesiącu")),
            ("invalid", parse_habit_schedule("every other Tuesday")),
        ];
        let store = HabitsStoreFile {
            kept: Kept::default(),
            habits: kinds
                .into_iter()
                .map(|(id, p)| StoredHabit {
                    id: id.to_string(),
                    name: id.to_string(),
                    target_per_week: p.target_per_week,
                    schedule_kind: p.schedule_kind,
                    weekdays: p.weekdays,
                    schedule_interval: p.schedule_interval,
                    month_day: p.month_day,
                    schedule_period: p.schedule_period,
                    schedule_times: p.schedule_times,
                    schedule_raw: p.schedule_raw,
                    start_date: None,
                    schedule_edited: false,
                    kind: HabitKind::Boolean,
                    target_value: None,
                    unit: None,
                    completed_dates: BTreeSet::from(["2026-12-01".to_string()]),
                    skipped_dates: BTreeSet::new(),
                    open_dates: BTreeSet::new(),
                    cleared_dates: BTreeSet::new(),
                    journal_dates: BTreeSet::new(),
                    values_by_date: BTreeMap::new(),
                })
                .map(Stored::from)
                .collect(),
            deleted_ids: BTreeSet::new(),
            unread_ids: Vec::new(),
        };

        let fs = MemFs::new();
        save_habits_store(&fs, "/vault", &store, UiLanguage::En).unwrap();
        let raw = fs
            .read("/vault/.brulion/habits.json", 1_000_000)
            .unwrap()
            .unwrap();
        let parsed: OldStore = serde_json::from_slice(&raw)
            .expect("0.53.0 3-variant enum must deserialize every saved habit");
        assert_eq!(parsed.habits.len(), 8);
        assert!(matches!(
            parsed.habits[0].schedule_kind,
            OldScheduleKind::Daily
        ));
        assert!(matches!(
            parsed.habits[1].schedule_kind,
            OldScheduleKind::Daily
        ));
        assert!(matches!(
            parsed.habits[2].schedule_kind,
            OldScheduleKind::TimesPerWeek
        ));
        assert!(matches!(
            parsed.habits[3].schedule_kind,
            OldScheduleKind::Weekdays
        ));
        assert!(matches!(
            parsed.habits[4].schedule_kind,
            OldScheduleKind::Weekdays
        ));
        assert!(matches!(
            parsed.habits[5].schedule_kind,
            OldScheduleKind::Daily
        ));
        assert!(matches!(
            parsed.habits[6].schedule_kind,
            OldScheduleKind::Daily
        ));
        assert!(matches!(
            parsed.habits[7].schedule_kind,
            OldScheduleKind::Daily
        ));
        assert_eq!(parsed.habits[7].id, "invalid");
    }

    #[test]
    fn clean_block_habit_name_strips_atx_headings_and_keeps_tags_and_signifiers() {
        assert_eq!(
            clean_block_habit_name("## Ćwiczenia żółć ##"),
            "Ćwiczenia żółć"
        );
        assert_eq!(clean_block_habit_name("###   Bieg   ###"), "Bieg");
        assert_eq!(clean_block_habit_name("#sport"), "#sport");
        assert_eq!(clean_block_habit_name("Leki #rano"), "Leki #rano");
        assert_eq!(clean_block_habit_name("Leki ⏫"), "Leki ⏫");
        assert_eq!(clean_block_habit_name("Joga %%ukryte%%"), "Joga %%ukryte%%");
        assert_eq!(clean_block_habit_name("##   ##"), "");
    }
}

#[cfg(test)]
mod fiszki_delegation_tests {
    use super::*;
    use std::time::Instant;

    fn open_vault_with(files: &[(&str, &[u8])]) -> (MemFs, Vault, VaultIndex) {
        let fs = MemFs::new();
        fs.mkdir_p("/vault");
        fs.mkdir_p("/state");
        for &(rel, bytes) in files {
            let abs = format!("/vault/{rel}");
            if let Some((parent, _)) = abs.rsplit_once('/') {
                fs.mkdir_p(parent);
            }
            assert!(fs.write_file(&abs, bytes, None), "write {abs}");
        }
        let clock = Arc::new(FiszkiFixedClock {
            now_ms: 1_797_246_000_000, // 2026-12-14T11:00:00Z
            time_zone: TimeZone::fixed(Offset::from_seconds(3600).unwrap()),
        });
        let mut vault = Vault::new("/vault", "/state", Arc::new(fs.clone()), clock);
        vault.open().expect("vault open");
        let index = build_index(&mut vault);
        (fs, vault, index)
    }

    fn read_file(fs: &MemFs, rel: &str) -> String {
        String::from_utf8(
            fs.read(&format!("/vault/{rel}"), 16 * 1024 * 1024)
                .unwrap()
                .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn due_grade_undo_exact_byte_round_trip_crlf_polish_log_tracked_and_logseq() {
        let note_crlf = "#fiszki\r\n\r\nżółw::turtle\r\n";
        let tracked = r##"{
    "items": [
        {"nextReview": 1796112000000, "ID": 8, "fileIndex": 0, "itemType": "card", "deckName": "fiszki", "timesReviewed": 2, "timesCorrect": 1, "errorStreak": 1,
         "data": {"dueAt": "2026-12-01T08:00:00.000Z", "stability": 2.5, "difficulty": 7.75, "state": 2, "scheduledDays": 3, "learningStep": 0, "reps": 2, "lapses": 1, "lastReviewAt": "2026-11-28T08:00:00.000Z", "cardId": "8", "scheduleStatus": "review", "własne": "zostaje"}}
    ],
    "trackedFiles": [
        {"path": "Nauka/Żółw.md", "items": {}, "tags": ["#fiszki"], "cardItems": [
            {"lineNo": 2, "cardTextHash": "000000", "itemIds": [8]}
        ]}
    ],
    "mtime": 1796000000000
}"##;
        let log_initial = "Powtórki fiszek: 2026-12.\n\n- 2026-12-01 09:00 dobrze · nowa · stara <!--00000001-->\n";
        let tracked_rel = ".obsidian/plugins/obsidian-spaced-repetition-recall/tracked_files.json";
        let (fs, mut vault, index) = open_vault_with(&[
            ("Nauka/Żółw.md", note_crlf.as_bytes()),
            (tracked_rel, tracked.as_bytes()),
            ("Fiszki/Powtórki 2026-12.md", log_initial.as_bytes()),
        ]);
        let now_local = jiff::civil::date(2026, 12, 14).at(12, 0, 0, 0);
        let now_utc_ms = 1_797_246_000_000;

        let due = build_flashcards_due(&mut vault, &index, now_local.date(), 3_600_000);
        assert_eq!(due.cards.len(), 1);
        let card_id = due.cards[0].id.clone();

        let FlashcardReviewOutcome {
            result: reviewed,
            unlocked_updates: unlocked,
        } = review_flashcard_with_undo(
            &mut vault,
            &index,
            &FlashcardReviewParams { card_id, rating: 3 },
            now_local,
            now_utc_ms,
            UiLanguage::Pl,
            &[],
        )
        .expect("review");
        assert!(unlocked.is_empty());
        assert!(!reviewed.undo_steps.is_empty());
        assert!(reviewed.next_interval_days >= 1);
        assert_ne!(read_file(&fs, "Nauka/Żółw.md"), note_crlf);
        assert_ne!(read_file(&fs, tracked_rel), tracked);
        assert_ne!(read_file(&fs, "Fiszki/Powtórki 2026-12.md"), log_initial);
        assert!(
            read_file(&fs, tracked_rel).contains("\"lastReviewAt\": \"2026-12-14T11:00:00.000Z\""),
            "tracked_files.json must record UTC timestamp matching Warsaw +01:00"
        );

        let undone = undo_flashcard_review(
            &mut vault,
            &index,
            &reviewed.undo_steps,
            now_local,
            now_utc_ms,
            UiLanguage::Pl,
        )
        .expect("undo");
        assert!(undone.undone);
        assert!(undone.steps_undone >= 2);
        assert_eq!(read_file(&fs, "Nauka/Żółw.md"), note_crlf);
        assert_eq!(read_file(&fs, tracked_rel), tracked);
        assert_eq!(read_file(&fs, "Fiszki/Powtórki 2026-12.md"), log_initial);
    }

    #[test]
    fn non_utf8_log_fallback_records_and_undoes_without_touching_log_bytes() {
        let cp1250: &[u8] = b"---\r\nstatus: open\r\n---\r\n- \xaf\xf3\xb3w\r\n";
        let (fs, mut vault, index) = open_vault_with(&[
            ("Slowka.md", b"#fiszki\n\nkot::cat\n"),
            ("Fiszki/Powtórki 2026-12.md", cp1250),
        ]);
        let now_local = jiff::civil::date(2026, 12, 14).at(12, 0, 0, 0);
        let now_utc_ms = 1_797_246_000_000;
        let due = build_flashcards_due(&mut vault, &index, now_local.date(), 3_600_000);
        let card_id = due.cards[0].id.clone();

        let FlashcardReviewOutcome {
            result: reviewed, ..
        } = review_flashcard_with_undo(
            &mut vault,
            &index,
            &FlashcardReviewParams { card_id, rating: 4 },
            now_local,
            now_utc_ms,
            UiLanguage::Pl,
            &[],
        )
        .expect("review with cp1250 log");
        assert_eq!(
            fs.read("/vault/Fiszki/Powtórki 2026-12.md", 1024)
                .unwrap()
                .as_deref(),
            Some(cp1250)
        );
        let stats = build_flashcards_stats(&mut vault, &index, now_local.date(), 3_600_000);
        assert_eq!(stats.reviewed_today, 1);

        let undone = undo_flashcard_review(
            &mut vault,
            &index,
            &reviewed.undo_steps,
            now_local,
            now_utc_ms,
            UiLanguage::Pl,
        )
        .expect("undo with cp1250 log");
        assert!(undone.undone);
        assert_eq!(
            fs.read("/vault/Fiszki/Powtórki 2026-12.md", 1024)
                .unwrap()
                .as_deref(),
            Some(cp1250)
        );
        let stats_after = build_flashcards_stats(&mut vault, &index, now_local.date(), 3_600_000);
        assert_eq!(stats_after.reviewed_today, 0);
    }

    #[test]
    fn unlocked_mdenc_overlay_keeps_plaintext_in_memory_and_locked_mdenc_is_refused() {
        let enc_rel = "Tajne.mdenc";
        let plaintext = "#fiszki\n\nsekret ąćęłńóśźż::hasło\n";
        let (fs, mut vault, index) = open_vault_with(&[(enc_rel, b"CIPHERTEXT-BYTES")]);
        let now_local = jiff::civil::date(2026, 12, 14).at(12, 0, 0, 0);
        let now_utc_ms = 1_797_246_000_000;

        let (mem, root, state, _map) =
            build_fiszki_overlay_fs(&mut vault, None, &[(enc_rel, plaintext)]).unwrap();
        let due_args = build_fiszki_args(&vault, now_local, UiLanguage::Pl, None);
        let candidates = fiszki_plugin_candidates(
            vault.fs().as_ref(),
            vault.root_path(),
            &index,
            UiLanguage::Pl,
        )
        .unwrap();
        let due_out = run_fiszki_plugin(
            Arc::new(mem),
            &root,
            &state,
            &candidates,
            "due",
            due_args,
            now_local,
            now_utc_ms,
            TimeZone::UTC,
            UiLanguage::Pl,
        )
        .unwrap();
        let card_id = due_out.value["cards"][0]["id"].as_str().unwrap().to_owned();

        let FlashcardReviewOutcome {
            unlocked_updates: unlocked,
            ..
        } = review_flashcard_with_undo(
            &mut vault,
            &index,
            &FlashcardReviewParams { card_id, rating: 4 },
            now_local,
            now_utc_ms,
            UiLanguage::Pl,
            &[(enc_rel, plaintext)],
        )
        .expect("review unlocked mdenc");
        assert_eq!(unlocked.len(), 1);
        assert_eq!(unlocked[0].0, enc_rel);
        assert!(unlocked[0].1.contains("<!--SR:!fsrs,"));
        assert_eq!(
            fs.read("/vault/Tajne.mdenc", 1024).unwrap().as_deref(),
            Some(b"CIPHERTEXT-BYTES".as_slice())
        );
        assert!(!vault.exists("Tajne.md"));

        let err = apply_fiszki_dry_writes(
            &mut vault,
            &[DryWrite {
                path: enc_rel.to_owned(),
                before: String::new(),
                after: plaintext.to_owned(),
                existed: true,
            }],
            &HashMap::new(),
            UiLanguage::Pl,
        )
        .err()
        .expect("writing locked .mdenc must fail");
        assert!(
            err.code == "note_locked"
                || err.message.to_lowercase().contains("zaszyfr")
                || err.message.to_lowercase().contains("encrypt"),
            "unexpected error: {err:?}"
        );
    }

    #[test]
    fn bench_5000_card_deck_due_and_grade() {
        let mut files: Vec<(String, Vec<u8>)> = Vec::with_capacity(50);
        for f in 0..50 {
            let mut text = String::from("#fiszki/bench\n\n");
            for i in 0..100 {
                text.push_str(&format!("pytanie_{f}_{i}::odpowiedź_{f}_{i} ąćę\n"));
            }
            files.push((format!("Bench/Deck_{f:02}.md"), text.into_bytes()));
        }
        let refs: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(p, b)| (p.as_str(), b.as_slice()))
            .collect();
        let (_fs, mut vault, index) = open_vault_with(&refs);
        let now_local = jiff::civil::date(2026, 12, 14).at(12, 0, 0, 0);
        let now_utc_ms = 1_797_246_000_000;

        let t_cold = Instant::now();
        let due_cold = build_flashcards_due(&mut vault, &index, now_local.date(), 3_600_000);
        let cold_ms = t_cold.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(due_cold.cards.len(), 20);

        let t_due = Instant::now();
        let due_warm = build_flashcards_due(&mut vault, &index, now_local.date(), 3_600_000);
        let due_ms = t_due.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(due_warm.cards.len(), 20);

        let card_id = due_warm.cards[0].id.clone();
        let t_grade = Instant::now();
        let _res = review_flashcard(
            &mut vault,
            &index,
            &FlashcardReviewParams { card_id, rating: 4 },
            now_local,
            now_utc_ms,
            UiLanguage::Pl,
        )
        .expect("grade 1 card");
        let grade_ms = t_grade.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "BENCH_5000_CARDS_DEBUG: cold_due={cold_ms:.1}ms warm_due={due_ms:.1}ms grade={grade_ms:.1}ms"
        );
    }
}
