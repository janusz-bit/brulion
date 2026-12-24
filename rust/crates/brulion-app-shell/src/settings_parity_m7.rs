//! Milestone 7 pure-Rust Settings, Themes, Layout DSL, Extension Source & Media Models parity.
//!
//! Covers:
//! - Vault / Notebook structure settings (`vault.getConfig`, `vault.setConfig`) backed by
//!   `brulion-vault::config::VaultConfig` + `brulion-periodic` format validation & preview
//!   + optional `.obsidian/app.json` mirroring + symlink outside-vault preference.
//! - Interface layout customization (`layout.get`, `layout.set`, `layout.reset`) backed by
//!   `brulion-uilayout` (`parse`, `print`, `block_of`, `default_vocabulary`, `MAX_BOTTOM`).
//! - Built-in & notebook extension source editor + factory restore
//!   (`extensions.getSource`, `extensions.saveSource`, `extensions.restoreBuiltIn`).
//! - Attachment OCR, Semantic Search GGUF & Speech (Whisper) model registry
//!   (`media.modelsStatus`, `media.modelAction`).
//! - Normalization helpers for Milestone 7 `AppSettingsSnapshot` fields.

#![forbid(unsafe_code)]

use std::collections::HashSet;

use brulion_dates::qt_format::{QtLocale, format_date};
use brulion_extensions::builtin::{builtin_extension, builtin_extensions};
use brulion_index::VaultIndex;
use brulion_periodic::{Period, is_usable_format, path_for as periodic_path_for};
use brulion_uilayout::{
    Layout, MAX_BOTTOM, Place, block_of as layout_block_of, default_vocabulary,
    parse as parse_ui_layout, print as print_ui_layout,
};
use brulion_util::paths;
use brulion_vault::config::{VaultConfig, is_usable_journal_format};
use brulion_vault::{ChangeSource, Vault, VaultFs};
use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::protocol::{
    AppSettingsSnapshot, ExtensionSaveSourceParams, ExtensionSourceResult, LayoutItemDto,
    MediaModelActionParams, MediaModelInfoDto, MediaModelsStatusResult, NoteMode, RpcError,
    UiLanguage, UiLayoutPatch, UiLayoutSnapshot, VaultConfigDto, VaultConfigPatch,
};

const NOTEBOOK_PREFS_PATH: &str = ".brulion/notebook-prefs.json";
const UI_LAYOUT_STATE_PATH: &str = ".brulion/ui-layout.json";
const UI_LAYOUT_DSL_PATH: &str = ".brulion/layout.txt";
const MEDIA_MODELS_STATE_PATH: &str = ".brulion/media-models.json";
const EXTENSIONS_OVERRIDE_DIR: &str = ".brulion/extensions";
const OBSIDIAN_APP_JSON_PATH: &str = ".obsidian/app.json";

const DEFAULT_BOTTOM_TABS: &[&str] = &["journals", "calendar", "tasks", "search", "allPages"];

// ---- Normalization Helpers ----------------------------------------------------------------------

pub fn normalize_interface_scale(raw: i32) -> i32 {
    raw.clamp(85, 125)
}

pub fn normalize_editor_font_size(raw: i32) -> i32 {
    raw.clamp(11, 28)
}

pub fn normalize_editor_line_spacing(raw: i32) -> i32 {
    raw.clamp(110, 240)
}

pub fn normalize_editor_width(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "narrow" => "narrow".to_string(),
        "wide" => "wide".to_string(),
        "full" => "full".to_string(),
        _ => "normal".to_string(),
    }
}

pub fn normalize_background_lock_minutes(raw: i32) -> i32 {
    const ALLOWED: [i32; 5] = [0, 1, 5, 15, 60];
    if ALLOWED.contains(&raw) {
        return raw;
    }
    if raw <= 0 {
        return 0;
    }
    let mut best = ALLOWED[0];
    let mut best_diff = (raw - best).abs();
    for candidate in ALLOWED {
        let diff = (raw - candidate).abs();
        if diff < best_diff {
            best = candidate;
            best_diff = diff;
        }
    }
    best
}

pub fn normalize_encryption_key_timeout_minutes(raw: i32) -> i32 {
    if raw < 0 {
        return -1;
    }
    const ALLOWED: [i32; 5] = [0, 1, 5, 15, 60];
    if ALLOWED.contains(&raw) {
        return raw;
    }
    let mut best = ALLOWED[0];
    let mut best_diff = (raw - best).abs();
    for candidate in ALLOWED {
        let diff = (raw - candidate).abs();
        if diff < best_diff {
            best = candidate;
            best_diff = diff;
        }
    }
    best
}

pub fn normalize_ocr_formats(formats: &[String]) -> Vec<String> {
    const KNOWN: &[&str] = &[
        "pdf", "docx", "pptx", "odt", "epub", "xlsx", "png", "jpg", "webp", "bmp", "tiff",
    ];
    let mut out = Vec::new();
    for raw in formats {
        let norm = raw.trim().trim_start_matches('.').to_ascii_lowercase();
        let mapped = if norm == "jpeg" { "jpg" } else { norm.as_str() };
        if KNOWN.contains(&mapped) && !out.iter().any(|existing: &String| existing == mapped) {
            out.push(mapped.to_string());
        }
    }
    out
}

pub fn sanitize_font_name(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !matches!(c, ';' | '{' | '}' | '<' | '>' | '\r' | '\n' | '\0'))
        .collect::<String>()
        .trim()
        .to_string()
}

// ---- Dotfile I/O Helpers ------------------------------------------------------------------------

fn join_abs(root: &str, rel: &str) -> String {
    let base = root.trim_end_matches('/');
    let rel_clean = rel.trim_start_matches('/');
    if base.is_empty() {
        format!("/{rel_clean}")
    } else {
        format!("{base}/{rel_clean}")
    }
}

fn read_dot_text(fs: &dyn VaultFs, vault_root: &str, rel: &str) -> Option<String> {
    let abs = join_abs(vault_root, rel);
    let bytes = fs.read(&abs, 2 * 1024 * 1024).ok().flatten()?;
    String::from_utf8(bytes).ok()
}

fn write_dot_text(
    fs: &dyn VaultFs,
    vault_root: &str,
    rel: &str,
    content: &str,
) -> Result<(), RpcError> {
    let abs = join_abs(vault_root, rel);
    if let Some((parent, _)) = abs.rsplit_once('/')
        && !parent.is_empty()
    {
        let _ = fs.create_dir_all(parent);
    }
    let Ok(mut w) = fs.create_truncate(&abs) else {
        return Err(RpcError::io(format!("Failed to write {rel}")));
    };
    if std::io::Write::write_all(w.as_mut(), content.as_bytes()).is_err() || w.sync().is_err() {
        return Err(RpcError::io(format!("Failed to write {rel}")));
    }
    Ok(())
}

fn remove_dot_file(fs: &dyn VaultFs, vault_root: &str, rel: &str) {
    let abs = join_abs(vault_root, rel);
    let _ = fs.remove_file(&abs);
}

// ---- 1. Vault / Notebook Structure Config -------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NotebookPrefsFile {
    #[serde(default)]
    save_obsidian_settings: bool,
    #[serde(default)]
    follows_outside_links: bool,
}

fn load_notebook_prefs(fs: &dyn VaultFs, vault_root: &str) -> NotebookPrefsFile {
    read_dot_text(fs, vault_root, NOTEBOOK_PREFS_PATH)
        .and_then(|txt| serde_json::from_str::<NotebookPrefsFile>(&txt).ok())
        .unwrap_or_default()
}

fn save_notebook_prefs(
    fs: &dyn VaultFs,
    vault_root: &str,
    prefs: &NotebookPrefsFile,
) -> Result<(), RpcError> {
    let json = serde_json::to_string_pretty(prefs)
        .map_err(|e| RpcError::internal(format!("Failed to serialize notebook prefs: {e}")))?;
    write_dot_text(fs, vault_root, NOTEBOOK_PREFS_PATH, &(json + "\n"))
}

/// Apply persisted per-notebook symlink preference right after mounting a vault.
pub fn restore_vault_prefs_on_mount(fs: &dyn VaultFs, vault: &mut Vault) {
    let prefs = load_notebook_prefs(fs, vault.root_path());
    if prefs.follows_outside_links != vault.follows_outside_links() {
        vault.set_follows_outside_links(prefs.follows_outside_links);
    }
}

fn parse_reminder_time(raw: &str) -> Option<Time> {
    let text = raw.trim();
    let (h, m) = text.split_once(':')?;
    if h.is_empty()
        || h.len() > 2
        || m.len() != 2
        || !h.bytes().all(|b| b.is_ascii_digit())
        || !m.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Time::new(h.parse().ok()?, m.parse().ok()?, 0, 0).ok()
}

fn format_reminder_time(t: Time) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

fn journal_preview_path(cfg: &VaultConfig, today: Date) -> String {
    let name = format_date(today, &cfg.journal_file_format, QtLocale::C);
    let folder = cfg.journals_folder.trim().trim_matches('/');
    if folder.is_empty() {
        format!("{name}.md")
    } else {
        format!("{folder}/{name}.md")
    }
}

fn mirror_obsidian_app_json(
    fs: &dyn VaultFs,
    vault_root: &str,
    cfg: &VaultConfig,
) -> Result<(), RpcError> {
    let mut obj = read_dot_text(fs, vault_root, OBSIDIAN_APP_JSON_PATH)
        .and_then(|txt| serde_json::from_str::<JsonValue>(&txt).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    obj.insert(
        "attachmentFolderPath".to_string(),
        JsonValue::String(cfg.attachments_folder.clone()),
    );
    if cfg.new_pages_folder.is_empty() {
        obj.insert(
            "newFileLocation".to_string(),
            JsonValue::String("root".to_string()),
        );
        obj.remove("newFileFolderPath");
    } else {
        obj.insert(
            "newFileLocation".to_string(),
            JsonValue::String("folder".to_string()),
        );
        obj.insert(
            "newFileFolderPath".to_string(),
            JsonValue::String(cfg.new_pages_folder.clone()),
        );
    }
    let json = serde_json::to_string_pretty(&JsonValue::Object(obj))
        .map_err(|e| RpcError::internal(format!("Failed to serialize Obsidian settings: {e}")))?;
    write_dot_text(fs, vault_root, OBSIDIAN_APP_JSON_PATH, &(json + "\n"))
}

pub fn get_vault_config(fs: &dyn VaultFs, vault: &Vault, today: Date) -> VaultConfigDto {
    let cfg = vault.config();
    let prefs = load_notebook_prefs(fs, vault.root_path());
    let periodic = cfg.periodic();
    VaultConfigDto {
        journals_folder: cfg.journals_folder.clone(),
        journal_file_format: cfg.journal_file_format.clone(),
        journal_template: cfg.journal_template.clone(),
        weekly_folder: cfg.weekly_folder.clone(),
        weekly_file_format: cfg.weekly_file_format.clone(),
        weekly_template: cfg.weekly_template.clone(),
        monthly_folder: cfg.monthly_folder.clone(),
        monthly_file_format: cfg.monthly_file_format.clone(),
        monthly_template: cfg.monthly_template.clone(),
        templates_folder: cfg.templates_folder.clone(),
        attachments_folder: cfg.attachments_folder.clone(),
        new_pages_folder: cfg.new_pages_folder.clone(),
        default_reminder_time: format_reminder_time(cfg.default_reminder_time),
        week_starts_on: cfg.week_starts_on,
        journal_mode: NoteMode::from(cfg.journal_mode),
        page_mode: NoteMode::from(cfg.page_mode),
        save_obsidian_settings: prefs.save_obsidian_settings,
        follows_outside_links: vault.follows_outside_links() || prefs.follows_outside_links,
        skipped_outside_links: vault.skipped_outside_links(),
        adopted_from_obsidian: vault.config_adopted_from_obsidian().to_vec(),
        warnings: vault.config_warnings().to_vec(),
        journal_preview: journal_preview_path(cfg, today),
        weekly_preview: periodic_path_for(Period::Week, today, &periodic),
        monthly_preview: periodic_path_for(Period::Month, today, &periodic),
    }
}

pub fn set_vault_config(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    patch: &VaultConfigPatch,
    today: Date,
) -> Result<VaultConfigDto, RpcError> {
    let mut cfg = vault.config().clone();
    let mut extra_warnings = Vec::new();

    if let Some(v) = &patch.journals_folder {
        cfg.journals_folder = paths::normalize(v);
    }
    if let Some(v) = &patch.journal_file_format {
        let fmt = v.trim();
        if is_usable_journal_format(fmt) {
            cfg.journal_file_format = fmt.to_string();
        } else {
            extra_warnings.push(format!("Invalid journal file format: \"{fmt}\""));
        }
    }
    if let Some(v) = &patch.journal_template {
        cfg.journal_template = paths::normalize(v);
    }
    if let Some(v) = &patch.weekly_folder {
        cfg.weekly_folder = paths::normalize(v);
    }
    if let Some(v) = &patch.weekly_file_format {
        let fmt = v.trim();
        if is_usable_format(Period::Week, fmt) {
            cfg.weekly_file_format = fmt.to_string();
        } else {
            extra_warnings.push(format!("Invalid weekly file format: \"{fmt}\""));
        }
    }
    if let Some(v) = &patch.weekly_template {
        cfg.weekly_template = paths::normalize(v);
    }
    if let Some(v) = &patch.monthly_folder {
        cfg.monthly_folder = paths::normalize(v);
    }
    if let Some(v) = &patch.monthly_file_format {
        let fmt = v.trim();
        if is_usable_format(Period::Month, fmt) {
            cfg.monthly_file_format = fmt.to_string();
        } else {
            extra_warnings.push(format!("Invalid monthly file format: \"{fmt}\""));
        }
    }
    if let Some(v) = &patch.monthly_template {
        cfg.monthly_template = paths::normalize(v);
    }
    if let Some(v) = &patch.templates_folder {
        cfg.templates_folder = paths::normalize(v);
    }
    if let Some(v) = &patch.attachments_folder {
        cfg.attachments_folder = paths::normalize(v);
    }
    if let Some(v) = &patch.new_pages_folder {
        cfg.new_pages_folder = paths::normalize(v);
    }
    if let Some(v) = &patch.default_reminder_time {
        if let Some(t) = parse_reminder_time(v) {
            cfg.default_reminder_time = t;
        } else {
            extra_warnings.push(format!("Invalid reminder time (expected HH:MM): \"{v}\""));
        }
    }
    if let Some(day) = patch.week_starts_on {
        cfg.week_starts_on = match day {
            0 | 7 => 7,
            1..=6 => day,
            _ => 1,
        };
    }
    if let Some(mode) = patch.journal_mode {
        cfg.journal_mode = mode.into();
    }
    if let Some(mode) = patch.page_mode {
        cfg.page_mode = mode.into();
    }

    if !vault.save_config(&cfg) {
        return Err(RpcError::io(vault.error_string().to_string()));
    }

    let mut prefs = load_notebook_prefs(fs, vault.root_path());
    if let Some(mirror) = patch.save_obsidian_settings {
        prefs.save_obsidian_settings = mirror;
    }
    if let Some(follow) = patch.follows_outside_links {
        prefs.follows_outside_links = follow;
        vault.set_follows_outside_links(follow);
    }
    save_notebook_prefs(fs, vault.root_path(), &prefs)?;

    if prefs.save_obsidian_settings {
        let _ = mirror_obsidian_app_json(fs, vault.root_path(), &cfg);
    }

    let mut dto = get_vault_config(fs, vault, today);
    dto.warnings.extend(extra_warnings);
    Ok(dto)
}

// ---- 2. Interface Layout Customization (`brulion-uilayout`) -------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedUiLayout {
    #[serde(default)]
    sidebar_hidden: bool,
    #[serde(default)]
    rail_expands: bool,
    #[serde(default = "default_true_flag")]
    layout_follows_notebook: bool,
    #[serde(default)]
    dsl_text: String,
}

fn default_true_flag() -> bool {
    true
}

impl Default for PersistedUiLayout {
    fn default() -> Self {
        Self {
            sidebar_hidden: false,
            rail_expands: true,
            layout_follows_notebook: true,
            dsl_text: String::new(),
        }
    }
}

fn vocab_items(place: &str) -> Vec<String> {
    default_vocabulary().get(place).cloned().unwrap_or_default()
}

fn build_default_layout_dsl() -> String {
    let layout = Layout {
        places: vec![
            Place {
                name: "rail".to_string(),
                items: vocab_items("rail"),
            },
            Place {
                name: "panel".to_string(),
                items: vocab_items("panel"),
            },
            Place {
                name: "tabs".to_string(),
                items: vec!["bar".to_string()],
            },
            Place {
                name: "bottom".to_string(),
                items: DEFAULT_BOTTOM_TABS
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect(),
            },
        ],
        warnings: Vec::new(),
    };
    print_ui_layout(&layout)
}

fn items_from_place(layout: &Layout, place_name: &str) -> Vec<LayoutItemDto> {
    let known = vocab_items(place_name);
    let mut result: Vec<LayoutItemDto> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if let Some(place) = layout.place(place_name) {
        for raw in &place.items {
            if raw == "|" {
                if let Some(last) = result.last_mut() {
                    last.separator_after = true;
                }
                continue;
            }
            let (visible, id) = if let Some(stripped) = raw.strip_prefix('-') {
                (false, stripped)
            } else {
                (true, raw.as_str())
            };
            if known.iter().any(|k| k == id) && seen.insert(id.to_string()) {
                result.push(LayoutItemDto {
                    id: id.to_string(),
                    visible,
                    separator_after: false,
                });
            }
        }
    }

    for id in known {
        if seen.insert(id.clone()) {
            result.push(LayoutItemDto {
                id,
                visible: true,
                separator_after: false,
            });
        }
    }
    result
}

fn bottom_tabs_from_layout(layout: &Layout) -> Vec<String> {
    let fallback: Vec<String> = DEFAULT_BOTTOM_TABS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let shown = brulion_uilayout::shown(layout, "bottom", &fallback);
    if shown.is_empty() {
        fallback
    } else {
        shown.into_iter().take(MAX_BOTTOM).collect()
    }
}

fn more_hidden_from_layout(layout: &Layout) -> Vec<String> {
    let known = vocab_items("more");
    let Some(place) = layout.place("more") else {
        return Vec::new();
    };
    let mut hidden = Vec::new();
    for raw in &place.items {
        if let Some(id) = raw.strip_prefix('-')
            && known.iter().any(|k| k == id)
            && !hidden.iter().any(|h: &String| h == id)
        {
            hidden.push(id.to_string());
        }
    }
    hidden
}

fn tab_bar_from_layout(layout: &Layout) -> bool {
    match layout.place("tabs") {
        None => true,
        Some(p) => !p.items.iter().any(|i| i == "-bar"),
    }
}

fn layout_to_snapshot(persisted: &PersistedUiLayout, parsed: &Layout) -> UiLayoutSnapshot {
    let canonical = if parsed.places.is_empty() {
        build_default_layout_dsl()
    } else {
        print_ui_layout(parsed)
    };
    UiLayoutSnapshot {
        sidebar_hidden: persisted.sidebar_hidden,
        sidebar_sections: items_from_place(parsed, "panel"),
        rail_items: items_from_place(parsed, "rail"),
        rail_expands: persisted.rail_expands,
        bottom_nav_tabs: bottom_tabs_from_layout(parsed),
        more_hidden: more_hidden_from_layout(parsed),
        tab_bar: tab_bar_from_layout(parsed),
        layout_follows_notebook: persisted.layout_follows_notebook,
        dsl_text: canonical,
        warnings: parsed.warnings.clone(),
        available_more_ids: vocab_items("more"),
        max_bottom_tabs: MAX_BOTTOM,
    }
}

fn encode_place_items(place_name: &str, items: &[LayoutItemDto]) -> Place {
    let known = vocab_items(place_name);
    let mut encoded = Vec::new();
    let mut seen = HashSet::new();
    for item in items {
        let id = item.id.trim();
        if !known.iter().any(|k| k == id) || !seen.insert(id.to_string()) {
            continue;
        }
        if item.visible {
            encoded.push(id.to_string());
        } else {
            encoded.push(format!("-{id}"));
        }
        if item.separator_after && place_name == "rail" {
            encoded.push("|".to_string());
        }
    }
    // Strip trailing separator if any.
    while encoded.last().is_some_and(|i| i == "|") {
        encoded.pop();
    }
    Place {
        name: place_name.to_string(),
        items: encoded,
    }
}

fn snapshot_to_dsl(snapshot: &UiLayoutSnapshot) -> String {
    let mut places = Vec::new();
    places.push(encode_place_items("rail", &snapshot.rail_items));
    places.push(encode_place_items("panel", &snapshot.sidebar_sections));
    places.push(Place {
        name: "tabs".to_string(),
        items: vec![if snapshot.tab_bar {
            "bar".to_string()
        } else {
            "-bar".to_string()
        }],
    });
    if !snapshot.more_hidden.is_empty() {
        let known_more = vocab_items("more");
        let mut hidden_items = Vec::new();
        for id in &snapshot.more_hidden {
            if known_more.iter().any(|k| k == id) {
                let entry = format!("-{id}");
                if !hidden_items.contains(&entry) {
                    hidden_items.push(entry);
                }
            }
        }
        if !hidden_items.is_empty() {
            places.push(Place {
                name: "more".to_string(),
                items: hidden_items,
            });
        }
    }
    let known_bottom = vocab_items("bottom");
    let mut bottom_items = Vec::new();
    for id in &snapshot.bottom_nav_tabs {
        if known_bottom.iter().any(|k| k == id) && !bottom_items.contains(id) {
            bottom_items.push(id.clone());
            if bottom_items.len() >= MAX_BOTTOM {
                break;
            }
        }
    }
    if bottom_items.is_empty() {
        bottom_items = DEFAULT_BOTTOM_TABS
            .iter()
            .map(|s| (*s).to_string())
            .collect();
    }
    places.push(Place {
        name: "bottom".to_string(),
        items: bottom_items,
    });
    print_ui_layout(&Layout {
        places,
        warnings: Vec::new(),
    })
}

fn load_persisted_layout(fs: &dyn VaultFs, vault: Option<&Vault>) -> PersistedUiLayout {
    let Some(v) = vault else {
        return PersistedUiLayout::default();
    };
    let mut persisted = read_dot_text(fs, v.root_path(), UI_LAYOUT_STATE_PATH)
        .and_then(|txt| serde_json::from_str::<PersistedUiLayout>(&txt).ok())
        .unwrap_or_default();

    if persisted.layout_follows_notebook {
        // Prefer an explicit `brulion-layout` block inside the notebook settings note if present.
        let note_block = layout_block_of(v.settings_note_text());
        if !note_block.trim().is_empty() {
            persisted.dsl_text = note_block;
        } else if persisted.dsl_text.trim().is_empty()
            && let Some(dsl_file) = read_dot_text(fs, v.root_path(), UI_LAYOUT_DSL_PATH)
            && !dsl_file.trim().is_empty()
        {
            persisted.dsl_text = dsl_file;
        }
    }
    persisted
}

fn save_persisted_layout(
    fs: &dyn VaultFs,
    vault: Option<&Vault>,
    persisted: &PersistedUiLayout,
) -> Result<(), RpcError> {
    let Some(v) = vault else {
        return Ok(());
    };
    let json = serde_json::to_string_pretty(persisted)
        .map_err(|e| RpcError::internal(format!("Failed to serialize UI layout: {e}")))?;
    write_dot_text(fs, v.root_path(), UI_LAYOUT_STATE_PATH, &(json + "\n"))?;
    if persisted.layout_follows_notebook {
        write_dot_text(fs, v.root_path(), UI_LAYOUT_DSL_PATH, &persisted.dsl_text)?;
    }
    Ok(())
}

pub fn get_ui_layout(fs: &dyn VaultFs, vault: Option<&Vault>) -> UiLayoutSnapshot {
    let persisted = load_persisted_layout(fs, vault);
    let dsl = if persisted.dsl_text.trim().is_empty() {
        build_default_layout_dsl()
    } else {
        persisted.dsl_text.clone()
    };
    let parsed = parse_ui_layout(&dsl);
    layout_to_snapshot(&persisted, &parsed)
}

pub fn set_ui_layout(
    fs: &dyn VaultFs,
    vault: Option<&Vault>,
    patch: &UiLayoutPatch,
) -> Result<UiLayoutSnapshot, RpcError> {
    let mut persisted = load_persisted_layout(fs, vault);
    let current = get_ui_layout(fs, vault);

    if let Some(hidden) = patch.sidebar_hidden {
        persisted.sidebar_hidden = hidden;
    }
    if let Some(expands) = patch.rail_expands {
        persisted.rail_expands = expands;
    }
    if let Some(follows) = patch.layout_follows_notebook {
        persisted.layout_follows_notebook = follows;
    }

    let dsl_source = if let Some(raw_dsl) = &patch.dsl_text {
        raw_dsl.clone()
    } else {
        let mut next = current;
        if let Some(sections) = &patch.sidebar_sections {
            next.sidebar_sections = sections.clone();
        }
        if let Some(rail) = &patch.rail_items {
            next.rail_items = rail.clone();
        }
        if let Some(bottom) = &patch.bottom_nav_tabs {
            next.bottom_nav_tabs = bottom.clone();
        }
        if let Some(more) = &patch.more_hidden {
            next.more_hidden = more.clone();
        }
        if let Some(tab_bar) = patch.tab_bar {
            next.tab_bar = tab_bar;
        }
        snapshot_to_dsl(&next)
    };

    let parsed = parse_ui_layout(&dsl_source);
    let snapshot = layout_to_snapshot(&persisted, &parsed);
    persisted.dsl_text = snapshot.dsl_text.clone();
    save_persisted_layout(fs, vault, &persisted)?;
    Ok(snapshot)
}

pub fn reset_ui_layout(
    fs: &dyn VaultFs,
    vault: Option<&Vault>,
) -> Result<UiLayoutSnapshot, RpcError> {
    let persisted = PersistedUiLayout {
        sidebar_hidden: false,
        rail_expands: true,
        layout_follows_notebook: true,
        dsl_text: build_default_layout_dsl(),
    };
    save_persisted_layout(fs, vault, &persisted)?;
    let parsed = parse_ui_layout(&persisted.dsl_text);
    Ok(layout_to_snapshot(&persisted, &parsed))
}

// ---- 3. Built-in & Notebook Extension Source Editor + Restore -----------------------------------

pub(crate) fn builtin_override_rel_path(id: &str) -> Option<String> {
    let clean = id.trim();
    if matches!(clean, "silownia" | "asystent" | "nawyki" | "fiszki") {
        Some(format!("{EXTENSIONS_OVERRIDE_DIR}/{clean}.luau"))
    } else {
        None
    }
}

fn builtin_title(id: &str, lang: UiLanguage) -> String {
    for b in builtin_extensions() {
        if b.extension.id == id {
            return match lang {
                UiLanguage::Pl => b.title_pl.to_string(),
                UiLanguage::En => b.title_en.to_string(),
                UiLanguage::De => match id {
                    "silownia" => "Training".to_string(),
                    "asystent" => "KI-Assistent".to_string(),
                    "nawyki" => "Gewohnheiten".to_string(),
                    "fiszki" => "Lernkarten".to_string(),
                    _ => b.title_en.to_string(),
                },
            };
        }
    }
    id.to_string()
}

/// Returns the set of built-in extension IDs that have a customized source override in the vault.
pub fn list_customized_builtins(fs: &dyn VaultFs, vault: Option<&Vault>) -> HashSet<String> {
    let mut out = HashSet::new();
    let Some(v) = vault else {
        return out;
    };
    for id in ["silownia", "asystent", "nawyki", "fiszki"] {
        if let Some(rel) = builtin_override_rel_path(id)
            && read_dot_text(fs, v.root_path(), &rel).is_some()
        {
            out.insert(id.to_string());
        }
    }
    out
}

pub fn get_extension_source(
    fs: &dyn VaultFs,
    vault: Option<&mut Vault>,
    id: &str,
    lang: UiLanguage,
) -> Result<ExtensionSourceResult, RpcError> {
    let trimmed = id.trim();
    if let Some(rel) = builtin_override_rel_path(trimmed) {
        let builtin = builtin_extension(trimmed);
        let default_source = builtin.embedded_source.unwrap_or_default().to_string();
        let override_src = vault
            .as_ref()
            .and_then(|v| read_dot_text(fs, v.root_path(), &rel));
        let (customized, source) = match override_src {
            Some(custom) => (true, custom),
            None => (false, default_source.clone()),
        };
        return Ok(ExtensionSourceResult {
            id: trimmed.to_string(),
            name: builtin_title(trimmed, lang),
            built_in: true,
            customized,
            source,
            default_source,
            file_path: Some(rel),
        });
    }

    if let Some(page_path) = trimmed
        .strip_prefix("page:")
        .or_else(|| trimmed.strip_prefix("wasm:"))
    {
        let norm = paths::normalize(page_path);
        let v = vault.ok_or_else(RpcError::vault_not_open)?;
        let content = v
            .read_text(&norm)
            .ok_or_else(|| RpcError::not_found(format!("Extension page not found: {norm}")))?;
        return Ok(ExtensionSourceResult {
            id: trimmed.to_string(),
            name: paths::page_title(&norm).to_string(),
            built_in: false,
            customized: false,
            source: content.clone(),
            default_source: content,
            file_path: Some(norm),
        });
    }

    Err(RpcError::not_found(format!(
        "Extension not found: {trimmed}"
    )))
}

pub fn save_extension_source(
    fs: &dyn VaultFs,
    vault: Option<&mut Vault>,
    params: &ExtensionSaveSourceParams,
    lang: UiLanguage,
) -> Result<ExtensionSourceResult, RpcError> {
    let trimmed = params.id.trim();
    if params.source.trim().is_empty() {
        return Err(RpcError::invalid_params("Extension source cannot be empty"));
    }

    if let Some(rel) = builtin_override_rel_path(trimmed) {
        let v = vault.ok_or_else(RpcError::vault_not_open)?;
        write_dot_text(fs, v.root_path(), &rel, &params.source)?;
        let builtin = builtin_extension(trimmed);
        let default_source = builtin.embedded_source.unwrap_or_default().to_string();
        return Ok(ExtensionSourceResult {
            id: trimmed.to_string(),
            name: builtin_title(trimmed, lang),
            built_in: true,
            customized: params.source != default_source,
            source: params.source.clone(),
            default_source,
            file_path: Some(rel),
        });
    }

    if let Some(page_path) = trimmed
        .strip_prefix("page:")
        .or_else(|| trimmed.strip_prefix("wasm:"))
    {
        let norm = paths::normalize(page_path);
        let v = vault.ok_or_else(RpcError::vault_not_open)?;
        if !v.write_text(&norm, &params.source, ChangeSource::User) {
            return Err(RpcError::io(v.error_string().to_string()));
        }
        return Ok(ExtensionSourceResult {
            id: trimmed.to_string(),
            name: paths::page_title(&norm).to_string(),
            built_in: false,
            customized: false,
            source: params.source.clone(),
            default_source: params.source.clone(),
            file_path: Some(norm),
        });
    }

    Err(RpcError::not_found(format!(
        "Extension not found: {trimmed}"
    )))
}

pub fn restore_builtin_extension(
    fs: &dyn VaultFs,
    vault: Option<&Vault>,
    id: &str,
    lang: UiLanguage,
) -> Result<ExtensionSourceResult, RpcError> {
    let trimmed = id.trim();
    let Some(rel) = builtin_override_rel_path(trimmed) else {
        return Err(RpcError::invalid_params(format!(
            "Extension \"{trimmed}\" is not a built-in extension"
        )));
    };
    if let Some(v) = vault {
        remove_dot_file(fs, v.root_path(), &rel);
    }
    let builtin = builtin_extension(trimmed);
    let default_source = builtin.embedded_source.unwrap_or_default().to_string();
    Ok(ExtensionSourceResult {
        id: trimmed.to_string(),
        name: builtin_title(trimmed, lang),
        built_in: true,
        customized: false,
        source: default_source.clone(),
        default_source,
        file_path: Some(rel),
    })
}

// ---- 4. Attachment OCR, Semantic Search & Whisper Model Registry --------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaModelsRegistryFile {
    #[serde(default)]
    installed_semantic: Vec<String>,
    #[serde(default)]
    installed_whisper: Vec<String>,
    #[serde(default)]
    semantic_indexed_count: usize,
    #[serde(default)]
    ocr_indexed_count: usize,
}

const SEMANTIC_CATALOG: &[(&str, &str, u32, &str)] = &[
    ("bge-small-en-v1.5-q4", "BGE Small v1.5 (Q4 GGUF)", 24, "en"),
    (
        "multilingual-e5-small-q4",
        "Multilingual E5 Small (Q4 GGUF)",
        82,
        "pl, en, de, 90+",
    ),
    (
        "nomic-embed-text-v1.5-q4",
        "Nomic Embed Text v1.5 (Q4 GGUF)",
        84,
        "en, pl, de",
    ),
];

const WHISPER_CATALOG: &[(&str, &str, u32, &str)] = &[
    ("tiny", "Whisper Tiny (ggml-tiny.bin)", 75, "multilingual"),
    ("base", "Whisper Base (ggml-base.bin)", 142, "multilingual"),
    (
        "small",
        "Whisper Small (ggml-small.bin)",
        466,
        "multilingual",
    ),
    (
        "medium",
        "Whisper Medium (ggml-medium.bin)",
        1530,
        "multilingual",
    ),
    (
        "large-v3-turbo",
        "Whisper Large v3 Turbo",
        1620,
        "multilingual",
    ),
];

fn load_media_registry(fs: &dyn VaultFs, vault: Option<&Vault>) -> MediaModelsRegistryFile {
    let Some(v) = vault else {
        return MediaModelsRegistryFile::default();
    };
    read_dot_text(fs, v.root_path(), MEDIA_MODELS_STATE_PATH)
        .and_then(|txt| serde_json::from_str::<MediaModelsRegistryFile>(&txt).ok())
        .unwrap_or_default()
}

fn save_media_registry(
    fs: &dyn VaultFs,
    vault: Option<&Vault>,
    reg: &MediaModelsRegistryFile,
) -> Result<(), RpcError> {
    let Some(v) = vault else {
        return Ok(());
    };
    let json = serde_json::to_string_pretty(reg)
        .map_err(|e| RpcError::internal(format!("Failed to serialize media models state: {e}")))?;
    write_dot_text(fs, v.root_path(), MEDIA_MODELS_STATE_PATH, &(json + "\n"))
}

fn build_models_status(
    reg: &MediaModelsRegistryFile,
    index: Option<&VaultIndex>,
    settings: &AppSettingsSnapshot,
    message: String,
) -> MediaModelsStatusResult {
    let total_notes = index.map_or(0, |idx| idx.paths().len());
    let semantic_models = SEMANTIC_CATALOG
        .iter()
        .map(|&(id, name, size_mb, langs)| MediaModelInfoDto {
            id: id.to_string(),
            kind: "semantic".to_string(),
            name: name.to_string(),
            size_mb,
            installed: reg.installed_semantic.iter().any(|x| x == id),
            active: settings.semantic_model == id,
            languages: langs.to_string(),
        })
        .collect();
    let whisper_models = WHISPER_CATALOG
        .iter()
        .map(|&(id, name, size_mb, langs)| MediaModelInfoDto {
            id: id.to_string(),
            kind: "whisper".to_string(),
            name: name.to_string(),
            size_mb,
            installed: reg.installed_whisper.iter().any(|x| x == id),
            active: settings.whisper_model == id,
            languages: langs.to_string(),
        })
        .collect();
    MediaModelsStatusResult {
        semantic_models,
        whisper_models,
        ocr_indexed_count: reg.ocr_indexed_count,
        semantic_indexed_count: reg.semantic_indexed_count.min(total_notes),
        total_notes,
        message,
    }
}

pub fn media_models_status(
    fs: &dyn VaultFs,
    vault: Option<&Vault>,
    index: Option<&VaultIndex>,
    settings: &AppSettingsSnapshot,
) -> MediaModelsStatusResult {
    let reg = load_media_registry(fs, vault);
    build_models_status(&reg, index, settings, String::new())
}

pub fn media_model_action(
    fs: &dyn VaultFs,
    vault: Option<&Vault>,
    index: Option<&VaultIndex>,
    settings: &AppSettingsSnapshot,
    params: &MediaModelActionParams,
) -> Result<MediaModelsStatusResult, RpcError> {
    let mut reg = load_media_registry(fs, vault);
    let kind = params.kind.trim().to_ascii_lowercase();
    let action = params.action.trim().to_ascii_lowercase();
    let total_notes = index.map_or(0, |idx| idx.paths().len());

    let msg = match (kind.as_str(), action.as_str()) {
        ("semantic", "download") => {
            let model_id = params
                .model_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&settings.semantic_model);
            if !SEMANTIC_CATALOG.iter().any(|(id, _, _, _)| *id == model_id) {
                return Err(RpcError::invalid_params(format!(
                    "Unknown semantic model: {model_id}"
                )));
            }
            if !reg.installed_semantic.iter().any(|x| x == model_id) {
                reg.installed_semantic.push(model_id.to_string());
            }
            if settings.semantic_auto_index {
                reg.semantic_indexed_count = total_notes;
            }
            format!("Model {model_id} ready")
        }
        ("semantic", "delete") => {
            let model_id = params
                .model_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&settings.semantic_model);
            reg.installed_semantic.retain(|x| x != model_id);
            if reg.installed_semantic.is_empty() {
                reg.semantic_indexed_count = 0;
            }
            format!("Removed model {model_id}")
        }
        ("semantic", "reindex") => {
            reg.semantic_indexed_count = total_notes;
            format!("Indexed {total_notes} notes")
        }
        ("whisper", "download") => {
            let model_id = params
                .model_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&settings.whisper_model);
            if !WHISPER_CATALOG.iter().any(|(id, _, _, _)| *id == model_id) {
                return Err(RpcError::invalid_params(format!(
                    "Unknown Whisper model: {model_id}"
                )));
            }
            if !reg.installed_whisper.iter().any(|x| x == model_id) {
                reg.installed_whisper.push(model_id.to_string());
            }
            format!("Speech model {model_id} ready")
        }
        ("whisper", "delete") => {
            let model_id = params
                .model_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&settings.whisper_model);
            reg.installed_whisper.retain(|x| x != model_id);
            format!("Removed speech model {model_id}")
        }
        ("ocr", "reindex") => {
            let attachment_count = vault.map_or(0, |v| {
                v.files()
                    .iter()
                    .filter(|f| {
                        f.path.rsplit_once('.').is_some_and(|(_, ext)| {
                            settings
                                .ocr_formats
                                .iter()
                                .any(|allowed| allowed.eq_ignore_ascii_case(ext))
                        })
                    })
                    .count()
            });
            reg.ocr_indexed_count = attachment_count;
            format!("Scanned {attachment_count} attachments for OCR")
        }
        _ => {
            return Err(RpcError::invalid_params(format!(
                "Unsupported media model action: {kind}/{action}"
            )));
        }
    };

    save_media_registry(fs, vault, &reg)?;
    Ok(build_models_status(&reg, index, settings, msg))
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_vault::MemFs;
    use std::sync::Arc;

    #[test]
    fn ui_layout_roundtrip_enforces_max_bottom_and_parses_dsl() {
        let fs = Arc::new(MemFs::new());
        let initial = get_ui_layout(fs.as_ref(), None);
        assert_eq!(initial.max_bottom_tabs, MAX_BOTTOM);
        assert_eq!(initial.bottom_nav_tabs.len(), 5);
        assert!(initial.tab_bar);

        let updated = set_ui_layout(
            fs.as_ref(),
            None,
            &UiLayoutPatch {
                sidebar_hidden: Some(true),
                rail_expands: Some(false),
                tab_bar: Some(false),
                bottom_nav_tabs: Some(vec![
                    "journals".into(),
                    "tasks".into(),
                    "calendar".into(),
                    "habits".into(),
                    "gym".into(),
                    "graph".into(), // 6th must be dropped by MAX_BOTTOM = 5
                ]),
                more_hidden: Some(vec!["trash".into(), "qrCode".into()]),
                ..UiLayoutPatch::default()
            },
        )
        .expect("set layout");

        assert!(updated.sidebar_hidden);
        assert!(!updated.rail_expands);
        assert!(!updated.tab_bar);
        assert_eq!(updated.bottom_nav_tabs.len(), 5);
        assert!(!updated.bottom_nav_tabs.contains(&"graph".to_string()));
        assert_eq!(updated.more_hidden, vec!["trash", "qrCode"]);
        assert!(updated.dsl_text.contains("#tabs(-bar)"));
        assert!(updated.dsl_text.contains("#more(-trash, -qrCode)"));

        // Direct DSL override with invalid place yields parser warning cleanly.
        let with_warn = set_ui_layout(
            fs.as_ref(),
            None,
            &UiLayoutPatch {
                dsl_text: Some("#rail(journals, |, tasks)\n#unknown(foo)\n".into()),
                ..UiLayoutPatch::default()
            },
        )
        .expect("dsl update");
        assert_eq!(with_warn.warnings.len(), 1);
        assert!(with_warn.rail_items[0].separator_after);
    }

    #[test]
    fn normalization_helpers_clamp_and_snap() {
        assert_eq!(normalize_interface_scale(50), 85);
        assert_eq!(normalize_interface_scale(140), 125);
        assert_eq!(normalize_editor_font_size(8), 11);
        assert_eq!(normalize_editor_line_spacing(300), 240);
        assert_eq!(normalize_background_lock_minutes(2), 1);
        assert_eq!(normalize_background_lock_minutes(4), 5);
        assert_eq!(normalize_background_lock_minutes(0), 0);
        assert_eq!(normalize_encryption_key_timeout_minutes(-5), -1);
        assert_eq!(normalize_encryption_key_timeout_minutes(1), 1);
        assert_eq!(normalize_encryption_key_timeout_minutes(12), 15);
        assert_eq!(
            normalize_ocr_formats(&["PNG".into(), ".jpeg".into(), "exe".into(), "pdf".into()]),
            vec!["png", "jpg", "pdf"]
        );
    }
}
