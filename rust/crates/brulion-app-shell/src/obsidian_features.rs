//! Full Obsidian feature-parity services backed purely by `Vault`, `VaultIndex`, `VaultFs`,
//! `brulion-views`, `brulion-markdown`, `brulion-backup`, and `brulion-io` (working identically
//! across Desktop Tauri, Android, and Browser WASM).
//!
//! Includes:
//! - Obsidian Bases (`.base` files & ```` ```base ```` blocks, cell & board-move editing)
//! - Global Vault Properties View & `.brulion/types.json` / `.obsidian/types.json`
//! - Hierarchical Bookmarks (`.brulion/bookmarks.json` / `.obsidian/bookmarks.json`)
//! - Note Composer (`page.merge` with `RelocationPlan` link updates, `page.extract`)
//! - Unique Note Creator (Zettelkasten `.brulion/unique-note.json` / `.obsidian/zk-prefixer.json`)
//! - Random Note, 1-click Link Unlinked Mention, Base64 Attachment Saving (Audio Recorder / Drag-drop)
//! - Templates Insert with Moment.js + Qt date/time tokens & `{{cursor}}`
//! - CSS Snippets manager (`.brulion/snippets/*.css` + `.obsidian/snippets/*.css`)
//! - Hotkeys & Workspaces persistence (`.brulion/{hotkeys,workspaces}.json`)
//! - Graph config (`.brulion/graph.json`) & enhanced Local/Global Graph with color groups
//! - Full Obsidian Search Operators (`path:`, `file:`, `tag:`, `line:`, `block:`, `section:`,
//!   `task:`, `task-todo:`, `task-done:`, `[prop:val]`, `/regex/`, `"phrase"`, `OR`, `-NOT`)
//! - Format Converter (legacy YAML normalization, Markdown <-> Wikilinks)
//! - VaultFs-compatible ZIP Backup Restore (`brulion-io::zip` + `brulion-backup`)

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::f64::consts::PI;

use brulion_attachments::{ATTACHMENT_SCOPES, NOTE_SCOPES, SCOPE_JOURNALS, parse_search_filters};
use brulion_backup::backup::manifest_of_tail;
use brulion_backup::{EntryPath, check_entry_path};
use brulion_dataview::English;
use brulion_dates::{Date, iso_date};
use brulion_index::VaultIndex;
use brulion_index::query::query_property_key;
use brulion_index::textutil::{EXCERPT_LENGTH, excerpt_start, line_excerpt};
use brulion_index::vaultindex::{FileMove, SearchHit};
use brulion_io::zip::{ZipReadOptions, read_zip};
use brulion_markdown::{
    BlockKind, NoteMode as MdNoteMode, ParsedNote, PropertyEditStatus, PropertySource,
    PropertyType, TaskStatus, Value as MdValue, fixed_property_type, is_encrypted_note_path,
    journal_date_from_path, mask_encrypted_fragments, parse_property_type, property_type_name,
    read_page_properties, remove_page_property, resolve_note_mode, set_page_property,
    strip_inline_markup,
};
use brulion_notebook::{create_page, delete_path, dialect_config, planned_page};
use brulion_text::{compare_names, content_hash, detect_eol, fold_key, fold_key_with_map};
use brulion_util::paths;
use brulion_util::unicode::{nfc, to_lower};
use brulion_vault::{ChangeSource, Vault, VaultFs};
use brulion_views::{
    EditField, RowEdit, ViewOptions, apply_row_edit, base_view_named, parse_base, run_base,
    view_kind_name,
};
use fancy_regex::RegexBuilder;
use jiff::civil::{DateTime, Weekday};
use jiff::tz::TimeZone;
use serde_json::{Map as JsonMap, Value as JsonValue};

use crate::attachment_search::{AttachmentTextSearch, SEARCH_INDEX_BUDGET_MS, attachment_result};
use crate::protocol::{
    BackupsRestoreFromFileParams, BackupsRestoreParams, BackupsRestoreResult, BaseCellDto,
    BaseCellSaveOutcomeDto, BaseColumnDto, BaseFileSummaryDto, BaseGroupDto, BaseMapConfigDto,
    BaseMapCoordinatesDto, BaseRowDto, BaseViewTabDto, BasesEvaluateParams, BasesEvaluateResult,
    BasesListResult, BasesSaveCellsParams, BasesSaveCellsResult, BasesSaveParams, BasesSaveResult,
    BookmarkItemDto, BookmarksListResult, BookmarksSaveParams, CssSnippetDto, FormatConvertParams,
    FormatConvertResult, GraphColorGroupDto, GraphConfigDto, GraphDataParams, GraphDataResult,
    GraphEdge, GraphNode, HotkeyBindingDto, HotkeysListResult, HotkeysSetParams, PageExtractParams,
    PageLinkMentionParams, PageLinkMentionResult, PageMergeParams, PageRandomParams,
    PageRandomResult, PageSaveAttachmentParams, PageSaveAttachmentResult, PropertiesListResult,
    PropertiesManageParams, PropertiesManageResult, RichBaseBlock, RpcError, SearchQueryParams,
    SearchQueryResult, SearchResult, SearchResultKind, SnippetsDeleteParams, SnippetsListResult,
    SnippetsSaveParams, SnippetsToggleParams, TemplatesInsertParams, TemplatesInsertResult,
    UiLanguage, VaultPropertySummaryDto, WorkspaceLayoutDto, WorkspacesListResult,
    WorkspacesSaveParams,
};
use crate::store_file::{
    StoreFile, StoreProblem, UnreadStore, read_store, with_newest, write_store,
};
use crate::study::own_habit_days_of;
use crate::unwritten::read_utf8_for_edit;
use crate::utf16::byte_to_utf16_offset;
use crate::vault_ops::{ViewContext, folder_meta_for_path, format_updated_at, sync_vault_events};

const MAX_SNIPPET_BYTES: usize = 512 * 1024;
const MAX_BOOKMARKS_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ATTACHMENT_BYTES: usize = 32 * 1024 * 1024;
const MAX_RESTORE_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;

const BOOKMARKS_FILE: StoreFile = StoreFile {
    rel: ".brulion/bookmarks.json",
    limit: MAX_BOOKMARKS_BYTES,
};

const OBSIDIAN_BOOKMARKS_FILE: StoreFile = StoreFile {
    rel: ".obsidian/bookmarks.json",
    limit: MAX_BOOKMARKS_BYTES,
};

// ---- Shared VaultFs dot-config helpers ----------------------------------------------------------

fn join_abs(root: &str, rel: &str) -> String {
    let clean_root = root.trim_end_matches('/');
    let clean_rel = rel.trim_start_matches('/');
    if clean_root.is_empty() {
        format!("/{clean_rel}")
    } else {
        format!("{clean_root}/{clean_rel}")
    }
}

fn read_fs_bytes(fs: &dyn VaultFs, abs: &str, limit: u64) -> Option<Vec<u8>> {
    fs.read(abs, limit).ok().flatten()
}

fn write_fs_bytes(fs: &dyn VaultFs, abs: &str, bytes: &[u8]) -> bool {
    if let Some(parent) = abs.rfind('/').filter(|&i| i > 0).map(|i| &abs[..i])
        && !fs.create_dir_all(parent)
    {
        return false;
    }
    let Ok(mut w) = fs.create_truncate(abs) else {
        return false;
    };
    if std::io::Write::write_all(w.as_mut(), bytes).is_err() {
        return false;
    }
    w.sync().is_ok()
}

fn read_vault_dot_text(fs: &dyn VaultFs, vault: &Vault, rel: &str) -> Option<String> {
    let abs = join_abs(vault.root_path(), rel);
    let bytes = read_fs_bytes(fs, &abs, 2 * 1024 * 1024)?;
    String::from_utf8(bytes).ok()
}

fn write_vault_dot_text(
    fs: &dyn VaultFs,
    vault: &Vault,
    rel: &str,
    content: &str,
) -> Result<(), RpcError> {
    let abs = join_abs(vault.root_path(), rel);
    if !write_fs_bytes(fs, &abs, content.as_bytes()) {
        return Err(RpcError::io(format!("Cannot write config file '{rel}'")));
    }
    Ok(())
}

fn read_json_with_fallback(
    fs: &dyn VaultFs,
    vault: &Vault,
    primary: &str,
    obsidian_fallback: &str,
) -> Option<JsonValue> {
    let text = read_vault_dot_text(fs, vault, primary)
        .or_else(|| read_vault_dot_text(fs, vault, obsidian_fallback))?;
    serde_json::from_str(&text).ok()
}

fn sanitize_snippet_name(raw: &str) -> Result<String, RpcError> {
    let stem = raw.trim().strip_suffix(".css").unwrap_or(raw.trim()).trim();
    if stem.is_empty() || stem.len() > 96 {
        return Err(RpcError::invalid_params("Invalid CSS snippet name"));
    }
    if stem.contains('/') || stem.contains('\\') || stem.contains("..") || stem.starts_with('.') {
        return Err(RpcError::invalid_params(
            "CSS snippet name must be a plain filename without path separators",
        ));
    }
    Ok(stem.to_string())
}

// ---- Obsidian Bases (`.base` files & ```base blocks) -------------------------------------------

/// Evaluate YAML of an Obsidian Base into a [`RichBaseBlock`] DTO.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_base_yaml(
    index: &VaultIndex,
    yaml: &str,
    title: &str,
    path: Option<String>,
    block_index: usize,
    start_line: usize,
    view_name: Option<&str>,
    view_index: Option<usize>,
    current_path: &str,
    now: DateTime,
    tz: TimeZone,
    week_start: Weekday,
    new_pages_folder: &str,
    month: Option<Date>,
) -> RichBaseBlock {
    let parsed = match parse_base(yaml, &English) {
        Ok(b) => b,
        Err(err) => {
            return RichBaseBlock {
                index: block_index,
                start_line,
                title: title.to_string(),
                path,
                active_view: 0,
                views: Vec::new(),
                kind: "table".to_string(),
                columns: Vec::new(),
                rows: Vec::new(),
                groups: Vec::new(),
                total: 0,
                limited: false,
                group_property: None,
                notice: None,
                problems: vec![err],
                map_config: None,
            };
        }
    };

    let views: Vec<BaseViewTabDto> = parsed
        .views
        .iter()
        .enumerate()
        .map(|(i, v)| BaseViewTabDto {
            index: i,
            name: if v.name.trim().is_empty() {
                format!("View {}", i + 1)
            } else {
                v.name.clone()
            },
            kind: view_kind_name(v.kind).to_string(),
        })
        .collect();

    let active_view = if let Some(name) = view_name.map(str::trim).filter(|s| !s.is_empty()) {
        base_view_named(&parsed, name)
    } else {
        view_index
            .unwrap_or(0)
            .min(parsed.views.len().saturating_sub(1))
    };

    let options = ViewOptions {
        today: now.date(),
        now: Some(now),
        week_start,
        current_path: current_path.to_string(),
        stat: None,
        month,
        default_limit: 200,
        new_pages_folder: new_pages_folder.to_string(),
        max_steps: 20_000_000,
        time_zone: tz,
        translate: std::rc::Rc::new(English),
    };

    let mut problems = parsed.problems.clone();
    let evaluated = match run_base(&parsed, active_view, index, &options) {
        Ok(res) => res,
        Err(err) => {
            problems.push(err);
            return RichBaseBlock {
                index: block_index,
                start_line,
                title: title.to_string(),
                path,
                active_view,
                views,
                kind: "table".to_string(),
                columns: Vec::new(),
                rows: Vec::new(),
                groups: Vec::new(),
                total: 0,
                limited: false,
                group_property: None,
                notice: None,
                problems,
                map_config: None,
            };
        }
    };

    let columns: Vec<BaseColumnDto> = evaluated
        .columns
        .into_iter()
        .map(|c| BaseColumnDto {
            id: c.id,
            label: c.label,
            property: c.property,
            type_name: c.type_name,
            editable: c.editable,
            summary_label: (!c.summary_label.is_empty()).then_some(c.summary_label),
            summary_text: (!c.summary_text.is_empty()).then_some(c.summary_text),
            sort_key: (!c.sort_key.is_empty()).then_some(c.sort_key),
        })
        .collect();

    let rows: Vec<BaseRowDto> = evaluated
        .rows
        .into_iter()
        .map(|r| {
            let row_path = r.path.clone();
            let cells = r
                .cells
                .into_iter()
                .enumerate()
                .map(|(ci, cell)| {
                    let is_title_col = columns
                        .get(ci)
                        .is_some_and(|col| col.id == "file.name" || col.id == "title");
                    let page_id = if is_title_col && index.note(&row_path).is_some() {
                        Some(row_path.clone())
                    } else {
                        extract_first_wikilink_target(&cell.markdown, index)
                    };
                    BaseCellDto {
                        text: cell.text,
                        markdown: cell.markdown,
                        empty: cell.empty,
                        error: cell.error,
                        page_id,
                    }
                })
                .collect();
            BaseRowDto {
                path: r.path,
                title: r.title,
                cells,
                cover: (!r.cover.is_empty()).then_some(r.cover),
                cover_kind: (!r.cover_kind.is_empty()).then_some(r.cover_kind),
                date: r.date.map(iso_date),
                group: r.group,
                coordinates: r.coordinates.map(|c| BaseMapCoordinatesDto {
                    lat: c.lat,
                    lon: c.lon,
                }),
                marker_icon: (!r.marker_icon.is_empty()).then_some(r.marker_icon),
                marker_color: (!r.marker_color.is_empty()).then_some(r.marker_color),
            }
        })
        .collect();

    let groups: Vec<BaseGroupDto> = evaluated
        .groups
        .into_iter()
        .map(|g| BaseGroupDto {
            key: g.key,
            label: g.label,
            value: g.value,
            rows: g.rows,
            droppable: g.droppable,
            summary_texts: g.summary_texts,
        })
        .collect();

    let map_config =
        if evaluated.map_default_zoom.is_some() || evaluated.map_default_center.is_some() {
            Some(BaseMapConfigDto {
                default_zoom: evaluated.map_default_zoom,
                default_center: evaluated.map_default_center.map(|c| BaseMapCoordinatesDto {
                    lat: c.lat,
                    lon: c.lon,
                }),
            })
        } else {
            None
        };

    RichBaseBlock {
        index: block_index,
        start_line,
        title: title.to_string(),
        path,
        active_view,
        views,
        kind: view_kind_name(evaluated.kind).to_string(),
        columns,
        rows,
        groups,
        total: evaluated.total,
        limited: evaluated.limited,
        group_property: (!evaluated.group_property.is_empty()).then_some(evaluated.group_property),
        notice: (!evaluated.notice.is_empty()).then_some(evaluated.notice),
        problems,
        map_config,
    }
}

fn extract_first_wikilink_target(md: &str, index: &VaultIndex) -> Option<String> {
    let start = md.find("[[")?;
    let rest = &md[start + 2..];
    let end = rest.find("]]")?;
    let raw = rest[..end].split('|').next()?.split('#').next()?.trim();
    if raw.is_empty() {
        return None;
    }
    let resolved = index.resolve_link(raw, "")?;
    (!resolved.is_empty()).then(|| resolved.to_string())
}

pub fn list_bases(vault: &mut Vault, ctx: &ViewContext) -> BasesListResult {
    let mut files: Vec<_> = vault
        .files()
        .into_iter()
        .filter(|f| paths::is_base_path(&f.path))
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut bases = Vec::with_capacity(files.len());
    for stat in files {
        let view_count = vault
            .read_text(&stat.path)
            .and_then(|raw| parse_base(&raw, &English).ok())
            .map_or(1, |b| b.views.len());
        let name = paths::basename(&stat.path)
            .strip_suffix(".base")
            .unwrap_or_else(|| paths::basename(&stat.path))
            .to_string();
        bases.push(BaseFileSummaryDto {
            path: stat.path,
            name,
            view_count,
            updated_at: format_updated_at(stat.mtime, ctx.today, &ctx.tz, ctx.language),
        });
    }
    BasesListResult { bases }
}

pub fn evaluate_base_request(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &BasesEvaluateParams,
    now: DateTime,
    tz: TimeZone,
) -> Result<BasesEvaluateResult, RpcError> {
    let (resolved_path, yaml, title, disk_hash) = if let Some(raw_yaml) = &params.yaml {
        let title = params
            .path
            .as_deref()
            .map(|p| paths::basename(p).trim_end_matches(".base").to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Base".to_string());
        (params.path.clone(), raw_yaml.clone(), title, None)
    } else if let Some(path) = params
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let norm = paths::normalize(path);
        let full = if paths::is_base_path(&norm) {
            norm
        } else {
            format!("{norm}.base")
        };
        let raw = vault
            .read_text(&full)
            .ok_or_else(|| RpcError::not_found(format!("Base file not found: {full}")))?;
        let title = paths::basename(&full).trim_end_matches(".base").to_string();
        let hash = Some(content_hash(&raw));
        (Some(full), raw, title, hash)
    } else {
        // Default live "All Notes" base if no path/yaml supplied
        let default_yaml =
            "views:\n  - type: table\n    name: Table\n    order:\n      - file.name\n      - file.folder\n      - file.tags\n"
                .to_string();
        (None, default_yaml, "All Notes".to_string(), None)
    };

    let week_start = brulion_dates::weekday_of(i32::from(vault.config().week_starts_on))
        .unwrap_or(Weekday::Monday);
    let new_pages_folder = vault.config().new_pages_folder.clone();
    let current_path = params
        .current_page_id
        .as_deref()
        .or(resolved_path.as_deref())
        .unwrap_or("");
    let month = params.month.as_deref().and_then(|s| s.parse::<Date>().ok());

    let result = evaluate_base_yaml(
        index,
        &yaml,
        &title,
        resolved_path.clone(),
        0,
        0,
        params.view_name.as_deref(),
        params.view_index,
        current_path,
        now,
        tz,
        week_start,
        &new_pages_folder,
        month,
    );

    Ok(BasesEvaluateResult {
        path: resolved_path,
        yaml,
        hash: disk_hash,
        result,
    })
}

fn existing_base_path_case_insensitive(vault: &Vault, full: &str) -> Option<String> {
    let target_lower = to_lower(full);
    let target_key = nfc(&target_lower);
    vault.files().into_iter().map(|f| f.path).find(|p| {
        let p_lower = to_lower(p);
        nfc(&p_lower) == target_key
    })
}

/// Property text matching what `brulion_views::cells::page_property_cell` exposes in `cell.text`.
fn base_property_text(content: &str, key: &str) -> String {
    let existing = read_page_properties(content);
    let folded = query_property_key(key);
    existing
        .items
        .iter()
        .find(|p| query_property_key(&p.key) == folded)
        .filter(|p| !p.empty)
        .map(|p| p.text.clone())
        .unwrap_or_default()
}

fn check_base_cell_expected(
    content: &str,
    key: &str,
    expected: Option<&str>,
    wanted: Option<&str>,
) -> Result<(), RpcError> {
    let Some(expected) = expected else {
        return Ok(());
    };
    let current = base_property_text(content, key);
    let wanted_str = wanted.unwrap_or("");
    if current == expected || current == wanted_str {
        return Ok(());
    }
    Err(RpcError::new(
        "conflict",
        format!("The property '{key}' changed since you opened this cell; nothing was written"),
    ))
}

fn build_row_property_edit(
    property: &str,
    value: Option<&str>,
    value_type: Option<&str>,
) -> Option<RowEdit> {
    let trimmed = property.trim();
    let key = trimmed.strip_prefix("note.").unwrap_or(trimmed).trim();
    if key.is_empty() {
        return None;
    }
    let val_str = value.unwrap_or("");
    let type_name = value_type.unwrap_or("").to_string();
    let md_val = if val_str.trim().is_empty() {
        MdValue::Null
    } else {
        MdValue::String(val_str.to_string())
    };
    Some(RowEdit {
        field: EditField::Property,
        key: key.to_string(),
        value: md_val,
        type_name,
        block_row: false,
        line: 0,
        own_end_line: 0,
    })
}

pub fn save_base_or_row_edit(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &BasesSaveParams,
    today: Date,
) -> Result<BasesSaveResult, RpcError> {
    // Mode 1: Edit a row's property (table cell or Kanban card move) via brulion-views::edits
    if let (Some(page_id), Some(property)) = (
        params
            .row_page_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        params
            .property
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    ) {
        let edit = build_row_property_edit(
            property,
            params.value.as_deref(),
            params.value_type.as_deref(),
        )
        .ok_or_else(|| RpcError::invalid_params("Property name is required"))?;
        // Strict: a note that is not UTF-8 would be written back with U+FFFD in its letters,
        // and one that is there but cannot be read is an error, not a missing page.
        let content = read_utf8_for_edit(vault, page_id)?
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {page_id}")))?;
        check_base_cell_expected(
            &content,
            &edit.key,
            params.expected_value.as_deref(),
            params.value.as_deref(),
        )?;
        let outcome = apply_row_edit(&content, &edit, today, &English);
        if !outcome.error.is_empty() {
            return Err(RpcError::invalid_params(outcome.error));
        }
        if outcome.changed {
            if !vault.write_text(page_id, &outcome.content, ChangeSource::User) {
                return Err(RpcError::io(vault.error_string().to_string()));
            }
            sync_vault_events(vault, index);
        }
        return Ok(BasesSaveResult {
            ok: true,
            path: Some(page_id.to_string()),
            message: Some("Property updated".to_string()),
            hash: None,
        });
    }

    // Mode 2: Create or update a .base YAML file
    let raw_path = params
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| RpcError::invalid_params("Base path is required"))?;
    let norm = paths::normalize(raw_path);
    if norm.is_empty() || paths::is_ignored(&norm) {
        return Err(RpcError::invalid_params("Invalid base path"));
    }
    let full = if paths::is_base_path(&norm) {
        norm
    } else {
        format!("{norm}.base")
    };
    let yaml = params
        .yaml
        .as_deref()
        .ok_or_else(|| RpcError::invalid_params("Base YAML content is required"))?;
    // Validate YAML before saving
    parse_base(yaml, &English).map_err(RpcError::invalid_params)?;

    let mut target = full.clone();
    if params.only_new {
        if let Some(existing) = existing_base_path_case_insensitive(vault, &full) {
            let listed = vault.absolute_path(&existing);
            vault.on_watcher_event(&listed, false);
            vault.process_pending_events();
        }
        if existing_base_path_case_insensitive(vault, &full).is_some()
            || vault.free_path(&full, false) != full
        {
            return Err(RpcError::new(
                "exists",
                format!("Nothing was written: there is a base named {full} already"),
            ));
        }
    } else if let Some(expected_hash) = params.expected_hash.as_deref() {
        if let Some(existing) = existing_base_path_case_insensitive(vault, &full) {
            target = existing;
        }
        let listed = vault.absolute_path(&target);
        vault.on_watcher_event(&listed, false);
        vault.process_pending_events();
        let current = read_utf8_for_edit(vault, &target)?.ok_or_else(|| {
            RpcError::new(
                "not_found",
                format!("Nothing was written: {target} was deleted since it was opened"),
            )
        })?;
        if content_hash(&current) != expected_hash {
            return Err(RpcError::new(
                "conflict",
                format!("Nothing was written: {target} changed since it was opened"),
            ));
        }
    }

    if !vault.write_text(&target, yaml, ChangeSource::User) {
        return Err(RpcError::io(vault.error_string().to_string()));
    }
    sync_vault_events(vault, index);
    Ok(BasesSaveResult {
        ok: true,
        path: Some(target),
        message: Some("Base saved".to_string()),
        hash: Some(content_hash(yaml)),
    })
}

/// Apply a batch of Bases cell property edits, grouping multiple edits targeting the same note so
/// each affected note is read and written once. Refused cells are reported in-place without
/// aborting valid cells on the same or other notes. Returns the RPC result plus `(norm_path,
/// updated_content)` pairs for every note actually written so the caller can sync open editor
/// sessions and emit one `VaultChanged` event.
pub fn save_base_cells(
    vault: &mut Vault,
    params: &BasesSaveCellsParams,
    today: Date,
) -> (BasesSaveCellsResult, Vec<(String, String)>) {
    let mut results: Vec<Option<BaseCellSaveOutcomeDto>> = vec![None; params.cells.len()];

    // Group edits by normalized page path, preserving first-seen page order and input order
    // within each page.
    let mut page_order: Vec<String> = Vec::new();
    let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();

    for (idx, cell) in params.cells.iter().enumerate() {
        let norm_page_id = paths::normalize(cell.row_page_id.trim());
        if norm_page_id.is_empty() {
            results[idx] = Some(BaseCellSaveOutcomeDto {
                index: idx,
                row_page_id: cell.row_page_id.clone(),
                property: cell.property.clone(),
                ok: false,
                code: None,
                error: Some("Row page ID is required".to_string()),
            });
            continue;
        }
        if paths::is_ignored(&norm_page_id) {
            results[idx] = Some(BaseCellSaveOutcomeDto {
                index: idx,
                row_page_id: cell.row_page_id.clone(),
                property: cell.property.clone(),
                ok: false,
                code: None,
                error: Some(format!("Invalid page path: {norm_page_id}")),
            });
            continue;
        }
        if is_encrypted_note_path(&norm_page_id) {
            results[idx] = Some(BaseCellSaveOutcomeDto {
                index: idx,
                row_page_id: cell.row_page_id.clone(),
                property: cell.property.clone(),
                ok: false,
                code: None,
                error: Some("Encrypted note cannot be edited via Bases".to_string()),
            });
            continue;
        }
        if build_row_property_edit(
            &cell.property,
            cell.value.as_deref(),
            cell.value_type.as_deref(),
        )
        .is_none()
        {
            results[idx] = Some(BaseCellSaveOutcomeDto {
                index: idx,
                row_page_id: cell.row_page_id.clone(),
                property: cell.property.clone(),
                ok: false,
                code: None,
                error: Some("Property name is required".to_string()),
            });
            continue;
        }
        let entry = grouped.entry(norm_page_id.clone()).or_insert_with(|| {
            page_order.push(norm_page_id);
            Vec::new()
        });
        entry.push(idx);
    }

    let mut written_pages: Vec<(String, String)> = Vec::new();

    for norm_page_id in page_order {
        let Some(indices) = grouped.remove(&norm_page_id) else {
            continue;
        };
        // Strict: a note that is not UTF-8 would be written back with U+FFFD in its letters.
        let read = read_utf8_for_edit(vault, &norm_page_id);
        let Ok(Some(original_content)) = read else {
            let (code, err) = match read {
                Err(error) => (Some(error.code), error.message),
                _ => (
                    Some("not_found".to_string()),
                    format!("Page not found: {norm_page_id}"),
                ),
            };
            for idx in indices {
                let cell = &params.cells[idx];
                results[idx] = Some(BaseCellSaveOutcomeDto {
                    index: idx,
                    row_page_id: cell.row_page_id.clone(),
                    property: cell.property.clone(),
                    ok: false,
                    code: code.clone(),
                    error: Some(err.clone()),
                });
            }
            continue;
        };

        let mut current_content = original_content.clone();
        let mut accepted_indices: Vec<usize> = Vec::with_capacity(indices.len());

        for idx in indices {
            let cell = &params.cells[idx];
            let Some(edit) = build_row_property_edit(
                &cell.property,
                cell.value.as_deref(),
                cell.value_type.as_deref(),
            ) else {
                results[idx] = Some(BaseCellSaveOutcomeDto {
                    index: idx,
                    row_page_id: cell.row_page_id.clone(),
                    property: cell.property.clone(),
                    ok: false,
                    code: None,
                    error: Some("Property name is required".to_string()),
                });
                continue;
            };
            if let Err(err) = check_base_cell_expected(
                &current_content,
                &edit.key,
                cell.expected_value.as_deref(),
                cell.value.as_deref(),
            ) {
                results[idx] = Some(BaseCellSaveOutcomeDto {
                    index: idx,
                    row_page_id: cell.row_page_id.clone(),
                    property: cell.property.clone(),
                    ok: false,
                    code: Some(err.code),
                    error: Some(err.message),
                });
                continue;
            }
            let outcome = apply_row_edit(&current_content, &edit, today, &English);
            if !outcome.error.is_empty() {
                results[idx] = Some(BaseCellSaveOutcomeDto {
                    index: idx,
                    row_page_id: cell.row_page_id.clone(),
                    property: cell.property.clone(),
                    ok: false,
                    code: None,
                    error: Some(outcome.error),
                });
            } else {
                if outcome.changed {
                    current_content = outcome.content;
                }
                accepted_indices.push(idx);
                results[idx] = Some(BaseCellSaveOutcomeDto {
                    index: idx,
                    row_page_id: cell.row_page_id.clone(),
                    property: cell.property.clone(),
                    ok: true,
                    code: None,
                    error: None,
                });
            }
        }

        if current_content != original_content {
            if vault.write_text(&norm_page_id, &current_content, ChangeSource::User) {
                written_pages.push((norm_page_id, current_content));
            } else {
                let io_err = vault.error_string().to_string();
                for idx in accepted_indices {
                    let cell = &params.cells[idx];
                    results[idx] = Some(BaseCellSaveOutcomeDto {
                        index: idx,
                        row_page_id: cell.row_page_id.clone(),
                        property: cell.property.clone(),
                        ok: false,
                        code: None,
                        error: Some(io_err.clone()),
                    });
                }
            }
        }
    }

    let final_results: Vec<BaseCellSaveOutcomeDto> = results
        .into_iter()
        .enumerate()
        .map(|(idx, item)| {
            item.unwrap_or_else(|| {
                let cell = &params.cells[idx];
                BaseCellSaveOutcomeDto {
                    index: idx,
                    row_page_id: cell.row_page_id.clone(),
                    property: cell.property.clone(),
                    ok: false,
                    code: None,
                    error: Some("Internal batch error".to_string()),
                }
            })
        })
        .collect();
    let saved_count = final_results.iter().filter(|r| r.ok).count();
    let refused_count = final_results.len() - saved_count;
    let modified_pages = written_pages.len();

    (
        BasesSaveCellsResult {
            ok: refused_count == 0,
            results: final_results,
            saved_count,
            refused_count,
            modified_pages,
        },
        written_pages,
    )
}

// ---- Global Vault Properties View & `.brulion/types.json` --------------------------------------

fn load_property_types_map(fs: &dyn VaultFs, vault: &Vault) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(val) =
        read_json_with_fallback(fs, vault, ".brulion/types.json", ".obsidian/types.json")
    else {
        return map;
    };
    let types_obj = val
        .get("types")
        .and_then(JsonValue::as_object)
        .or_else(|| val.as_object());
    if let Some(obj) = types_obj {
        for (k, v) in obj {
            if let Some(t) = v.as_str() {
                map.insert(k.to_lowercase(), t.to_lowercase());
            }
        }
    }
    map
}

fn save_property_types_map(
    fs: &dyn VaultFs,
    vault: &Vault,
    map: &BTreeMap<String, String>,
) -> Result<(), RpcError> {
    let mut inner = JsonMap::new();
    for (k, v) in map {
        inner.insert(k.clone(), JsonValue::String(v.clone()));
    }
    let mut root = JsonMap::new();
    root.insert("types".to_string(), JsonValue::Object(inner));
    let json = serde_json::to_string_pretty(&JsonValue::Object(root))
        .map_err(|e| RpcError::internal(e.to_string()))?;
    write_vault_dot_text(fs, vault, ".brulion/types.json", &json)
}

pub fn list_vault_properties(
    fs: &dyn VaultFs,
    vault: &Vault,
    index: &VaultIndex,
) -> PropertiesListResult {
    let configured_types = load_property_types_map(fs, vault);
    struct Acc {
        display_key: String,
        inferred_type: Option<String>,
        pages: Vec<String>,
    }
    let mut accs: BTreeMap<String, Acc> = BTreeMap::new();

    for path in index.paths().iter() {
        let Some(content) = index.content(path.as_ref()) else {
            continue;
        };
        let props = read_page_properties(&content);
        let mut seen_in_page = HashSet::new();
        for p in props.items {
            let lower = p.key.to_lowercase();
            if !seen_in_page.insert(lower.clone()) {
                continue;
            }
            let t_name = property_type_name(p.kind).to_string();
            let entry = accs.entry(lower).or_insert_with(|| Acc {
                display_key: p.key.clone(),
                inferred_type: None,
                pages: Vec::new(),
            });
            if entry.inferred_type.is_none() || entry.inferred_type.as_deref() == Some("text") {
                entry.inferred_type = Some(t_name);
            }
            entry.pages.push(path.to_string());
        }
    }

    // Also include types explicitly registered in types.json even if 0 notes currently use them
    for (k, t) in &configured_types {
        accs.entry(k.clone()).or_insert_with(|| Acc {
            display_key: k.clone(),
            inferred_type: Some(t.clone()),
            pages: Vec::new(),
        });
    }

    let mut properties: Vec<VaultPropertySummaryDto> = accs
        .into_iter()
        .map(|(lower, acc)| {
            let value_type = fixed_property_type(&acc.display_key)
                .map(|t| property_type_name(t).to_string())
                .or_else(|| configured_types.get(&lower).cloned())
                .or(acc.inferred_type)
                .unwrap_or_else(|| "text".to_string());
            VaultPropertySummaryDto {
                key: acc.display_key,
                value_type,
                count: acc.pages.len(),
                page_ids: acc.pages,
            }
        })
        .collect();
    properties.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
    PropertiesListResult { properties }
}

/// The text of the note at `path` for a change across the whole notebook that writes it back:
/// `None` — the note is passed by and the others are still changed — when there is no such
/// file, when it cannot be read (never taken for an empty note) or when it is not UTF-8 (the
/// vault's lossy read would write U+FFFD in place of its letters).
fn note_for_edit(vault: &mut Vault, path: &str) -> Option<String> {
    read_utf8_for_edit(vault, path).ok().flatten()
}

pub fn manage_vault_properties(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &PropertiesManageParams,
) -> Result<PropertiesManageResult, RpcError> {
    let key = params.key.trim();
    if key.is_empty() {
        return Err(RpcError::invalid_params("Property key cannot be empty"));
    }
    let action = params.action.trim().to_ascii_lowercase();
    let mut modified_pages = 0usize;

    match action.as_str() {
        "settype" | "set_type" | "type" => {
            let vt = params
                .value_type
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| RpcError::invalid_params("valueType is required"))?;
            let lowered = vt.to_ascii_lowercase();
            let normalized = match lowered.as_str() {
                "multitext" => "list",
                other => other,
            };
            if parse_property_type(normalized).is_none() {
                return Err(RpcError::invalid_params(format!(
                    "Unsupported property type: {vt}"
                )));
            }
            let mut types_map = load_property_types_map(fs, vault);
            types_map.insert(key.to_lowercase(), normalized.to_string());
            save_property_types_map(fs, vault, &types_map)?;
        }
        "rename" => {
            let new_key = params
                .new_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| RpcError::invalid_params("newKey is required for rename"))?;
            let paths_list: Vec<String> = index.paths().iter().map(|p| p.to_string()).collect();
            for path in paths_list {
                // A note that cannot be read or is not UTF-8 is passed by (see `note_for_edit`).
                let Some(content) = note_for_edit(vault, &path) else {
                    continue;
                };
                let props = read_page_properties(&content);
                let Some(existing) = props
                    .find(PropertySource::Yaml, key)
                    .or_else(|| props.find(PropertySource::Logseq, key))
                else {
                    continue;
                };
                let src = existing.source;
                let val = existing.value.clone();
                let kind = existing.kind;
                let removed = remove_page_property(&content, src, key);
                if removed.status != PropertyEditStatus::Changed {
                    continue;
                }
                let added = set_page_property(&removed.content, src, new_key, &val, kind);
                if matches!(
                    added.status,
                    PropertyEditStatus::Changed | PropertyEditStatus::Unchanged
                ) && vault.write_text(&path, &added.content, ChangeSource::User)
                {
                    modified_pages += 1;
                }
            }
            let mut types_map = load_property_types_map(fs, vault);
            if let Some(old_t) = types_map.remove(&key.to_lowercase()) {
                types_map.insert(new_key.to_lowercase(), old_t);
                let _ = save_property_types_map(fs, vault, &types_map);
            }
            if modified_pages > 0 {
                sync_vault_events(vault, index);
            }
        }
        "delete" => {
            let paths_list: Vec<String> = index.paths().iter().map(|p| p.to_string()).collect();
            for path in paths_list {
                // A note that cannot be read or is not UTF-8 is passed by (see `note_for_edit`).
                let Some(content) = note_for_edit(vault, &path) else {
                    continue;
                };
                let props = read_page_properties(&content);
                let Some(existing) = props
                    .find(PropertySource::Yaml, key)
                    .or_else(|| props.find(PropertySource::Logseq, key))
                else {
                    continue;
                };
                let removed = remove_page_property(&content, existing.source, key);
                if removed.status == PropertyEditStatus::Changed
                    && vault.write_text(&path, &removed.content, ChangeSource::User)
                {
                    modified_pages += 1;
                }
            }
            let mut types_map = load_property_types_map(fs, vault);
            if types_map.remove(&key.to_lowercase()).is_some() {
                let _ = save_property_types_map(fs, vault, &types_map);
            }
            if modified_pages > 0 {
                sync_vault_events(vault, index);
            }
        }
        other => {
            return Err(RpcError::invalid_params(format!(
                "Unsupported properties.manage action: {other}"
            )));
        }
    }

    let list = list_vault_properties(fs, vault, index);
    Ok(PropertiesManageResult {
        ok: true,
        modified_pages,
        properties: list.properties,
    })
}

// ---- Hierarchical Bookmarks (`.brulion/bookmarks.json` / `.obsidian/bookmarks.json`) ------------

#[derive(Debug, Default)]
struct LoadedBookmarks {
    items: Vec<BookmarkItemDto>,
    extra_root: JsonMap<String, JsonValue>,
    extra_item_fields: HashMap<String, JsonMap<String, JsonValue>>,
    kept_non_object_items: Vec<JsonValue>,
}

const KNOWN_BOOKMARK_KEYS: &[&str] = &[
    "id", "kind", "type", "title", "path", "subpath", "query", "items",
];

fn stable_bookmark_id(
    kind: &str,
    title: &str,
    path: Option<&str>,
    subpath: Option<&str>,
    query: Option<&str>,
    seen: &mut HashMap<String, usize>,
) -> String {
    let fingerprint = format!(
        "{kind}\0{title}\0{}\0{}\0{}",
        path.unwrap_or(""),
        subpath.unwrap_or(""),
        query.unwrap_or("")
    );
    let hash = content_hash(&fingerprint);
    let short = &hash[..hash.len().min(12)];
    let count = seen.entry(short.to_string()).or_insert(0);
    *count += 1;
    if *count == 1 {
        format!("bm-{short}")
    } else {
        format!("bm-{short}-{count}")
    }
}

fn parse_bookmark_items_strict(
    rel: &'static str,
    arr: &[JsonValue],
    seen_ids: &mut HashMap<String, usize>,
    extra_item_fields: &mut HashMap<String, JsonMap<String, JsonValue>>,
    kept_non_object_items: &mut Vec<JsonValue>,
) -> Result<Vec<BookmarkItemDto>, UnreadStore> {
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            kept_non_object_items.push(item.clone());
            continue;
        };
        let kind = obj
            .get("kind")
            .or_else(|| obj.get("type"))
            .and_then(JsonValue::as_str)
            .unwrap_or("file")
            .to_string();
        let path = obj
            .get("path")
            .and_then(JsonValue::as_str)
            .map(str::to_owned);
        let subpath = obj
            .get("subpath")
            .and_then(JsonValue::as_str)
            .map(str::to_owned);
        let query = obj
            .get("query")
            .and_then(JsonValue::as_str)
            .map(str::to_owned);
        let title = obj
            .get("title")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                path.as_deref()
                    .map(|p| paths::page_title(p).to_string())
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| query.clone())
            .unwrap_or_else(|| "Bookmark".to_string());
        let id = obj
            .get("id")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                stable_bookmark_id(
                    &kind,
                    &title,
                    path.as_deref(),
                    subpath.as_deref(),
                    query.as_deref(),
                    seen_ids,
                )
            });

        let extra: JsonMap<String, JsonValue> = obj
            .iter()
            .filter(|(k, _)| !KNOWN_BOOKMARK_KEYS.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !extra.is_empty() {
            extra_item_fields.insert(id.clone(), extra);
        }

        let children = match obj.get("items") {
            None | Some(JsonValue::Null) => Vec::new(),
            Some(JsonValue::Array(child_arr)) => {
                let mut child_non_objects = Vec::new();
                parse_bookmark_items_strict(
                    rel,
                    child_arr,
                    seen_ids,
                    extra_item_fields,
                    &mut child_non_objects,
                )?
            }
            Some(_) => {
                return Err(UnreadStore {
                    rel,
                    problem: StoreProblem::Damaged(
                        "bookmark group 'items' must be an array".into(),
                    ),
                });
            }
        };
        out.push(BookmarkItemDto {
            id,
            kind,
            title,
            path,
            subpath,
            query,
            items: children,
        });
    }
    Ok(out)
}

fn parse_bookmarks_root(
    rel: &'static str,
    json: Option<JsonValue>,
) -> Result<LoadedBookmarks, UnreadStore> {
    let Some(val) = json else {
        return Ok(LoadedBookmarks::default());
    };
    let Some(obj) = val.as_object() else {
        return Err(UnreadStore {
            rel,
            problem: StoreProblem::Damaged("expected a JSON object".into()),
        });
    };
    let mut loaded = LoadedBookmarks::default();
    for (k, v) in obj {
        if k != "items" {
            loaded.extra_root.insert(k.clone(), v.clone());
        }
    }
    if let Some(items_val) = obj.get("items") {
        let Some(arr) = items_val.as_array() else {
            return Err(UnreadStore {
                rel,
                problem: StoreProblem::Damaged("expected 'items' array".into()),
            });
        };
        let mut seen_ids = HashMap::new();
        loaded.items = parse_bookmark_items_strict(
            rel,
            arr,
            &mut seen_ids,
            &mut loaded.extra_item_fields,
            &mut loaded.kept_non_object_items,
        )?;
    }
    Ok(loaded)
}

fn read_bookmarks_store(
    fs: &dyn VaultFs,
    vault_root: &str,
) -> Result<(LoadedBookmarks, brulion_vault::util::ReadMark), UnreadStore> {
    let primary = read_store(fs, vault_root, BOOKMARKS_FILE)?;
    if !primary.absent {
        let loaded = parse_bookmarks_root(BOOKMARKS_FILE.rel, primary.json)?;
        return Ok((loaded, primary.mark));
    }
    let fallback = read_store(fs, vault_root, OBSIDIAN_BOOKMARKS_FILE)?;
    if !fallback.absent {
        let loaded = parse_bookmarks_root(OBSIDIAN_BOOKMARKS_FILE.rel, fallback.json)?;
        return Ok((loaded, primary.mark));
    }
    Ok((LoadedBookmarks::default(), primary.mark))
}

fn bookmark_to_obsidian_json(
    item: &BookmarkItemDto,
    extra_item_fields: &HashMap<String, JsonMap<String, JsonValue>>,
) -> JsonValue {
    let mut obj = JsonMap::new();
    if let Some(extra) = extra_item_fields.get(&item.id) {
        for (k, v) in extra {
            obj.insert(k.clone(), v.clone());
        }
    }
    obj.insert("id".to_string(), JsonValue::String(item.id.clone()));
    obj.insert("type".to_string(), JsonValue::String(item.kind.clone()));
    obj.insert("title".to_string(), JsonValue::String(item.title.clone()));
    if let Some(p) = &item.path {
        obj.insert("path".to_string(), JsonValue::String(p.clone()));
    }
    if let Some(sp) = &item.subpath {
        obj.insert("subpath".to_string(), JsonValue::String(sp.clone()));
    }
    if let Some(q) = &item.query {
        obj.insert("query".to_string(), JsonValue::String(q.clone()));
    }
    if !item.items.is_empty() {
        obj.insert(
            "items".to_string(),
            JsonValue::Array(
                item.items
                    .iter()
                    .map(|child| bookmark_to_obsidian_json(child, extra_item_fields))
                    .collect(),
            ),
        );
    }
    JsonValue::Object(obj)
}

fn collect_bookmark_map<'a>(
    items: &'a [BookmarkItemDto],
    out: &mut HashMap<&'a str, &'a BookmarkItemDto>,
) {
    for item in items {
        out.insert(item.id.as_str(), item);
        collect_bookmark_map(&item.items, out);
    }
}

fn collect_new_descendants(
    disk_children: &[BookmarkItemDto],
    base_map: &HashMap<&str, &BookmarkItemDto>,
    out: &mut Vec<BookmarkItemDto>,
) {
    for child in disk_children {
        if !base_map.contains_key(child.id.as_str()) {
            out.push(child.clone());
        } else {
            collect_new_descendants(&child.items, base_map, out);
        }
    }
}

fn merge_bookmark_lists(
    base: &[BookmarkItemDto],
    disk: &[BookmarkItemDto],
    next: &[BookmarkItemDto],
) -> Vec<BookmarkItemDto> {
    if disk == base {
        return next.to_vec();
    }
    let mut base_all = HashMap::new();
    let mut disk_all = HashMap::new();
    let mut next_all = HashMap::new();
    collect_bookmark_map(base, &mut base_all);
    collect_bookmark_map(disk, &mut disk_all);
    collect_bookmark_map(next, &mut next_all);
    merge_bookmark_level(base, disk, next, &base_all, &disk_all, &next_all)
}

fn merge_bookmark_level(
    base: &[BookmarkItemDto],
    disk: &[BookmarkItemDto],
    next: &[BookmarkItemDto],
    base_all: &HashMap<&str, &BookmarkItemDto>,
    disk_all: &HashMap<&str, &BookmarkItemDto>,
    next_all: &HashMap<&str, &BookmarkItemDto>,
) -> Vec<BookmarkItemDto> {
    if disk == base {
        return next.to_vec();
    }

    let base_here: HashMap<&str, &BookmarkItemDto> =
        base.iter().map(|i| (i.id.as_str(), i)).collect();
    let next_here: HashMap<&str, &BookmarkItemDto> =
        next.iter().map(|i| (i.id.as_str(), i)).collect();

    let mut merged: Vec<BookmarkItemDto> = Vec::with_capacity(disk.len() + next.len());
    let mut emitted_ids: HashSet<String> = HashSet::new();

    // 1. Walk live disk items in disk order, keeping external additions and applying local edits/removals.
    for d in disk {
        let id = d.id.as_str();
        if let Some(n) = next_here.get(id) {
            let item = if let Some(b) = base_here.get(id) {
                merge_bookmark_item(b, d, n, base_all, disk_all, next_all)
            } else {
                let synthetic_base = BookmarkItemDto {
                    id: d.id.clone(),
                    kind: d.kind.clone(),
                    title: d.title.clone(),
                    path: d.path.clone(),
                    subpath: d.subpath.clone(),
                    query: d.query.clone(),
                    items: Vec::new(),
                };
                merge_bookmark_item(&synthetic_base, d, n, base_all, disk_all, next_all)
            };
            emitted_ids.insert(item.id.clone());
            merged.push(item);
        } else if base_all.contains_key(id) {
            if !next_all.contains_key(id) {
                // User deleted this item (e.g. a group): rescue any descendants that arrived
                // externally after `base` so external additions are never silently lost.
                let mut rescued = Vec::new();
                collect_new_descendants(&d.items, base_all, &mut rescued);
                for item in rescued {
                    if emitted_ids.insert(item.id.clone()) {
                        merged.push(item);
                    }
                }
            }
        } else {
            // Externally added since `base`: keep intact.
            emitted_ids.insert(d.id.clone());
            merged.push(d.clone());
        }
    }

    // 2. Append locally added items (or items moved/edited locally).
    for n in next {
        let id = n.id.as_str();
        if emitted_ids.contains(id) {
            continue;
        }
        if let Some(b) = base_all.get(id) {
            if let Some(d) = disk_all.get(id) {
                let item = merge_bookmark_item(b, d, n, base_all, disk_all, next_all);
                emitted_ids.insert(item.id.clone());
                merged.push(item);
            } else if n != *b {
                emitted_ids.insert(n.id.clone());
                merged.push(n.clone());
            }
        } else {
            emitted_ids.insert(n.id.clone());
            merged.push(n.clone());
        }
    }

    merged
}

fn merge_bookmark_item(
    base: &BookmarkItemDto,
    disk: &BookmarkItemDto,
    next: &BookmarkItemDto,
    base_all: &HashMap<&str, &BookmarkItemDto>,
    disk_all: &HashMap<&str, &BookmarkItemDto>,
    next_all: &HashMap<&str, &BookmarkItemDto>,
) -> BookmarkItemDto {
    if disk == base {
        return next.clone();
    }
    if next == base {
        return disk.clone();
    }
    BookmarkItemDto {
        id: next.id.clone(),
        kind: if next.kind != base.kind {
            next.kind.clone()
        } else {
            disk.kind.clone()
        },
        title: if next.title != base.title {
            next.title.clone()
        } else {
            disk.title.clone()
        },
        path: if next.path != base.path {
            next.path.clone()
        } else {
            disk.path.clone()
        },
        subpath: if next.subpath != base.subpath {
            next.subpath.clone()
        } else {
            disk.subpath.clone()
        },
        query: if next.query != base.query {
            next.query.clone()
        } else {
            disk.query.clone()
        },
        items: merge_bookmark_level(
            &base.items,
            &disk.items,
            &next.items,
            base_all,
            disk_all,
            next_all,
        ),
    }
}

pub fn list_bookmarks(
    fs: &dyn VaultFs,
    vault: &Vault,
    language: UiLanguage,
) -> Result<BookmarksListResult, RpcError> {
    let (loaded, _) =
        read_bookmarks_store(fs, vault.root_path()).map_err(|e| e.refusal(language))?;
    Ok(BookmarksListResult {
        items: loaded.items,
    })
}

pub fn save_bookmarks(
    fs: &dyn VaultFs,
    vault: &Vault,
    params: &BookmarksSaveParams,
    language: UiLanguage,
) -> Result<BookmarksListResult, RpcError> {
    let vault_root = vault.root_path();
    with_newest(|| {
        let (disk, mark) = read_bookmarks_store(fs, vault_root).map_err(|e| e.refusal(language))?;
        let final_items = match params.base_items.as_deref() {
            Some(base) => merge_bookmark_lists(base, &disk.items, &params.items),
            None => params.items.clone(),
        };
        let mut root = disk.extra_root;
        let mut serialized: Vec<JsonValue> = final_items
            .iter()
            .map(|item| bookmark_to_obsidian_json(item, &disk.extra_item_fields))
            .collect();
        serialized.extend(disk.kept_non_object_items);
        root.insert("items".to_string(), JsonValue::Array(serialized));
        write_store(
            fs,
            vault_root,
            BOOKMARKS_FILE,
            Some(&mark),
            &JsonValue::Object(root),
            language,
        )?;
        Ok(BookmarksListResult { items: final_items })
    })
}

// ---- Note Composer (`page.merge`, `page.extract`) ----------------------------------------------

fn strip_frontmatter_body(content: &str) -> &str {
    let mut lines = content.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return content;
    };
    if first.trim() != "---" {
        return content;
    }
    let mut offset = first.len();
    for line in lines {
        offset += line.len();
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
            return &content[offset..];
        }
    }
    content
}

pub fn merge_pages_in_vault(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &PageMergeParams,
) -> Result<(String, usize, bool), RpcError> {
    let source = paths::normalize(&params.source_page_id);
    let target = paths::normalize(&params.target_page_id);
    if source.is_empty() || target.is_empty() {
        return Err(RpcError::invalid_params(
            "sourcePageId and targetPageId are required",
        ));
    }
    if source == target {
        return Err(RpcError::invalid_params("Cannot merge a page into itself"));
    }
    // An encrypted note's file is ciphertext JSON: appending to it would leave a note no password
    // unlocks, and reading it as a source would paste ciphertext into a plain note before trashing
    // the secret. Refused before any read or write, like `page.saveAttachment`.
    if is_encrypted_note_path(&source) || is_encrypted_note_path(&target) {
        return Err(RpcError::invalid_params(
            "Cannot merge an encrypted .mdenc note; decrypt it first",
        ));
    }
    // Strict: a note that is not UTF-8 would be pasted (source) or written back (target) with
    // U+FFFD in place of its letters, and the source then moved to the trash.
    let src_content = read_utf8_for_edit(vault, &source)?
        .ok_or_else(|| RpcError::not_found(format!("Source page not found: {source}")))?;
    let mut dst_content = read_utf8_for_edit(vault, &target)?
        .ok_or_else(|| RpcError::not_found(format!("Target page not found: {target}")))?;
    // The source's section is written with the target's line ending (CRLF stays CRLF).
    let eol = detect_eol(&dst_content).as_str();

    // Merge non-conflicting properties & union tags/aliases from source into target
    let src_props = read_page_properties(&src_content);
    for sp in src_props.items {
        let dst_props = read_page_properties(&dst_content);
        let existing = dst_props
            .find(PropertySource::Yaml, &sp.key)
            .or_else(|| dst_props.find(PropertySource::Logseq, &sp.key));
        if let Some(dst_prop) = existing {
            if matches!(sp.kind, PropertyType::Tags | PropertyType::Aliases) {
                let extract_list = |val: &MdValue, fallback_text: &str| -> Vec<String> {
                    match val {
                        MdValue::StringList(items) => items
                            .iter()
                            .map(|s| s.trim().to_owned())
                            .filter(|s| !s.is_empty())
                            .collect(),
                        _ => fallback_text
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect(),
                    }
                };
                let mut merged = extract_list(&dst_prop.value, &dst_prop.text);
                let mut seen: HashSet<String> = merged
                    .iter()
                    .map(|item| to_lower(&nfc(item.trim().trim_start_matches('#'))))
                    .collect();
                let mut added_any = false;
                for item in extract_list(&sp.value, &sp.text) {
                    let key = to_lower(&nfc(item.trim().trim_start_matches('#')));
                    if !key.is_empty() && seen.insert(key) {
                        merged.push(item);
                        added_any = true;
                    }
                }
                if added_any {
                    let res = set_page_property(
                        &dst_content,
                        dst_prop.source,
                        &dst_prop.key,
                        &MdValue::StringList(merged),
                        sp.kind,
                    );
                    if res.status == PropertyEditStatus::Changed {
                        dst_content = res.content;
                    }
                }
            }
        } else {
            let res = set_page_property(
                &dst_content,
                dst_props.add_target(),
                &sp.key,
                &sp.value,
                sp.kind,
            );
            if res.status == PropertyEditStatus::Changed {
                dst_content = res.content;
            }
        }
    }

    let src_body = strip_frontmatter_body(&src_content).trim();
    if !src_body.is_empty() {
        let src_title = index
            .note(&source)
            .map(|n| n.title.clone())
            .unwrap_or_else(|| paths::page_title(&source).to_string());
        if !dst_content.ends_with(['\n', '\r']) && !dst_content.is_empty() {
            dst_content.push_str(eol);
        }
        dst_content.push_str(eol);
        dst_content.push_str("## ");
        dst_content.push_str(&src_title);
        dst_content.push_str(eol);
        dst_content.push_str(eol);
        let body: Vec<&str> = src_body.lines().collect();
        dst_content.push_str(&body.join(eol));
        dst_content.push_str(eol);
    }

    // Plan link rewrites across the vault before deleting source
    let moves = vec![FileMove {
        from: source.clone(),
        to: target.clone(),
    }];
    let plan = index.plan_relocation(&moves);
    let mut updated_links = 0usize;
    for file in plan.files() {
        if file.path == source || file.path == target {
            continue;
        }
        // A note that is not UTF-8 (or cannot be read) keeps its links rather than its letters.
        if let Ok(Some(raw)) = read_utf8_for_edit(vault, &file.path) {
            let rewritten = plan.rewrite(&file.path, &raw);
            if rewritten != raw && vault.write_text(&file.path, &rewritten, ChangeSource::User) {
                updated_links += file.links.max(1);
            }
        }
    }

    if !vault.write_text(&target, &dst_content, ChangeSource::User) {
        return Err(RpcError::io(vault.error_string().to_string()));
    }

    let delete_source = params.delete_source.unwrap_or(true);
    let mut deleted = false;
    if delete_source {
        let del = delete_path(vault, &source, ChangeSource::User);
        if del.problem.is_ok() {
            deleted = true;
            own_habit_days_of(fs, vault, index, std::slice::from_ref(&source));
        }
    }
    sync_vault_events(vault, index);
    Ok((target, updated_links, deleted))
}

pub fn extract_selection_in_vault(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &PageExtractParams,
) -> Result<(String, String), RpcError> {
    let source = paths::normalize(&params.source_page_id);
    let title = params.title.trim();
    let selection = params.selection.as_str();
    if source.is_empty() || title.is_empty() || selection.trim().is_empty() {
        return Err(RpcError::invalid_params(
            "sourcePageId, title, and non-empty selection are required",
        ));
    }
    // An encrypted note's file is ciphertext JSON: the (plaintext) selection is never found in it,
    // the link appended to it would leave a note no password unlocks, and the new page would hold
    // the secret in plain text. Refused before any read or write, like `page.merge`.
    if is_encrypted_note_path(&source) {
        return Err(RpcError::invalid_params(
            "Cannot extract from an encrypted .mdenc note; decrypt it first",
        ));
    }
    // Strict: the source is written back (the selection becomes a link).
    let src_content = read_utf8_for_edit(vault, &source)?
        .ok_or_else(|| RpcError::not_found(format!("Source page not found: {source}")))?;

    // `folderId` given: that folder ("" the root); otherwise the notebook's new-pages folder.
    let folder = params.folder_id.as_deref().map(paths::normalize);
    let plan = planned_page(vault, title, folder.as_deref());
    if !plan.problem.is_ok() || plan.wanted.is_empty() {
        return Err(RpcError::io(format!(
            "Cannot create extracted page '{title}'"
        )));
    }
    // Always a page of its own: `Vault::create` picks "Zakupy 2.md" when "Zakupy.md" is taken in
    // any letter case, where `create_page` would hand back the case twin for us to write over.
    let new_body = format!("{}\n", selection.trim());
    let created = vault.create(&plan.wanted, &new_body, ChangeSource::User);
    if created.is_empty() {
        return Err(RpcError::io(vault.error_string().to_string()));
    }
    sync_vault_events(vault, index);

    // The link names the page just created ("Zakupy 2", not the title asked for).
    let target = index
        .link_target(&created, &source)
        .unwrap_or_else(|| paths::strip_markdown_extension(&created).to_owned());
    let link_text = if params.embed.unwrap_or(false) {
        format!("![[{target}]]")
    } else {
        format!("[[{target}]]")
    };
    let updated_src = if let Some(pos) = src_content.find(selection) {
        let mut out = String::with_capacity(src_content.len());
        out.push_str(&src_content[..pos]);
        out.push_str(&link_text);
        out.push_str(&src_content[pos + selection.len()..]);
        out
    } else {
        let mut out = src_content;
        if !out.ends_with('\n') && !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&link_text);
        out.push('\n');
        out
    };
    if !vault.write_text(&source, &updated_src, ChangeSource::User) {
        return Err(RpcError::io(vault.error_string().to_string()));
    }
    sync_vault_events(vault, index);
    Ok((source, created))
}

// ---- Unique Note Creator (Zettelkasten) & Random Note & Link Mention ----------------------------

pub fn format_moment_pattern(pattern: &str, now: DateTime) -> String {
    let year = now.year();
    let month = now.month();
    let day = now.day();
    let hour = now.hour();
    let minute = now.minute();
    let second = now.second();
    // Order matters: longest tokens first
    pattern
        .replace("YYYY", &format!("{year:04}"))
        .replace("yyyy", &format!("{year:04}"))
        .replace("YY", &format!("{:02}", year % 100))
        .replace("MM", &format!("{month:02}"))
        .replace("DD", &format!("{day:02}"))
        .replace("dd", &format!("{day:02}"))
        .replace("HH", &format!("{hour:02}"))
        .replace("hh", &format!("{hour:02}"))
        .replace("mm", &format!("{minute:02}"))
        .replace("ss", &format!("{second:02}"))
}

pub fn create_unique_note_path(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    now: DateTime,
    title_suffix: Option<&str>,
    folder_override: Option<&str>,
    template_override: Option<&str>,
) -> Result<String, RpcError> {
    let cfg = read_json_with_fallback(
        fs,
        vault,
        ".brulion/unique-note.json",
        ".obsidian/zk-prefixer.json",
    );
    let format_str = cfg
        .as_ref()
        .and_then(|v| v.get("format").and_then(JsonValue::as_str))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("YYYYMMDDHHmm");
    let cfg_folder = cfg
        .as_ref()
        .and_then(|v| v.get("folder").and_then(JsonValue::as_str))
        .unwrap_or("");
    let cfg_template = cfg
        .as_ref()
        .and_then(|v| v.get("template").and_then(JsonValue::as_str))
        .unwrap_or("");

    let folder = folder_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg_folder);
    let mut stamp = format_moment_pattern(format_str, now);
    if let Some(suffix) = title_suffix.map(str::trim).filter(|s| !s.is_empty()) {
        stamp.push(' ');
        stamp.push_str(suffix);
    }

    // Ensure unique filename by incrementing suffix on collision
    let mut candidate_title = stamp.clone();
    for attempt in 1..=99 {
        let candidate_path = if folder.is_empty() {
            format!("{candidate_title}.md")
        } else {
            format!("{}/{candidate_title}.md", folder.trim_end_matches('/'))
        };
        // Free in any letter case: `create_page` hands back a case twin instead of a new note.
        if !vault.exists(&candidate_path)
            && !planned_page(vault, &candidate_title, Some(folder)).existing
        {
            break;
        }
        candidate_title = format!("{stamp}-{attempt:02}");
    }

    // `folder` ("" the root) is where the candidate was checked to be free.
    let created = create_page(
        vault,
        &candidate_title,
        Some(folder),
        None,
        "",
        ChangeSource::User,
    );
    if !created.problem.is_ok() || created.path.is_empty() || created.existing {
        return Err(RpcError::io(format!(
            "Cannot create unique note '{candidate_title}'"
        )));
    }

    let tmpl = template_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| (!cfg_template.trim().is_empty()).then_some(cfg_template.trim()));
    if let Some(tmpl_path) = tmpl {
        let norm_tmpl = if tmpl_path.ends_with(".md") {
            paths::normalize(tmpl_path)
        } else {
            paths::normalize(&format!("{tmpl_path}.md"))
        };
        if let Some(raw_tmpl) = vault.read_text(&norm_tmpl) {
            let (expanded, _) = expand_template_text(&raw_tmpl, &candidate_title, now);
            let _ = vault.write_text(&created.path, &expanded, ChangeSource::User);
        }
    }

    sync_vault_events(vault, index);
    Ok(created.path)
}

pub fn pick_random_page(
    index: &VaultIndex,
    params: &PageRandomParams,
    seed: u64,
) -> PageRandomResult {
    let exclude = params.exclude_page_id.as_deref().map(paths::normalize);
    let folder = params
        .folder_id
        .as_deref()
        .map(paths::normalize)
        .filter(|s| !s.is_empty());
    let tag_filter = params
        .tag
        .as_deref()
        .map(|t| t.trim().trim_start_matches('#').to_lowercase())
        .filter(|s| !s.is_empty());

    let mut candidates: Vec<(String, String)> = Vec::new();
    for path in index.paths().iter() {
        let p = path.as_ref();
        if exclude.as_deref() == Some(p) {
            continue;
        }
        if let Some(ref f) = folder {
            let dir = paths::dirname(p);
            if !dir.eq_ignore_ascii_case(f)
                && !dir
                    .to_ascii_lowercase()
                    .starts_with(&format!("{}/", f.to_ascii_lowercase()))
            {
                continue;
            }
        }
        let note = index.note(p);
        if let Some(ref want_tag) = tag_filter {
            let has = note.is_some_and(|n| {
                n.tags.iter().any(|t| {
                    let lt = t.to_lowercase();
                    lt == *want_tag || lt.starts_with(&format!("{want_tag}/"))
                })
            });
            if !has {
                continue;
            }
        }
        let title = note
            .map(|n| n.title.clone())
            .unwrap_or_else(|| paths::page_title(p).to_string());
        candidates.push((p.to_string(), title));
    }

    if candidates.is_empty() {
        return PageRandomResult {
            page_id: None,
            title: None,
        };
    }
    let idx = (seed as usize) % candidates.len();
    let (page_id, title) = candidates.swap_remove(idx);
    PageRandomResult {
        page_id: Some(page_id),
        title: Some(title),
    }
}

pub fn link_unlinked_mention(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &PageLinkMentionParams,
) -> Result<PageLinkMentionResult, RpcError> {
    let source = paths::normalize(&params.source_page_id);
    let target = paths::normalize(&params.target_page_id);
    // Strict: the source is written back with the link.
    let content = read_utf8_for_edit(vault, &source)?
        .ok_or_else(|| RpcError::not_found(format!("Source page not found: {source}")))?;
    let target_title = index
        .note(&target)
        .map(|n| n.title.clone())
        .unwrap_or_else(|| paths::page_title(&target).to_string());
    if target_title.trim().is_empty() {
        return Err(RpcError::invalid_params("Target page has empty title"));
    }

    // Build candidate names (title + aliases)
    let mut names = vec![target_title.clone()];
    if let Some(n) = index.note(&target) {
        for alias in &n.aliases {
            if !alias.trim().is_empty() && !names.iter().any(|x| x.eq_ignore_ascii_case(alias)) {
                names.push(alias.clone());
            }
        }
    }

    let snippet_hint = params
        .snippet
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut lines: Vec<String> = content.split('\n').map(str::to_owned).collect();
    let skip_lines = compute_protected_markdown_lines(&lines);
    let mut linked = false;

    for (idx, line) in lines.iter_mut().enumerate() {
        if skip_lines[idx] {
            continue;
        }
        if let Some(hint) = snippet_hint
            && !line.contains(hint)
            && !fold_key(line).contains(&fold_key(hint))
        {
            continue;
        }
        if let Some(replaced) = replace_first_plain_mention(line, &names, &target_title) {
            *line = replaced;
            linked = true;
            break;
        }
    }

    // Fallback: scan all non-protected lines if snippet hint shifted
    if !linked {
        for (idx, line) in lines.iter_mut().enumerate() {
            if skip_lines[idx] {
                continue;
            }
            if let Some(replaced) = replace_first_plain_mention(line, &names, &target_title) {
                *line = replaced;
                linked = true;
                break;
            }
        }
    }

    if linked {
        let updated = lines.join("\n");
        if !vault.write_text(&source, &updated, ChangeSource::User) {
            return Err(RpcError::io(vault.error_string().to_string()));
        }
        sync_vault_events(vault, index);
    }

    Ok(PageLinkMentionResult {
        linked,
        source_page_id: source,
    })
}

fn parse_fence_marker(line: &str) -> Option<(u8, usize, &str)> {
    let trimmed = line.trim_end_matches('\r').trim_start();
    let first = *trimmed.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let len = trimmed.bytes().take_while(|&b| b == first).count();
    if len < 3 {
        return None;
    }
    Some((first, len, &trimmed[len..]))
}

/// Marks lines inside YAML frontmatter (`--- ... ---`) or fenced code blocks (```` ``` ```` / `~~~`).
fn compute_protected_markdown_lines(lines: &[String]) -> Vec<bool> {
    let mut skip = vec![false; lines.len()];
    let mut idx = 0usize;

    // Leading YAML frontmatter (`---` on line 0 until closing `---` or `...`).
    if let Some(first) = lines.first()
        && first.trim_end_matches('\r').trim() == "---"
        && let Some(close_rel) = lines[1..].iter().position(|l| {
            let t = l.trim_end_matches('\r').trim();
            t == "---" || t == "..."
        })
    {
        let close_idx = 1 + close_rel;
        for slot in &mut skip[..=close_idx] {
            *slot = true;
        }
        idx = close_idx + 1;
    }

    let mut active_fence: Option<(u8, usize)> = None;
    while idx < lines.len() {
        let line = &lines[idx];
        if let Some((fence_ch, fence_len)) = active_fence {
            skip[idx] = true;
            if let Some((ch, len, rest)) = parse_fence_marker(line)
                && ch == fence_ch
                && len >= fence_len
                && rest.trim().is_empty()
            {
                active_fence = None;
            }
        } else if let Some((ch, len, rest)) = parse_fence_marker(line)
            && (ch == b'~' || !rest.contains('`'))
        {
            skip[idx] = true;
            active_fence = Some((ch, len));
        }
        idx += 1;
    }
    skip
}

/// Computes inline code spans (`...`, ``...``), wikilinks (`[[...]]`), markdown link destinations
/// (`](...)`), and bare URLs (`http://...`, `https://...`) on a single line as byte ranges.
fn protected_inline_ranges(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let n = bytes.len();
    let mut ranges = Vec::new();
    let mut i = 0usize;

    while i < n {
        // Inline code span: N backticks closed by matching N backticks.
        if bytes[i] == b'`' {
            let start = i;
            let ticks = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            i += ticks;
            let mut found_close = None;
            while i < n {
                if bytes[i] == b'`' {
                    let run = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                    i += run;
                    if run == ticks {
                        found_close = Some(i);
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            if let Some(end) = found_close {
                ranges.push((start, end));
                continue;
            }
            // Unclosed backticks: not a code span, resume right after opening run.
            i = start + ticks;
            continue;
        }

        // Wikilink `[[...]]` (and embed `![[...]]`).
        if bytes[i..].starts_with(b"[[") {
            let start = i;
            if let Some(rel) = line[i + 2..].find("]]") {
                let end = i + 2 + rel + 2;
                ranges.push((start, end));
                i = end;
                continue;
            }
            // Unclosed `[[`: protect remainder of line so we don't nest brackets.
            ranges.push((start, n));
            break;
        }

        // Markdown link destination `](...)`.
        if bytes[i..].starts_with(b"](") {
            let start = i + 2;
            let mut j = start;
            let mut depth = 0usize;
            while j < n {
                match bytes[j] {
                    b'(' => depth += 1,
                    b')' => {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    }
                    b'\r' | b'\n' => break,
                    _ => {}
                }
                j += 1;
            }
            if j < n && bytes[j] == b')' {
                ranges.push((start, j));
                i = j + 1;
                continue;
            }
        }

        // Bare HTTP(S) URL.
        if bytes[i..].starts_with(b"http://") || bytes[i..].starts_with(b"https://") {
            let start = i;
            let mut j = i;
            while j < n {
                let ch = line[j..].chars().next().expect("valid utf-8 boundary");
                if ch.is_whitespace() || matches!(ch, ')' | ']' | '>' | '"' | '\'') {
                    break;
                }
                j += ch.len_utf8();
            }
            ranges.push((start, j));
            i = j;
            continue;
        }

        i += line[i..].chars().next().map_or(1, char::len_utf8);
    }

    ranges
}

fn replace_first_plain_mention(line: &str, names: &[String], target_title: &str) -> Option<String> {
    let protected = protected_inline_ranges(line);

    // Lowercase char-by-char while tracking the exact original UTF-8 byte span for every byte
    // emitted into `lower_line`. This avoids slicing `line` with offsets from `to_lowercase()`
    // when case folding changes UTF-8 length (e.g., `İ` -> `i\u{307}`, `ẞ` -> `ß`, `K` -> `k`).
    let mut lower_line = String::with_capacity(line.len());
    let mut orig_spans: Vec<(usize, usize)> = Vec::with_capacity(line.len());
    for (byte_idx, ch) in line.char_indices() {
        let orig_end = byte_idx + ch.len_utf8();
        for lower_ch in ch.to_lowercase() {
            let mut buf = [0u8; 4];
            let encoded = lower_ch.encode_utf8(&mut buf);
            lower_line.push_str(encoded);
            for _ in 0..encoded.len() {
                orig_spans.push((byte_idx, orig_end));
            }
        }
    }

    let target_lower = target_title.to_lowercase();

    for name in names {
        let needle = name.to_lowercase();
        if needle.is_empty() {
            continue;
        }
        let mut start_search = 0usize;
        while start_search < lower_line.len()
            && let Some(rel) = lower_line[start_search..].find(&needle)
        {
            let pos = start_search + rel;
            let end = pos + needle.len();
            let next_step = lower_line[pos..].chars().next().map_or(1, char::len_utf8);

            // Require match boundaries to align with complete original characters (no half-split `İ`).
            let aligns_start = pos == 0 || orig_spans[pos] != orig_spans[pos - 1];
            let aligns_end = end == lower_line.len() || orig_spans[end] != orig_spans[end - 1];
            if !aligns_start || !aligns_end {
                start_search = pos + next_step;
                continue;
            }

            let orig_start = orig_spans[pos].0;
            let orig_end = orig_spans[end - 1].1;

            // Skip any match overlapping inline code, existing `[[...]]`, URLs, or link targets.
            if protected
                .iter()
                .any(|&(ps, pe)| orig_start < pe && orig_end > ps)
            {
                start_search = end;
                continue;
            }

            // Check word boundaries on the original text.
            let left_ok = orig_start == 0
                || line[..orig_start]
                    .chars()
                    .next_back()
                    .is_some_and(|c| !c.is_alphanumeric());
            let right_ok = orig_end >= line.len()
                || line[orig_end..]
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_alphanumeric());
            if left_ok && right_ok {
                let matched = &line[orig_start..orig_end];
                let replacement = if matched.to_lowercase() == target_lower {
                    format!("[[{matched}]]")
                } else {
                    format!("[[{target_title}|{matched}]]")
                };
                let mut out = String::with_capacity(line.len() + replacement.len());
                out.push_str(&line[..orig_start]);
                out.push_str(&replacement);
                out.push_str(&line[orig_end..]);
                return Some(out);
            }
            start_search = pos + next_step;
        }
    }
    None
}

// ---- Save Base64 Attachment (Audio Recorder, Drag-and-Drop, Clipboard Paste) --------------------

fn decode_base64(input: &str) -> Result<Vec<u8>, RpcError> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return Err(RpcError::invalid_params("Invalid base64 payload length"));
    }
    let decode_byte = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let a = decode_byte(chunk[0])
            .ok_or_else(|| RpcError::invalid_params("Invalid base64 character"))?;
        let b = decode_byte(chunk[1])
            .ok_or_else(|| RpcError::invalid_params("Invalid base64 character"))?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = decode_byte(chunk[2])
                .ok_or_else(|| RpcError::invalid_params("Invalid base64 character"))?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = decode_byte(chunk[3])
                    .ok_or_else(|| RpcError::invalid_params("Invalid base64 character"))?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

/// How many `-N` suffixes [`save_base64_attachment`] tries before it gives up (never
/// overwriting the last one).
const ATTACHMENT_NAME_ATTEMPTS: u32 = 100_000;

/// The file name an attachment is saved under, or `None` when nothing usable is left.
///
/// The name lands inside `![[…]]`, so what the link syntax reads (docs/SYNTAX.md §2) goes:
/// `#` and `^` (a heading or block fragment), `|` (a display text), `[` and `]` (the brackets).
/// Control characters (a line break) become spaces, runs of whitespace one space, and leading or
/// trailing dots and spaces are trimmed (a hidden file, a name Windows cannot hold). Every other
/// character — Polish letters, a `..` inside the name — is kept.
fn sanitize_attachment_name(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if matches!(c, '#' | '^' | '|' | '[' | ']') {
            continue;
        }
        let c = if c.is_control() || c.is_whitespace() {
            ' '
        } else {
            c
        };
        if c == ' ' && out.ends_with(' ') {
            continue;
        }
        out.push(c);
    }
    let name = out.trim_matches(|c: char| c == '.' || c == ' ');
    (!name.is_empty()).then(|| name.to_owned())
}

/// Writes `bytes` to a new file `folder/stem.ext` (or the first free `stem-1.ext`,
/// `stem-2.ext`, …) through the vault, which tracks it, so the returned path resolves at once.
/// A file already there is never truncated: a name taken in the vault or on the disk is skipped,
/// and [`Vault::create_binary`] itself never writes over a taken path.
fn write_new_attachment(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    folder: &str,
    name: &str,
    bytes: &[u8],
) -> Result<String, RpcError> {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    };
    let root = vault.root_path().to_owned();
    for i in 0..ATTACHMENT_NAME_ATTEMPTS {
        let file = match (i, ext) {
            (0, _) => name.to_owned(),
            (_, Some(ext)) => format!("{stem}-{i}.{ext}"),
            (_, None) => format!("{stem}-{i}"),
        };
        let candidate = if folder.is_empty() {
            file
        } else {
            format!("{folder}/{file}")
        };
        if vault.exists(&candidate) || fs.metadata(&join_abs(&root, &candidate)).is_some() {
            continue;
        }
        let saved = vault.create_binary(&candidate, bytes, ChangeSource::User);
        if saved.is_empty() {
            return Err(RpcError::io(format!(
                "Cannot save attachment '{candidate}': {}",
                vault.error_string()
            )));
        }
        return Ok(saved);
    }
    Err(RpcError::io(format!(
        "No free name left for attachment '{name}' in '{folder}'"
    )))
}

pub fn save_base64_attachment(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &PageSaveAttachmentParams,
) -> Result<PageSaveAttachmentResult, RpcError> {
    // A single path segment: no separator, and `.`/`..` only as a whole name are refused
    // (`Raport..final.pdf` is a fine name).
    let raw_name = params.filename.trim();
    if raw_name.contains(['/', '\\']) || raw_name == "." || raw_name == ".." {
        return Err(RpcError::invalid_params("Invalid attachment filename"));
    }
    let name = sanitize_attachment_name(raw_name)
        .ok_or_else(|| RpcError::invalid_params("Invalid attachment filename"))?;
    let payload = params
        .base64_data
        .split_once(",")
        .map_or(params.base64_data.as_str(), |(_, rhs)| rhs);
    let bytes = decode_base64(payload)?;
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(RpcError::invalid_params("Attachment exceeds 32 MiB limit"));
    }

    let folder = if let Some(raw_folder) = params.folder_id.as_deref() {
        let resolved = crate::vault_ops::resolve_folder_path(raw_folder, vault.config())?;
        if !resolved.is_empty() {
            let lower = resolved.to_ascii_lowercase();
            if paths::is_ignored(&resolved)
                || resolved.split('/').any(|seg| seg.starts_with('.'))
                || lower == brulion_vault::TRASH_FOLDER
                || lower.starts_with(&format!("{}/", brulion_vault::TRASH_FOLDER))
                || lower == ".brulion"
                || lower.starts_with(".brulion/")
                || lower == ".git"
                || lower.starts_with(".git/")
            {
                return Err(RpcError::invalid_params(format!(
                    "Cannot import file into protected folder '{resolved}'"
                )));
            }
        }
        resolved
    } else {
        let cfg = vault.config().attachments_folder.trim();
        if cfg.is_empty() {
            "assets".to_string()
        } else {
            paths::normalize(cfg)
        }
    };

    let target_page_id = params
        .page_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(paths::normalize);
    if let Some(pid) = target_page_id.as_deref()
        && is_encrypted_note_path(pid)
    {
        return Err(RpcError::invalid_params(
            "Cannot automatically append attachment link into an encrypted .mdenc note",
        ));
    }
    // The note the link goes into is read before anything is written: a missing one is an
    // error, not an attachment saved with a link reported as appended.
    // It is read strictly, also before the attachment is written: a note that is not UTF-8
    // would be written back with U+FFFD in its letters, and one that cannot be read is no
    // missing page — either refuses the call with no attachment left behind.
    let page_content = match target_page_id.as_deref() {
        Some(pid) => Some(
            read_utf8_for_edit(vault, pid)?
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {pid}")))?,
        ),
        None => None,
    };

    let rel_path = write_new_attachment(fs, vault, &folder, &name, &bytes)?;

    let embed_markdown = format!("![[{rel_path}]]");
    if let (Some(page_id), Some(mut content)) = (target_page_id.as_deref(), page_content) {
        let dialect = dialect_config(vault.config());
        let is_journal = journal_date_from_path(page_id, &dialect).is_some();
        let mode = resolve_note_mode(&content, is_journal, &dialect).mode;
        if !content.ends_with('\n') && !content.is_empty() {
            content.push('\n');
        }
        if mode == MdNoteMode::Outline {
            content.push_str("- ");
        }
        content.push_str(&embed_markdown);
        content.push('\n');
        if !vault.write_text(page_id, &content, ChangeSource::User) {
            // Nothing points at the file: take it away again rather than leave an orphan.
            vault.remove_permanently(&rel_path, ChangeSource::User);
            sync_vault_events(vault, index);
            return Err(RpcError::io(format!(
                "Cannot append the attachment link to '{page_id}'"
            )));
        }
    }

    sync_vault_events(vault, index);
    Ok(PageSaveAttachmentResult {
        path: rel_path,
        embed_markdown,
        size_bytes: bytes.len() as u64,
    })
}

// ---- Templates Insert (`templates.insert`) ------------------------------------------------------

pub fn expand_template_text(raw: &str, title: &str, now: DateTime) -> (String, Option<usize>) {
    expand_template_text_with_vars(raw, title, now, None)
}

pub fn expand_template_text_with_vars(
    raw: &str,
    title: &str,
    now: DateTime,
    variable: Option<brulion_markdown::templates::TemplateVariable<'_>>,
) -> (String, Option<usize>) {
    let date_iso = iso_date(now.date());
    let time_hm = format!("{:02}:{:02}", now.hour(), now.minute());
    let mut out = raw
        .replace("{{title}}", title)
        .replace("{{date}}", &date_iso)
        .replace("{{time}}", &time_hm);

    // Support {{date:FORMAT}}, {{time:FORMAT}} (Moment.js + Qt tokens), and
    // {{extension/variable args}} (Unicode/Polish diacritics preserved).
    let mut result = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(start) = rest.find("{{") {
        result.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let written = &rest[start..start + 2 + end + 2];
            let token = after[..end].trim();
            if let Some(fmt) = token
                .strip_prefix("date:")
                .or_else(|| token.strip_prefix("time:"))
            {
                result.push_str(&format_moment_pattern(fmt.trim(), now));
            } else if let Some(var_fn) = variable
                && let Some((ext_id, name_and_args)) = parse_extension_template_var(token)
            {
                let (var_name, args) = match name_and_args.find([' ', '\t']) {
                    Some(pos) => (name_and_args[..pos].trim(), name_and_args[pos..].trim()),
                    None => (name_and_args.trim(), ""),
                };
                if brulion_markdown::is_macro_name(var_name)
                    && let Some(val) = var_fn(&ext_id.to_ascii_lowercase(), var_name, args)
                {
                    result.push_str(&val);
                } else {
                    result.push_str(written);
                }
            } else {
                result.push_str(written);
            }
            rest = &after[end + 2..];
        } else {
            result.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    result.push_str(rest);
    out = result;

    let cursor_offset = out.find("{{cursor}}").inspect(|_| {
        out = out.replacen("{{cursor}}", "", 1);
    });
    (out, cursor_offset)
}

fn parse_extension_template_var(token: &str) -> Option<(&str, &str)> {
    let (ext_id, rest) = token.split_once('/')?;
    if ext_id.is_empty()
        || !ext_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let trimmed = rest.trim_start();
    if trimmed.is_empty() || trimmed.contains(['\r', '\n', '{', '}']) {
        return None;
    }
    let name = trimmed.split([' ', '\t']).next().unwrap_or_default();
    if name.is_empty() || name.contains('/') {
        return None;
    }
    Some((ext_id, trimmed))
}

#[allow(dead_code)]
pub fn expand_template_for_insert(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &TemplatesInsertParams,
    now: DateTime,
) -> Result<TemplatesInsertResult, RpcError> {
    expand_template_for_insert_with_vars(vault, index, params, now, None)
}

pub fn expand_template_for_insert_with_vars(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &TemplatesInsertParams,
    now: DateTime,
    variable: Option<brulion_markdown::templates::TemplateVariable<'_>>,
) -> Result<TemplatesInsertResult, RpcError> {
    let raw_path = params.template_path.trim();
    if raw_path.is_empty() {
        return Err(RpcError::invalid_params("templatePath is required"));
    }
    let norm = paths::normalize(raw_path);
    let raw = vault
        .read_text(&norm)
        .ok_or_else(|| RpcError::not_found(format!("Template not found: {norm}")))?;

    let title = params
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            params.page_id.as_deref().map(|pid| {
                index
                    .note(pid)
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| paths::page_title(pid).to_string())
            })
        })
        .unwrap_or_else(|| "Untitled".to_string());

    let (expanded, cursor_byte_offset) =
        expand_template_text_with_vars(&raw, &title, now, variable);
    let cursor_offset = cursor_byte_offset.map(|b| byte_to_utf16_offset(&expanded, b));
    Ok(TemplatesInsertResult {
        expanded,
        cursor_offset,
    })
}

// ---- CSS Snippets Manager (`.brulion/snippets/*.css` + `.obsidian/snippets/*.css`) --------------

fn load_enabled_snippets(fs: &dyn VaultFs, vault: &Vault) -> HashSet<String> {
    let mut set = HashSet::new();
    let Some(val) = read_json_with_fallback(
        fs,
        vault,
        ".brulion/appearance.json",
        ".obsidian/appearance.json",
    ) else {
        return set;
    };
    if let Some(arr) = val.get("enabledCssSnippets").and_then(JsonValue::as_array) {
        for item in arr {
            if let Some(s) = item.as_str() {
                set.insert(
                    s.trim()
                        .strip_suffix(".css")
                        .unwrap_or(s.trim())
                        .to_string(),
                );
            }
        }
    }
    set
}

fn save_enabled_snippets(
    fs: &dyn VaultFs,
    vault: &Vault,
    enabled: &HashSet<String>,
) -> Result<(), RpcError> {
    let mut obj = read_json_with_fallback(
        fs,
        vault,
        ".brulion/appearance.json",
        ".obsidian/appearance.json",
    )
    .and_then(|v| v.as_object().cloned())
    .unwrap_or_default();
    let mut names: Vec<String> = enabled.iter().cloned().collect();
    names.sort();
    obj.insert(
        "enabledCssSnippets".to_string(),
        JsonValue::Array(names.into_iter().map(JsonValue::String).collect()),
    );
    let json = serde_json::to_string_pretty(&JsonValue::Object(obj))
        .map_err(|e| RpcError::internal(e.to_string()))?;
    write_vault_dot_text(fs, vault, ".brulion/appearance.json", &json)
}

pub fn list_snippets(fs: &dyn VaultFs, vault: &Vault) -> SnippetsListResult {
    let enabled = load_enabled_snippets(fs, vault);
    let mut map: BTreeMap<String, CssSnippetDto> = BTreeMap::new();

    for (folder, source) in [
        (".obsidian/snippets", "obsidian"),
        (".brulion/snippets", "brulion"),
    ] {
        let abs_dir = join_abs(vault.root_path(), folder);
        let Ok(entries) = fs.read_dir(&abs_dir) else {
            continue;
        };
        for entry_name in entries {
            if !entry_name.to_ascii_lowercase().ends_with(".css") {
                continue;
            }
            let stem = entry_name
                .strip_suffix(".css")
                .or_else(|| entry_name.strip_suffix(".CSS"))
                .unwrap_or(&entry_name)
                .to_string();
            let rel = format!("{folder}/{entry_name}");
            let Some(css) = read_vault_dot_text(fs, vault, &rel) else {
                continue;
            };
            map.insert(
                stem.clone(),
                CssSnippetDto {
                    name: stem.clone(),
                    enabled: enabled.contains(&stem),
                    css,
                    source: source.to_string(),
                },
            );
        }
    }

    SnippetsListResult {
        snippets: map.into_values().collect(),
    }
}

pub fn save_snippet(
    fs: &dyn VaultFs,
    vault: &Vault,
    params: &SnippetsSaveParams,
) -> Result<SnippetsListResult, RpcError> {
    let name = sanitize_snippet_name(&params.name)?;
    if params.css.len() > MAX_SNIPPET_BYTES {
        return Err(RpcError::invalid_params(
            "CSS snippet exceeds 512 KiB limit",
        ));
    }
    let rel = format!(".brulion/snippets/{name}.css");
    write_vault_dot_text(fs, vault, &rel, &params.css)?;
    if let Some(en) = params.enabled {
        let mut enabled = load_enabled_snippets(fs, vault);
        if en {
            enabled.insert(name);
        } else {
            enabled.remove(&name);
        }
        save_enabled_snippets(fs, vault, &enabled)?;
    }
    Ok(list_snippets(fs, vault))
}

pub fn toggle_snippet(
    fs: &dyn VaultFs,
    vault: &Vault,
    params: &SnippetsToggleParams,
) -> Result<SnippetsListResult, RpcError> {
    let name = sanitize_snippet_name(&params.name)?;
    let mut enabled = load_enabled_snippets(fs, vault);
    if params.enabled {
        enabled.insert(name);
    } else {
        enabled.remove(&name);
    }
    save_enabled_snippets(fs, vault, &enabled)?;
    Ok(list_snippets(fs, vault))
}

pub fn delete_snippet(
    fs: &dyn VaultFs,
    vault: &Vault,
    params: &SnippetsDeleteParams,
) -> Result<SnippetsListResult, RpcError> {
    let name = sanitize_snippet_name(&params.name)?;
    let abs = join_abs(vault.root_path(), &format!(".brulion/snippets/{name}.css"));
    let _ = fs.remove_file(&abs);
    let mut enabled = load_enabled_snippets(fs, vault);
    if enabled.remove(&name) {
        save_enabled_snippets(fs, vault, &enabled)?;
    }
    Ok(list_snippets(fs, vault))
}

// ---- Hotkeys Persistence (`.brulion/hotkeys.json` / `.obsidian/hotkeys.json`) -------------------

pub fn list_hotkeys(fs: &dyn VaultFs, vault: &Vault) -> HotkeysListResult {
    let mut bindings = Vec::new();
    let Some(val) =
        read_json_with_fallback(fs, vault, ".brulion/hotkeys.json", ".obsidian/hotkeys.json")
    else {
        return HotkeysListResult { bindings };
    };
    if let Some(obj) = val.as_object() {
        for (cmd_id, v) in obj {
            if let Some(s) = v.as_str() {
                bindings.push(HotkeyBindingDto {
                    command_id: cmd_id.clone(),
                    keys: s.to_string(),
                });
            } else if let Some(arr) = v.as_array()
                && let Some(first) = arr.first().and_then(JsonValue::as_object)
            {
                let mut parts: Vec<String> = first
                    .get("modifiers")
                    .and_then(JsonValue::as_array)
                    .map(|mods| {
                        mods.iter()
                            .filter_map(JsonValue::as_str)
                            .map(|m| if m == "Mod" { "Ctrl" } else { m }.to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(k) = first.get("key").and_then(JsonValue::as_str) {
                    parts.push(k.to_string());
                }
                if !parts.is_empty() {
                    bindings.push(HotkeyBindingDto {
                        command_id: cmd_id.clone(),
                        keys: parts.join("+"),
                    });
                }
            }
        }
    }
    bindings.sort_by(|a, b| a.command_id.cmp(&b.command_id));
    HotkeysListResult { bindings }
}

pub fn set_hotkey(
    fs: &dyn VaultFs,
    vault: &Vault,
    params: &HotkeysSetParams,
) -> Result<HotkeysListResult, RpcError> {
    let cmd = params.command_id.trim();
    if cmd.is_empty() {
        return Err(RpcError::invalid_params("commandId is required"));
    }
    let mut obj =
        read_json_with_fallback(fs, vault, ".brulion/hotkeys.json", ".obsidian/hotkeys.json")
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();

    match params
        .keys
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(keys) => {
            obj.insert(cmd.to_string(), JsonValue::String(keys.to_string()));
        }
        None => {
            obj.remove(cmd);
        }
    }
    let json = serde_json::to_string_pretty(&JsonValue::Object(obj))
        .map_err(|e| RpcError::internal(e.to_string()))?;
    write_vault_dot_text(fs, vault, ".brulion/hotkeys.json", &json)?;
    Ok(list_hotkeys(fs, vault))
}

pub fn reset_all_hotkeys(fs: &dyn VaultFs, vault: &Vault) -> Result<HotkeysListResult, RpcError> {
    write_vault_dot_text(fs, vault, ".brulion/hotkeys.json", "{}\n")?;
    Ok(HotkeysListResult {
        bindings: Vec::new(),
    })
}

// ---- Workspaces Persistence (`.brulion/workspaces.json` / `.obsidian/workspaces.json`) ----------

pub fn list_workspaces(fs: &dyn VaultFs, vault: &Vault) -> WorkspacesListResult {
    let mut workspaces = Vec::new();
    let Some(val) = read_json_with_fallback(
        fs,
        vault,
        ".brulion/workspaces.json",
        ".obsidian/workspaces.json",
    ) else {
        return WorkspacesListResult { workspaces };
    };
    let map = val
        .get("workspaces")
        .and_then(JsonValue::as_object)
        .or_else(|| val.as_object());
    if let Some(obj) = map {
        for (name, v) in obj {
            let (state_json, updated_at) = if let Some(entry) = v.as_object() {
                if let Some(sj) = entry.get("stateJson").and_then(JsonValue::as_str) {
                    (
                        sj.to_string(),
                        entry
                            .get("updatedAt")
                            .and_then(JsonValue::as_str)
                            .unwrap_or("")
                            .to_string(),
                    )
                } else {
                    (v.to_string(), String::new())
                }
            } else {
                (v.to_string(), String::new())
            };
            workspaces.push(WorkspaceLayoutDto {
                name: name.clone(),
                state_json,
                updated_at,
            });
        }
    }
    workspaces.sort_by(|a, b| a.name.cmp(&b.name));
    WorkspacesListResult { workspaces }
}

pub fn save_workspace(
    fs: &dyn VaultFs,
    vault: &Vault,
    params: &WorkspacesSaveParams,
    now: DateTime,
) -> Result<WorkspacesListResult, RpcError> {
    let name = params.name.trim();
    if name.is_empty() {
        return Err(RpcError::invalid_params("Workspace name is required"));
    }
    let mut root = read_json_with_fallback(
        fs,
        vault,
        ".brulion/workspaces.json",
        ".obsidian/workspaces.json",
    )
    .and_then(|v| v.as_object().cloned())
    .unwrap_or_default();
    let mut ws_map = root
        .get("workspaces")
        .and_then(JsonValue::as_object)
        .cloned()
        .unwrap_or_default();

    if params.delete.unwrap_or(false) {
        ws_map.remove(name);
    } else {
        let state_json = params
            .state_json
            .clone()
            .unwrap_or_else(|| "{}".to_string());
        let mut entry = JsonMap::new();
        entry.insert("stateJson".to_string(), JsonValue::String(state_json));
        entry.insert(
            "updatedAt".to_string(),
            JsonValue::String(format!(
                "{} {:02}:{:02}",
                iso_date(now.date()),
                now.hour(),
                now.minute()
            )),
        );
        ws_map.insert(name.to_string(), JsonValue::Object(entry));
    }

    root.insert("workspaces".to_string(), JsonValue::Object(ws_map));
    let json = serde_json::to_string_pretty(&JsonValue::Object(root))
        .map_err(|e| RpcError::internal(e.to_string()))?;
    write_vault_dot_text(fs, vault, ".brulion/workspaces.json", &json)?;
    Ok(list_workspaces(fs, vault))
}

// ---- Graph Config (`.brulion/graph.json` / `.obsidian/graph.json`) & Enhanced Graph -------------

fn default_graph_config() -> GraphConfigDto {
    GraphConfigDto {
        color_groups: Vec::new(),
        show_tags: false,
        show_attachments: false,
        show_orphans: true,
        show_arrows: false,
        center_strength: 0.45,
        repel_strength: 10.0,
        link_strength: 0.8,
        link_distance: 140.0,
    }
}

fn obsidian_rgb_to_hex(rgb: i64) -> String {
    format!("#{:06x}", rgb & 0x00ff_ffff)
}

pub fn load_graph_config(fs: &dyn VaultFs, vault: &Vault) -> GraphConfigDto {
    let mut cfg = default_graph_config();
    let Some(val) =
        read_json_with_fallback(fs, vault, ".brulion/graph.json", ".obsidian/graph.json")
    else {
        return cfg;
    };
    let Some(obj) = val.as_object() else {
        return cfg;
    };
    if let Some(groups) = obj.get("colorGroups").and_then(JsonValue::as_array) {
        for g in groups {
            let Some(go) = g.as_object() else { continue };
            let query = go
                .get("query")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if query.is_empty() {
                continue;
            }
            let color = go
                .get("color")
                .and_then(|c| {
                    c.as_str().map(str::to_owned).or_else(|| {
                        c.as_object()
                            .and_then(|co| co.get("rgb").and_then(JsonValue::as_i64))
                            .map(obsidian_rgb_to_hex)
                    })
                })
                .unwrap_or_else(|| "#ff7a66".to_string());
            cfg.color_groups.push(GraphColorGroupDto { query, color });
        }
    }
    if let Some(b) = obj.get("showTags").and_then(JsonValue::as_bool) {
        cfg.show_tags = b;
    }
    if let Some(b) = obj.get("showAttachments").and_then(JsonValue::as_bool) {
        cfg.show_attachments = b;
    }
    if let Some(b) = obj.get("showOrphans").and_then(JsonValue::as_bool) {
        cfg.show_orphans = b;
    }
    if let Some(b) = obj
        .get("showArrow")
        .or_else(|| obj.get("showArrows"))
        .and_then(JsonValue::as_bool)
    {
        cfg.show_arrows = b;
    }
    if let Some(v) = obj.get("centerStrength").and_then(JsonValue::as_f64) {
        cfg.center_strength = v;
    }
    if let Some(v) = obj.get("repelStrength").and_then(JsonValue::as_f64) {
        cfg.repel_strength = v;
    }
    if let Some(v) = obj.get("linkStrength").and_then(JsonValue::as_f64) {
        cfg.link_strength = v;
    }
    if let Some(v) = obj.get("linkDistance").and_then(JsonValue::as_f64) {
        cfg.link_distance = v;
    }
    cfg
}

pub fn save_graph_config(
    fs: &dyn VaultFs,
    vault: &Vault,
    config: &GraphConfigDto,
) -> Result<GraphConfigDto, RpcError> {
    let json =
        serde_json::to_string_pretty(config).map_err(|e| RpcError::internal(e.to_string()))?;
    write_vault_dot_text(fs, vault, ".brulion/graph.json", &json)?;
    Ok(config.clone())
}

fn normalize_graph_tag(raw: &str) -> String {
    let trimmed = raw.trim_matches('"').trim_start_matches('#');
    to_lower(&nfc(trimmed))
}

fn graph_tag_matches(tag: &str, want: &str) -> bool {
    if want.is_empty() {
        return false;
    }
    let norm = normalize_graph_tag(tag);
    norm == want
        || norm
            .strip_prefix(want)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn node_matches_graph_query(
    node_id: &str,
    node_title: &str,
    is_tag: bool,
    index: &VaultIndex,
    query: &str,
) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let note = index.note(node_id);
    for token in q.split_whitespace() {
        let (negated, tok) = match token.strip_prefix('-') {
            Some(rest) if !rest.is_empty() => (true, rest),
            _ => (false, token),
        };
        let tag_q = if tok
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("tag:"))
        {
            Some(&tok[4..])
        } else {
            tok.strip_prefix('#')
        };
        let matched = if let Some(tag_q) = tag_q {
            let want = normalize_graph_tag(tag_q);
            if is_tag {
                let tag_name = node_id
                    .strip_prefix('#')
                    .or_else(|| node_id.strip_prefix("tag:"))
                    .unwrap_or(node_id);
                graph_tag_matches(tag_name, &want)
            } else {
                note.is_some_and(|n| n.tags.iter().any(|t| graph_tag_matches(t, &want)))
            }
        } else if let Some(path_q) = tok.strip_prefix("path:") {
            let want = path_q.trim_matches('"').to_lowercase();
            node_id.to_lowercase().contains(&want)
        } else if let Some(file_q) = tok.strip_prefix("file:") {
            let want = file_q.trim_matches('"').to_lowercase();
            node_title.to_lowercase().contains(&want)
        } else {
            let want = fold_key(tok);
            fold_key(node_id).contains(&want) || fold_key(node_title).contains(&want)
        };
        if negated == matched {
            return false;
        }
    }
    true
}

pub fn build_enhanced_graph_data(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &GraphDataParams,
    today: Date,
) -> GraphDataResult {
    let config = load_graph_config(fs, vault);
    let include_tags = params.include_tags.unwrap_or(config.show_tags);
    let include_missing = params.include_missing.unwrap_or(false);
    let include_orphans = params.include_orphans.unwrap_or(config.show_orphans);
    let include_attachments = params
        .include_attachments
        .unwrap_or(config.show_attachments);

    let raw = index.graph(include_tags, include_missing);
    let mut raw_nodes: Vec<(String, String, String, usize)> = raw
        .nodes
        .into_iter()
        .map(|n| {
            let kind = if n.is_tag {
                "tag"
            } else if n.is_missing {
                "missing"
            } else {
                "note"
            };
            (n.id, n.title, kind.to_string(), n.degree)
        })
        .collect();
    let mut raw_edges: Vec<GraphEdge> = raw
        .edges
        .into_iter()
        .map(|e| GraphEdge {
            source: e.source,
            target: e.target,
        })
        .collect();

    // Optionally add attachment nodes connected to referencing notes
    if include_attachments {
        let mut existing_ids: HashSet<String> =
            raw_nodes.iter().map(|(id, ..)| id.clone()).collect();
        for att in index.attachments().iter() {
            let att_path = att.as_ref();
            let refs = index.backlinks(att_path);
            let deg = refs.len();
            if existing_ids.insert(att_path.to_string()) {
                raw_nodes.push((
                    att_path.to_string(),
                    paths::basename(att_path).to_string(),
                    "attachment".to_string(),
                    deg,
                ));
            }
            for bl in refs {
                raw_edges.push(GraphEdge {
                    source: bl.path.to_string(),
                    target: att_path.to_string(),
                });
            }
        }
    }

    // Apply query filter if provided
    if let Some(q) = params
        .query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        raw_nodes.retain(|(id, title, kind, _)| {
            node_matches_graph_query(id, title, kind == "tag", index, q)
        });
    }

    // Apply local graph BFS depth filtering when depth is specified along with center_page_id
    let center_id_norm = params
        .center_page_id
        .as_deref()
        .map(paths::normalize)
        .filter(|s| !s.is_empty());

    if let (Some(center), Some(depth)) = (center_id_norm.as_deref(), params.depth) {
        let max_depth = depth.clamp(1, 5);
        let allow_incoming = params.incoming.unwrap_or(true);
        let allow_outgoing = params.outgoing.unwrap_or(true);
        let allow_neighbor_links = params.neighbor_links.unwrap_or(true);

        let mut visited: HashMap<String, usize> = HashMap::new();
        let mut queue = VecDeque::new();
        visited.insert(center.to_string(), 0);
        queue.push_back((center.to_string(), 0usize));

        while let Some((curr, d)) = queue.pop_front() {
            if d >= max_depth {
                continue;
            }
            for edge in &raw_edges {
                if allow_outgoing && edge.source == curr && !visited.contains_key(&edge.target) {
                    visited.insert(edge.target.clone(), d + 1);
                    queue.push_back((edge.target.clone(), d + 1));
                }
                if allow_incoming && edge.target == curr && !visited.contains_key(&edge.source) {
                    visited.insert(edge.source.clone(), d + 1);
                    queue.push_back((edge.source.clone(), d + 1));
                }
            }
        }

        raw_nodes.retain(|(id, ..)| visited.contains_key(id));
        raw_edges.retain(|e| {
            visited.contains_key(&e.source)
                && visited.contains_key(&e.target)
                && (allow_neighbor_links || e.source == center || e.target == center)
        });
    }

    // Filter orphans if requested (note: never drop center node)
    if !include_orphans {
        let mut connected: HashSet<String> = HashSet::new();
        for e in &raw_edges {
            connected.insert(e.source.clone());
            connected.insert(e.target.clone());
        }
        raw_nodes.retain(|(id, ..)| {
            connected.contains(id) || center_id_norm.as_deref() == Some(id.as_str())
        });
    }

    let kept_ids: HashSet<String> = raw_nodes.iter().map(|(id, ..)| id.clone()).collect();
    let edges: Vec<GraphEdge> = raw_edges
        .into_iter()
        .filter(|e| kept_ids.contains(&e.source) && kept_ids.contains(&e.target))
        .collect();

    let center_id: Option<String> = center_id_norm
        .filter(|id| kept_ids.contains(id))
        .or_else(|| {
            raw_nodes
                .iter()
                .find(|(id, ..)| {
                    index
                        .note(id)
                        .is_some_and(|note| note.journal_date == Some(today))
                })
                .map(|(id, ..)| id.clone())
        })
        .or_else(|| {
            raw_nodes
                .iter()
                .max_by_key(|(_, _, _, deg)| *deg)
                .map(|(id, ..)| id.clone())
        });

    let outer_count = raw_nodes
        .iter()
        .filter(|(id, ..)| center_id.as_deref() != Some(id.as_str()))
        .count()
        .max(1);

    let mut outer_idx = 0usize;
    let mut nodes = Vec::with_capacity(raw_nodes.len());
    for (id, title, kind, degree) in raw_nodes {
        let note = index.note(&id);
        let is_journal = note.is_some_and(|n| n.journal_date.is_some());
        let is_today = note.is_some_and(|n| n.journal_date == Some(today));
        let mtime = vault.stat(&id).map(|s| s.mtime);
        let group_color = config
            .color_groups
            .iter()
            .find(|g| node_matches_graph_query(&id, &title, kind == "tag", index, &g.query))
            .map(|g| g.color.clone());

        let (x, y) = if center_id.as_deref() == Some(id.as_str()) {
            (220.0, 160.0)
        } else {
            let ring = outer_idx / 12;
            let radius = 120.0 + (ring as f64) * 72.0;
            let angle = (outer_idx as f64 / outer_count as f64) * PI * 2.0 - PI / 2.0;
            outer_idx += 1;
            (
                (220.0 + angle.cos() * radius).round(),
                (160.0 + angle.sin() * radius).round(),
            )
        };

        nodes.push(GraphNode {
            id,
            title,
            is_today: is_today.then_some(true),
            is_journal: is_journal.then_some(true),
            kind: (kind != "note").then_some(kind),
            group_color,
            mtime,
            connections: degree,
            x,
            y,
        });
    }

    GraphDataResult {
        nodes,
        edges,
        color_groups: config.color_groups.clone(),
        config: Some(config),
    }
}

// ---- Full Obsidian Search Operators -------------------------------------------------------------

#[derive(Debug, Clone)]
enum SearchTerm {
    Text(String),
    Phrase(String),
    Regex(String),
    Path(String),
    File(String),
    Tag(String),
    Line(String),
    Block(String),
    Section(String),
    Task(String),
    TaskTodo(String),
    TaskDone(String),
    Property(String, Option<String>),
}

#[derive(Debug, Clone)]
struct SearchAtom {
    negated: bool,
    term: SearchTerm,
}

fn has_obsidian_search_operators(query: &str) -> bool {
    let q = query.trim();
    if q.contains("path:")
        || q.contains("file:")
        || q.contains("tag:")
        || q.contains("line:")
        || q.contains("block:")
        || q.contains("section:")
        || q.contains("task:")
        || q.contains("task-todo:")
        || q.contains("task-done:")
        || q.contains(" OR ")
        || q.contains('"')
        || (q.contains('[') && q.contains(']'))
        || q.split_whitespace()
            .any(|t| t.starts_with('-') && t.len() > 1)
    {
        return true;
    }
    tokenize_search_query(q).iter().any(|tok| {
        let body = tok.strip_prefix('-').unwrap_or(tok);
        body.starts_with('/') && body.ends_with('/') && body.len() >= 3
    })
}

fn tokenize_search_query(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = query.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let start = i;
        let mut quote: Option<char> = None;
        let mut paren = 0usize;
        let mut bracket = 0usize;
        while i < chars.len() {
            let c = chars[i];
            if let Some(q) = quote {
                if c == '\\' && i + 1 < chars.len() {
                    i += 2;
                    continue;
                }
                if c == q {
                    quote = None;
                }
            } else if c == '"'
                || (c == '/' && (i == start || (i == start + 1 && chars[start] == '-')))
            {
                quote = Some(c);
            } else if c == '(' {
                paren += 1;
            } else if c == ')' && paren > 0 {
                paren -= 1;
            } else if c == '[' {
                bracket += 1;
            } else if c == ']' && bracket > 0 {
                bracket -= 1;
            } else if c.is_whitespace() && paren == 0 && bracket == 0 {
                break;
            }
            i += 1;
        }
        let tok: String = chars[start..i].iter().collect();
        if !tok.is_empty() {
            tokens.push(tok);
        }
    }
    tokens
}

fn is_atx_heading(line: &str) -> bool {
    let trimmed = line.trim_start();
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&hashes)
        && trimmed
            .as_bytes()
            .get(hashes)
            .is_some_and(|&b| b == b' ' || b == b'\t')
}

fn strip_wrap(s: &str) -> String {
    let t = s.trim();
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('(') && t.ends_with(')') && t.len() >= 2)
    {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

fn parse_search_branches(query: &str, force_regex: bool) -> Vec<Vec<SearchAtom>> {
    let tokens = tokenize_search_query(query);
    let mut branches: Vec<Vec<SearchAtom>> = vec![Vec::new()];
    for raw in tokens {
        if raw == "OR" {
            if !branches.last().is_none_or(Vec::is_empty) {
                branches.push(Vec::new());
            }
            continue;
        }
        let (negated, body) = match raw.strip_prefix('-') {
            Some(rest) if !rest.is_empty() => (true, rest),
            _ => (false, raw.as_str()),
        };
        let term = if let Some(v) = body.strip_prefix("path:") {
            SearchTerm::Path(strip_wrap(v))
        } else if let Some(v) = body.strip_prefix("file:") {
            SearchTerm::File(strip_wrap(v))
        } else if let Some(v) = body.strip_prefix("tag:") {
            SearchTerm::Tag(strip_wrap(v).trim_start_matches('#').to_string())
        } else if let Some(v) = body.strip_prefix("line:") {
            SearchTerm::Line(strip_wrap(v))
        } else if let Some(v) = body.strip_prefix("block:") {
            SearchTerm::Block(strip_wrap(v))
        } else if let Some(v) = body.strip_prefix("section:") {
            SearchTerm::Section(strip_wrap(v))
        } else if let Some(v) = body.strip_prefix("task-todo:") {
            SearchTerm::TaskTodo(strip_wrap(v))
        } else if let Some(v) = body.strip_prefix("task-done:") {
            SearchTerm::TaskDone(strip_wrap(v))
        } else if let Some(v) = body.strip_prefix("task:") {
            SearchTerm::Task(strip_wrap(v))
        } else if body.starts_with('[') && body.ends_with(']') && body.len() >= 3 {
            let inner = &body[1..body.len() - 1];
            if let Some((k, v)) = inner.split_once(':') {
                SearchTerm::Property(k.trim().to_string(), Some(strip_wrap(v)))
            } else {
                SearchTerm::Property(inner.trim().to_string(), None)
            }
        } else if body.starts_with('/') && body.ends_with('/') && body.len() >= 3 {
            SearchTerm::Regex(body[1..body.len() - 1].to_string())
        } else if body.starts_with('"') && body.ends_with('"') && body.len() >= 2 {
            SearchTerm::Phrase(body[1..body.len() - 1].to_string())
        } else if force_regex {
            SearchTerm::Regex(body.to_string())
        } else {
            SearchTerm::Text(body.to_string())
        };
        branches
            .last_mut()
            .expect("branch")
            .push(SearchAtom { negated, term });
    }
    branches.retain(|b| !b.is_empty());
    branches
}

fn contains_match(haystack: &str, needle: &str, case_sensitive: bool) -> bool {
    if needle.is_empty() {
        return true;
    }
    if case_sensitive {
        haystack.contains(needle)
    } else {
        fold_key(haystack).contains(&fold_key(needle))
    }
}

fn compile_search_regexes(
    branches: &[Vec<SearchAtom>],
    case_sensitive: bool,
) -> Result<HashMap<String, fancy_regex::Regex>, RpcError> {
    let mut compiled = HashMap::new();
    for atoms in branches {
        for atom in atoms {
            if let SearchTerm::Regex(pat) = &atom.term
                && !compiled.contains_key(pat)
            {
                let re = RegexBuilder::new(pat)
                    .case_insensitive(!case_sensitive)
                    .build()
                    .map_err(|err| {
                        RpcError::invalid_params(format!("Invalid regular expression: {err}"))
                    })?;
                compiled.insert(pat.clone(), re);
            }
        }
    }
    Ok(compiled)
}

fn explain_branches(branches: &[Vec<SearchAtom>], case_sensitive: bool) -> String {
    let branch_strs: Vec<String> = branches
        .iter()
        .map(|atoms| {
            atoms
                .iter()
                .map(|a| {
                    let prefix = if a.negated { "NOT " } else { "" };
                    let desc = match &a.term {
                        SearchTerm::Text(t) => format!("contains '{t}'"),
                        SearchTerm::Phrase(p) => format!("phrase \"{p}\""),
                        SearchTerm::Regex(r) => format!("matches /{r}/"),
                        SearchTerm::Path(p) => format!("path includes '{p}'"),
                        SearchTerm::File(f) => format!("file name includes '{f}'"),
                        SearchTerm::Tag(t) => format!("has tag #{t}"),
                        SearchTerm::Line(l) => format!("single line matches '{l}'"),
                        SearchTerm::Block(b) => format!("single block matches '{b}'"),
                        SearchTerm::Section(s) => format!("heading section matches '{s}'"),
                        SearchTerm::Task(t) => format!("any task matches '{t}'"),
                        SearchTerm::TaskTodo(t) => format!("open task matches '{t}'"),
                        SearchTerm::TaskDone(t) => format!("completed task matches '{t}'"),
                        SearchTerm::Property(k, Some(v)) => {
                            format!("property '{k}' contains '{v}'")
                        }
                        SearchTerm::Property(k, None) => format!("has property '{k}'"),
                    };
                    format!("{prefix}{desc}")
                })
                .collect::<Vec<_>>()
                .join(" AND ")
        })
        .collect();
    let mode = if case_sensitive {
        "case-sensitive"
    } else {
        "case-insensitive"
    };
    format!("{} ({mode})", branch_strs.join(" OR "))
}

const SEARCH_BREADCRUMB_MAX_CHARS: usize = 48;
const SEARCH_BREADCRUMB_MAX_DEPTH: usize = 2;

fn format_breadcrumb_label(raw: &str) -> String {
    let stripped = strip_inline_markup(raw);
    let single_line = stripped
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if single_line.is_empty() {
        return String::new();
    }
    if single_line.chars().count() <= SEARCH_BREADCRUMB_MAX_CHARS {
        single_line.to_owned()
    } else {
        let mut out: String = single_line
            .chars()
            .take(SEARCH_BREADCRUMB_MAX_CHARS - 1)
            .collect();
        let trimmed_len = out.trim_end().len();
        out.truncate(trimmed_len);
        out.push('…');
        out
    }
}

/// Walks up the matched block's `parent` chain (up to 2 non-empty, non-frontmatter ancestors)
/// and prepends Logseq-style `"Ancestor › Parent › {snippet}"` breadcrumbs when distinct from
/// `snippet`.
fn prepend_parent_block_breadcrumbs(note: &ParsedNote, line: usize, snippet: String) -> String {
    let snippet_trimmed = snippet.trim();
    if snippet_trimmed.is_empty() {
        return snippet;
    }
    let Some(block_idx) = note
        .blocks
        .iter()
        .rposition(|b| b.line <= line && line <= b.own_end_line)
    else {
        return snippet;
    };

    let mut ancestors: Vec<String> = Vec::with_capacity(SEARCH_BREADCRUMB_MAX_DEPTH);
    let mut current = note.blocks[block_idx].parent;
    let mut steps = 0usize;
    while let Some(parent_idx) = current {
        if ancestors.len() >= SEARCH_BREADCRUMB_MAX_DEPTH || steps >= note.blocks.len() {
            break;
        }
        steps += 1;
        let Some(parent_block) = note.blocks.get(parent_idx) else {
            break;
        };
        current = parent_block.parent;
        if parent_block.kind == BlockKind::Frontmatter {
            continue;
        }
        let label = format_breadcrumb_label(parent_block.text.as_str());
        if !label.is_empty() {
            ancestors.push(label);
        }
    }

    if ancestors.is_empty() {
        return snippet;
    }

    ancestors.reverse();
    let snippet_plain = strip_inline_markup(snippet_trimmed);
    let snippet_plain_trimmed = snippet_plain.trim();
    ancestors.retain(|label| {
        !label.is_empty()
            && !label.eq_ignore_ascii_case(snippet_trimmed)
            && !label.eq_ignore_ascii_case(snippet_plain_trimmed)
    });

    if ancestors.is_empty() {
        snippet
    } else {
        format!("{} › {}", ancestors.join(" › "), snippet_trimmed)
    }
}

fn find_folded_term_offset(folded_haystack: &str, term: &str) -> Option<usize> {
    if term.is_empty() {
        return None;
    }
    if term.chars().count() >= 3 {
        folded_haystack.find(term)
    } else {
        let mut start = 0;
        while let Some(rel) = folded_haystack[start..].find(term) {
            let pos = start + rel;
            let at_word_start = pos == 0
                || !folded_haystack[..pos]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric);
            if at_word_start {
                return Some(pos);
            }
            start = pos + term.len();
        }
        None
    }
}

fn find_folded_substring_hit(
    title: &str,
    content: &str,
    note: Option<&ParsedNote>,
    folded_terms: &[String],
) -> Option<(bool, Option<usize>, String)> {
    if folded_terms.is_empty() {
        return None;
    }
    let masked;
    let body_src = if content.contains('\u{1F510}') {
        masked = mask_encrypted_fragments(content);
        masked.as_str()
    } else {
        content
    };

    let folded_title = fold_key(title);
    let folded_body = fold_key(body_src);

    let mut title_matched = false;
    for term in folded_terms {
        let in_title = find_folded_term_offset(&folded_title, term).is_some();
        let in_note = in_title || find_folded_term_offset(&folded_body, term).is_some();
        if !in_note {
            return None;
        }
        if in_title {
            title_matched = true;
        }
    }

    let lines: Vec<&str> = body_src.lines().collect();
    let body_start = note
        .and_then(|n| {
            n.blocks
                .iter()
                .find(|b| b.kind == BlockKind::Frontmatter)
                .map(|b| b.end_line + 1)
        })
        .unwrap_or(0)
        .min(lines.len());

    let scan_range = |from: usize, to: usize| -> Option<(usize, String)> {
        let mut best_line: Option<(usize, usize, String)> = None;
        for (idx, line) in lines.iter().enumerate().take(to).skip(from) {
            let folded = fold_key_with_map(line);
            let mut count = 0usize;
            let mut earliest: Option<(usize, usize)> = None;
            for term in folded_terms {
                if let Some(pos) = find_folded_term_offset(&folded.text, term) {
                    count += 1;
                    if earliest.is_none_or(|(b, _)| pos < b) {
                        earliest = Some((pos, term.len()));
                    }
                }
            }
            if count == 0 {
                continue;
            }
            if best_line.as_ref().is_none_or(|(bc, _, _)| count > *bc) {
                let (pos, len) = earliest.expect("matched");
                let start = folded.to_original(pos);
                let end = folded.to_original(pos + len);
                let excerpt = line_excerpt(line, start, end, EXCERPT_LENGTH);
                best_line = Some((count, idx, excerpt));
                if count == folded_terms.len() {
                    break;
                }
            }
        }
        best_line.map(|(_, idx, excerpt)| (idx, excerpt))
    };

    if let Some((line_idx, excerpt)) =
        scan_range(body_start, lines.len()).or_else(|| scan_range(0, body_start))
    {
        return Some((title_matched, Some(line_idx), excerpt));
    }

    let fallback_excerpt = note
        .and_then(|n| {
            n.blocks
                .iter()
                .find(|b| b.kind != BlockKind::Frontmatter && !b.text.trim().is_empty())
                .map(|b| excerpt_start(b.text.as_str(), EXCERPT_LENGTH))
        })
        .unwrap_or_else(|| title.to_owned());
    Some((title_matched, None, fallback_excerpt))
}

pub fn run_obsidian_search(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &SearchQueryParams,
    language: UiLanguage,
) -> Result<SearchQueryResult, RpcError> {
    let trimmed = params.query.trim();
    if trimmed.is_empty() {
        return Ok(SearchQueryResult {
            query: params.query.clone(),
            total: 0,
            results: Vec::new(),
            explain: None,
            attachments_pending: None,
        });
    }

    let case_sensitive = params.case_sensitive.unwrap_or(false);
    let force_regex = params.regex.unwrap_or(false);
    let limit = params.limit.unwrap_or(50).max(1);
    let branches = parse_search_branches(trimmed, force_regex);
    let explain = Some(explain_branches(&branches, case_sensitive));

    let use_operator_engine =
        case_sensitive || force_regex || has_obsidian_search_operators(trimmed);
    let compiled_regexes = if use_operator_engine {
        compile_search_regexes(&branches, case_sensitive)?
    } else {
        HashMap::new()
    };

    let config = vault.config().clone();
    let mut results: Vec<(SearchResult, i64)> = Vec::new();

    if !use_operator_engine {
        // Fast BM25+ / prefix / fuzzy path via VaultIndex::search
        let raw_hits = index.search(trimmed, limit);
        let query_terms: Vec<String> = trimmed.split_whitespace().map(str::to_owned).collect();
        let folded_terms: Vec<String> = query_terms
            .iter()
            .map(|t| fold_key(t))
            .filter(|t| !t.is_empty())
            .collect();

        // Keep genuine non-fuzzy hits (exact, diacritic-folded, or prefix token matches).
        let mut precise_hits: Vec<SearchHit> =
            raw_hits.iter().filter(|h| h.literal > 0).cloned().collect();
        let mut seen_paths: HashSet<String> =
            precise_hits.iter().map(|h| h.path.to_string()).collect();

        // Augment with diacritic-folded substring matches (e.g. "zolc" in "zażółć") that
        // word-prefix tokenization does not expand, without admitting fuzzy-only false positives
        // (e.g. "Żółw" matching "zolc" via 1-edit Levenshtein distance).
        if !folded_terms.is_empty() && folded_terms.iter().any(|t| t.chars().count() >= 3) {
            let mut substring_hits: Vec<(bool, SearchHit)> = Vec::new();
            for path_arc in index.paths().iter() {
                let path = path_arc.as_ref();
                if seen_paths.contains(path) {
                    continue;
                }
                let Some(content) = index.content(path) else {
                    continue;
                };
                let note = index.note(path);
                let title = note
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| paths::page_title(path).to_string());
                if let Some((title_matched, line, excerpt)) =
                    find_folded_substring_hit(&title, &content, note, &folded_terms)
                {
                    seen_paths.insert(path.to_string());
                    substring_hits.push((
                        title_matched,
                        SearchHit {
                            path: path_arc.clone(),
                            title,
                            score: 0.0,
                            line,
                            excerpt,
                            literal: folded_terms.len(),
                        },
                    ));
                }
            }
            substring_hits.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| compare_names(&a.1.title, &b.1.title))
                    .then_with(|| a.1.path.as_ref().cmp(b.1.path.as_ref()))
            });
            precise_hits.extend(substring_hits.into_iter().map(|(_, h)| h));
        }

        // If any genuine literal/substring hit exists, drop fuzzy-only hits (`literal == 0`).
        // If zero genuine hits exist (e.g. genuine typo "remnot" -> "Remont domu"), keep all
        // fuzzy hits so typo-tolerant search still works.
        let hits = if !precise_hits.is_empty() {
            precise_hits
        } else {
            raw_hits
        };

        for hit in hits {
            let path = hit.path.as_ref();
            let note = index.note(path);
            let (_, folder_name, _) = folder_meta_for_path(path, &config, language);
            let is_journal = note.is_some_and(|n| n.journal_date.is_some());
            let matched_block_is_task = hit.line.is_some_and(|line| {
                note.is_some_and(|n| {
                    n.blocks
                        .iter()
                        .any(|b| b.line <= line && line <= b.own_end_line && b.task.is_some())
                })
            });
            let kind = if is_journal {
                SearchResultKind::Journal
            } else if matched_block_is_task {
                SearchResultKind::Task
            } else if hit.line.is_some() {
                SearchResultKind::Block
            } else {
                SearchResultKind::Page
            };
            let matching_blocks = note.map_or(0, |n| {
                n.blocks
                    .iter()
                    .filter(|b| {
                        let folded = fold_key(b.text.as_str());
                        folded_terms
                            .iter()
                            .any(|t| !t.is_empty() && folded.contains(t.as_str()))
                    })
                    .count()
            });
            let base_snippet = if hit.excerpt.trim().is_empty() {
                hit.title.clone()
            } else {
                hit.excerpt
            };
            let snippet = match (note, hit.line) {
                (Some(n), Some(li)) => prepend_parent_block_breadcrumbs(n, li, base_snippet),
                _ => base_snippet,
            };
            let mtime = vault.stat(path).map_or(0, |s| s.mtime);
            results.push((
                SearchResult {
                    id: format!("sr-{path}"),
                    page_id: path.to_string(),
                    page_title: hit.title,
                    folder_name,
                    kind,
                    snippet,
                    matched_terms: query_terms.clone(),
                    tags: note.map(|n| n.tags.clone()).unwrap_or_default(),
                    extra_matches: matching_blocks.saturating_sub(1),
                    line: hit.line,
                    attachment: None,
                },
                mtime,
            ));
        }
    } else {
        // Full Obsidian operator evaluator across every indexed note
        for path_arc in index.paths().iter() {
            let path = path_arc.as_ref();
            let Some(content) = index.content(path) else {
                continue;
            };
            let note = index.note(path);
            let title = note
                .map(|n| n.title.clone())
                .unwrap_or_else(|| paths::page_title(path).to_string());
            let lines_vec: Vec<&str> = content.lines().collect();
            let props = read_page_properties(&content);

            let mut matched_line: Option<usize> = None;
            let mut matched_terms: Vec<String> = Vec::new();
            let mut is_task_hit = false;
            let mut matched_lines_count = 0usize;

            let matches_any_branch = branches.iter().any(|atoms| {
                let mut branch_line = None;
                let mut branch_terms = Vec::new();
                let mut branch_task = false;
                let mut branch_hit_lines: HashSet<usize> = HashSet::new();
                let ok = atoms.iter().all(|atom| {
                    let hit = match &atom.term {
                        SearchTerm::Path(p) => contains_match(path, p, case_sensitive),
                        SearchTerm::File(f) => contains_match(&title, f, case_sensitive),
                        SearchTerm::Tag(t) => note.is_some_and(|n| {
                            let want = t.to_lowercase();
                            n.tags.iter().any(|tag| {
                                let lt = tag.to_lowercase();
                                lt == want || lt.starts_with(&format!("{want}/"))
                            })
                        }),
                        SearchTerm::Text(t) | SearchTerm::Phrase(t) => {
                            if !atom.negated {
                                branch_terms.push(t.clone());
                            }
                            let mut found_any = false;
                            for (li, l) in lines_vec.iter().enumerate() {
                                if contains_match(l, t, case_sensitive) {
                                    if !atom.negated {
                                        if branch_line.is_none() {
                                            branch_line = Some(li);
                                        }
                                        branch_hit_lines.insert(li);
                                    }
                                    found_any = true;
                                }
                            }
                            found_any || contains_match(&title, t, case_sensitive)
                        }
                        SearchTerm::Regex(pat) => {
                            let re = compiled_regexes.get(pat);
                            let mut found_any = false;
                            for (li, l) in lines_vec.iter().enumerate() {
                                if re.is_some_and(|r| r.is_match(l).unwrap_or(false)) {
                                    if !atom.negated {
                                        if branch_line.is_none() {
                                            branch_line = Some(li);
                                        }
                                        branch_hit_lines.insert(li);
                                    }
                                    found_any = true;
                                }
                            }
                            found_any
                                || re.is_some_and(|r| r.is_match(content.as_ref()).unwrap_or(false))
                        }
                        SearchTerm::Line(expr) => {
                            let parts: Vec<&str> = expr.split_whitespace().collect();
                            let mut found_any = false;
                            for (li, l) in lines_vec.iter().enumerate() {
                                if parts.iter().all(|p| contains_match(l, p, case_sensitive)) {
                                    if !atom.negated {
                                        if branch_line.is_none() {
                                            branch_line = Some(li);
                                        }
                                        branch_hit_lines.insert(li);
                                    }
                                    found_any = true;
                                }
                            }
                            if found_any && !atom.negated {
                                branch_terms.extend(parts.iter().map(|s| (*s).to_string()));
                            }
                            found_any
                        }
                        SearchTerm::Block(expr) => {
                            let parts: Vec<&str> = expr.split_whitespace().collect();
                            let mut found_any = false;
                            if let Some(n) = note {
                                for b in &n.blocks {
                                    if parts
                                        .iter()
                                        .all(|p| contains_match(&b.text, p, case_sensitive))
                                    {
                                        if !atom.negated {
                                            if branch_line.is_none() {
                                                branch_line = Some(b.line);
                                            }
                                            branch_hit_lines.insert(b.line);
                                        }
                                        found_any = true;
                                    }
                                }
                            }
                            if found_any {
                                true
                            } else {
                                // Paragraph fallback
                                content.split("\n\n").any(|para| {
                                    parts
                                        .iter()
                                        .all(|p| contains_match(para, p, case_sensitive))
                                })
                            }
                        }
                        SearchTerm::Section(expr) => {
                            let parts: Vec<&str> = expr.split_whitespace().collect();
                            let mut current_sec = String::new();
                            let mut sec_start = 0usize;
                            let mut matched_sec = false;
                            for (idx, line) in lines_vec.iter().enumerate() {
                                if is_atx_heading(line) {
                                    if !current_sec.is_empty()
                                        && parts.iter().all(|p| {
                                            contains_match(&current_sec, p, case_sensitive)
                                        })
                                    {
                                        if !atom.negated {
                                            if branch_line.is_none() {
                                                branch_line = Some(sec_start);
                                            }
                                            branch_hit_lines.insert(sec_start);
                                        }
                                        matched_sec = true;
                                    }
                                    current_sec.clear();
                                    sec_start = idx;
                                }
                                current_sec.push_str(line);
                                current_sec.push('\n');
                            }
                            if !current_sec.is_empty()
                                && parts
                                    .iter()
                                    .all(|p| contains_match(&current_sec, p, case_sensitive))
                            {
                                if !atom.negated {
                                    if branch_line.is_none() {
                                        branch_line = Some(sec_start);
                                    }
                                    branch_hit_lines.insert(sec_start);
                                }
                                matched_sec = true;
                            }
                            matched_sec
                        }
                        SearchTerm::Task(expr)
                        | SearchTerm::TaskTodo(expr)
                        | SearchTerm::TaskDone(expr) => {
                            let want_done = match &atom.term {
                                SearchTerm::Task(_) => None,
                                SearchTerm::TaskTodo(_) => Some(false),
                                SearchTerm::TaskDone(_) => Some(true),
                                _ => None,
                            };
                            let mut found_any = false;
                            if let Some(n) = note {
                                for b in &n.blocks {
                                    let Some(task) = &b.task else {
                                        continue;
                                    };
                                    let is_done = matches!(
                                        task.status,
                                        TaskStatus::Done | TaskStatus::Cancelled
                                    );
                                    if let Some(wd) = want_done
                                        && is_done != wd
                                    {
                                        continue;
                                    }
                                    if expr.is_empty()
                                        || contains_match(&b.text, expr, case_sensitive)
                                    {
                                        if !atom.negated {
                                            branch_task = true;
                                            if branch_line.is_none() {
                                                branch_line = Some(b.line);
                                            }
                                            branch_hit_lines.insert(b.line);
                                        }
                                        found_any = true;
                                    }
                                }
                            }
                            if found_any && !expr.is_empty() && !atom.negated {
                                branch_terms.push(expr.clone());
                            }
                            found_any
                        }
                        SearchTerm::Property(k, val_opt) => props.items.iter().any(|p| {
                            if !p.key.eq_ignore_ascii_case(k) {
                                return false;
                            }
                            match val_opt {
                                Some(v) => contains_match(&p.text, v, case_sensitive),
                                None => true,
                            }
                        }),
                    };
                    if atom.negated { !hit } else { hit }
                });
                if ok {
                    matched_line = branch_line;
                    matched_terms = branch_terms;
                    is_task_hit = branch_task;
                    matched_lines_count = branch_hit_lines.len();
                }
                ok
            });

            if !matches_any_branch {
                continue;
            }

            let (_, folder_name, _) = folder_meta_for_path(path, &config, language);
            let is_journal = note.is_some_and(|n| n.journal_date.is_some());
            let kind = if is_journal {
                SearchResultKind::Journal
            } else if is_task_hit {
                SearchResultKind::Task
            } else if matched_line.is_some() {
                SearchResultKind::Block
            } else {
                SearchResultKind::Page
            };
            let base_snippet = matched_line
                .and_then(|li| lines_vec.get(li).copied())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&title)
                .chars()
                .take(180)
                .collect::<String>();
            let snippet = match (note, matched_line) {
                (Some(n), Some(li)) => prepend_parent_block_breadcrumbs(n, li, base_snippet),
                _ => base_snippet,
            };
            let mtime = vault.stat(path).map_or(0, |s| s.mtime);
            results.push((
                SearchResult {
                    id: format!("sr-{path}"),
                    page_id: path.to_string(),
                    page_title: title,
                    folder_name,
                    kind,
                    snippet,
                    matched_terms,
                    tags: note.map(|n| n.tags.clone()).unwrap_or_default(),
                    extra_matches: matched_lines_count.saturating_sub(1),
                    line: matched_line,
                    attachment: None,
                },
                mtime,
            ));
        }
    }

    // Apply requested sort order (Polish natural collation for nameAsc/nameDesc)
    match params.sort.as_deref() {
        Some("nameAsc") => {
            results.sort_by(|a, b| compare_names(&a.0.page_title, &b.0.page_title));
        }
        Some("nameDesc") => {
            results.sort_by(|a, b| compare_names(&b.0.page_title, &a.0.page_title));
        }
        Some("modifiedDesc") => results.sort_by_key(|a| std::cmp::Reverse(a.1)),
        Some("modifiedAsc") => results.sort_by_key(|a| a.1),
        _ => {}
    }

    let total = results.len();
    results.truncate(limit);
    Ok(SearchQueryResult {
        query: params.query.clone(),
        total,
        results: results.into_iter().map(|(r, _)| r).collect(),
        explain,
        attachments_pending: None,
    })
}

/// The most notes looked at when an `in:` filter lets only pages or only journals through (the
/// filter is applied to the notes found, so the search itself must not stop at the limit).
const FILTERED_NOTES_LIMIT: usize = 10_000;

/// `search.query`: the notes ([`run_obsidian_search`]) and the attachments' text
/// ([`AttachmentTextSearch`]), narrowed by the query's `in:` filters
/// (`brulion_attachments::parse_search_filters`: `in:pdf`, `in:attachments`, `in:notes`,
/// `w:dziennik`, … — the filter words are taken out of what is searched).
///
/// Without a filter the notes are searched exactly as before and the attachments found are
/// listed after them. Attachments are found by words alone (any case, with or without
/// diacritics): a query with operators, a regular expression or the case-sensitive option is
/// about notes and finds no attachment.
///
/// `attachments` is the open notebook's index, made by `open_attachments` when the first query
/// needs it; each query reads files not indexed yet for
/// [`crate::attachment_search::SEARCH_INDEX_BUDGET_MS`] and reports the rest as
/// `attachments_pending`.
pub fn run_notebook_search(
    vault: &mut Vault,
    index: &VaultIndex,
    attachments: &mut Option<AttachmentTextSearch>,
    open_attachments: impl FnOnce(&Vault) -> AttachmentTextSearch,
    params: &SearchQueryParams,
    language: UiLanguage,
) -> Result<SearchQueryResult, RpcError> {
    let filters = parse_search_filters(&params.query);
    let limit = params.limit.unwrap_or(50).max(1);
    let note_scopes = filters.scopes & NOTE_SCOPES;

    let mut result = if !filters.filtered {
        run_obsidian_search(vault, index, params, language)?
    } else if note_scopes == 0 {
        SearchQueryResult {
            query: params.query.clone(),
            total: 0,
            results: Vec::new(),
            explain: None,
            attachments_pending: None,
        }
    } else {
        let only_one_kind = note_scopes != NOTE_SCOPES;
        let note_params = SearchQueryParams {
            query: filters.text.clone(),
            limit: if only_one_kind {
                Some(FILTERED_NOTES_LIMIT)
            } else {
                params.limit
            },
            ..params.clone()
        };
        let mut found = run_obsidian_search(vault, index, &note_params, language)?;
        found.query = params.query.clone();
        if only_one_kind {
            let journals = note_scopes & SCOPE_JOURNALS != 0;
            found
                .results
                .retain(|r| (r.kind == SearchResultKind::Journal) == journals);
            found.total = found.results.len();
            found.results.truncate(limit);
        }
        found
    };

    let text = filters.text.trim();
    let attachment_scopes = filters.scopes & ATTACHMENT_SCOPES;
    let words_only = !params.case_sensitive.unwrap_or(false)
        && !params.regex.unwrap_or(false)
        && !has_obsidian_search_operators(text);
    if attachment_scopes == 0 || !words_only || text.is_empty() {
        return Ok(result);
    }

    let search = attachments.get_or_insert_with(|| open_attachments(vault));
    search.sync(vault);
    let pending = search.step(SEARCH_INDEX_BUDGET_MS);
    let mut hits = search.search(text, limit, attachment_scopes);
    // As among the notes: a file that only resembles the words (a typo's distance away) is
    // listed when nothing has them.
    if !result.results.is_empty() || hits.iter().any(|hit| hit.literal > 0) {
        hits.retain(|hit| hit.literal > 0);
    }
    let config = vault.config().clone();
    let matched_terms: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
    let notes = result.results.len();
    for hit in hits {
        let (_, folder_name, _) = folder_meta_for_path(&hit.path, &config, language);
        result
            .results
            .push(attachment_result(hit, folder_name, matched_terms.clone()));
    }
    let found = result.results.len() - notes;
    result.total += found;
    result.attachments_pending = (pending > 0).then_some(pending);
    if found == 0 {
        return Ok(result);
    }

    // The notes came sorted; with the attachments among them the order is made again.
    let mut mtime_of =
        |r: &SearchResult| std::cmp::Reverse(vault.stat(&r.page_id).map_or(0, |s| s.mtime));
    match params.sort.as_deref() {
        Some("nameAsc") => result
            .results
            .sort_by(|a, b| compare_names(&a.page_title, &b.page_title)),
        Some("nameDesc") => result
            .results
            .sort_by(|a, b| compare_names(&b.page_title, &a.page_title)),
        Some("modifiedDesc") => result.results.sort_by_cached_key(&mut mtime_of),
        Some("modifiedAsc") => {
            result
                .results
                .sort_by_cached_key(|r| std::cmp::Reverse(mtime_of(r)));
        }
        _ => {}
    }
    Ok(result)
}

// ---- Format Converter (`format.convert`) --------------------------------------------------------

/// Runs `transform` only on Markdown prose segments, leaving YAML frontmatter (`--- ... ---`),
/// fenced code blocks (```` ``` ```` / `~~~`), and inline code spans (`` `+ ``) untouched.
fn transform_markdown_prose_segments(
    content: &str,
    mut transform: impl FnMut(&str) -> (String, usize),
) -> (String, usize) {
    let lines: Vec<String> = content.split('\n').map(str::to_owned).collect();
    let skip_lines = compute_protected_markdown_lines(&lines);
    let mut out = String::with_capacity(content.len());
    let mut total_changes = 0usize;

    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if skip_lines[idx] {
            out.push_str(line);
            continue;
        }
        // Split each prose line around inline backtick code spans (preserving multi-backtick spans).
        let bytes = line.as_bytes();
        let n = bytes.len();
        let mut cursor = 0usize;
        let mut seg_start = 0usize;
        while cursor < n {
            if bytes[cursor] == b'`' {
                let tick_start = cursor;
                let ticks = bytes[cursor..].iter().take_while(|&&b| b == b'`').count();
                cursor += ticks;
                let mut close_end = None;
                while cursor < n {
                    if bytes[cursor] == b'`' {
                        let run = bytes[cursor..].iter().take_while(|&&b| b == b'`').count();
                        cursor += run;
                        if run == ticks {
                            close_end = Some(cursor);
                            break;
                        }
                    } else {
                        cursor += 1;
                    }
                }
                if let Some(end) = close_end {
                    if tick_start > seg_start {
                        let (rep, c) = transform(&line[seg_start..tick_start]);
                        out.push_str(&rep);
                        total_changes += c;
                    }
                    out.push_str(&line[tick_start..end]);
                    seg_start = end;
                    cursor = end;
                    continue;
                }
                cursor = tick_start + ticks;
                continue;
            }
            cursor += line[cursor..].chars().next().map_or(1, char::len_utf8);
        }
        if seg_start < n {
            let (rep, c) = transform(&line[seg_start..]);
            out.push_str(&rep);
            total_changes += c;
        }
    }

    (out, total_changes)
}

fn convert_markdown_links_to_wikilinks(content: &str) -> (String, usize) {
    let re = RegexBuilder::new(r"(?<!\!)\[([^\]\n]+)\]\(([^)\n]+?\.md(?:#[^)\n]+)?)\)")
        .build()
        .expect("valid regex");
    transform_markdown_prose_segments(content, |segment| {
        let mut changes = 0usize;
        let out = re
            .replace_all(segment, |caps: &fancy_regex::Captures<'_, str>| {
                let label = caps.get(1).map_or("", |m| m.as_str()).trim();
                let raw_target = caps.get(2).map_or("", |m| m.as_str()).trim();
                if raw_target.starts_with("http://") || raw_target.starts_with("https://") {
                    return caps.get(0).map_or("", |m| m.as_str()).to_string();
                }
                let decoded = raw_target.replace("%20", " ");
                let (page_part, anchor_opt) = match decoded.split_once('#') {
                    Some((p, a)) => (p, Some(a)),
                    None => (decoded.as_str(), None),
                };
                let stem = page_part.strip_suffix(".md").unwrap_or(page_part);
                let wiki_target = match anchor_opt {
                    Some(anc) if !anc.is_empty() => format!("{stem}#{anc}"),
                    _ => stem.to_string(),
                };
                changes += 1;
                let default_matches = label.eq_ignore_ascii_case(&wiki_target)
                    || label == wiki_target
                    || (anchor_opt.is_none() && label.eq_ignore_ascii_case(paths::basename(stem)));
                if default_matches {
                    format!("[[{wiki_target}]]")
                } else {
                    format!("[[{wiki_target}|{label}]]")
                }
            })
            .into_owned();
        (out, changes)
    })
}

fn convert_wikilinks_to_markdown(content: &str) -> (String, usize) {
    let re = RegexBuilder::new(r"(?<!\!)\[\[([^\]\n]+)\]\]")
        .build()
        .expect("valid regex");
    transform_markdown_prose_segments(content, |segment| {
        let mut changes = 0usize;
        let out = re
            .replace_all(segment, |caps: &fancy_regex::Captures<'_, str>| {
                let inner = caps.get(1).map_or("", |m| m.as_str());
                let (target, alias) = match inner.split_once('|') {
                    Some((t, a)) => (t.trim(), a.trim()),
                    None => (inner.trim(), inner.trim()),
                };
                if target.is_empty() {
                    return caps.get(0).map_or("", |m| m.as_str()).to_string();
                }
                changes += 1;
                let (page_part, anchor_opt) = match target.split_once('#') {
                    Some((p, a)) => (p.trim(), Some(a.trim())),
                    None => (target, None),
                };
                let encoded_anchor = anchor_opt
                    .filter(|a| !a.is_empty())
                    .map(|a| a.replace(' ', "%20"));
                if page_part.is_empty() {
                    if let Some(anc) = encoded_anchor {
                        return format!("[{alias}](#{anc})");
                    }
                    return caps.get(0).map_or("", |m| m.as_str()).to_string();
                }
                let encoded_page = page_part.replace(' ', "%20");
                match encoded_anchor {
                    Some(anc) => format!("[{alias}]({encoded_page}.md#{anc})"),
                    None => format!("[{alias}]({encoded_page}.md)"),
                }
            })
            .into_owned();
        (out, changes)
    })
}

fn normalize_legacy_yaml_keys(content: &str) -> (String, usize) {
    let mut out = content.to_string();
    let mut changes = 0usize;
    for (old_k, new_k) in [
        ("tag", "tags"),
        ("alias", "aliases"),
        ("cssclass", "cssclasses"),
    ] {
        let props = read_page_properties(&out);
        if props.find(PropertySource::Yaml, new_k).is_some() {
            continue;
        }
        let Some(existing) = props.find(PropertySource::Yaml, old_k) else {
            continue;
        };
        let items: Vec<String> = existing
            .text
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let removed = remove_page_property(&out, PropertySource::Yaml, old_k);
        if removed.status != PropertyEditStatus::Changed {
            continue;
        }
        let kind = fixed_property_type(new_k).unwrap_or(PropertyType::List);
        let added = set_page_property(
            &removed.content,
            PropertySource::Yaml,
            new_k,
            &MdValue::StringList(items),
            kind,
        );
        if added.status == PropertyEditStatus::Changed {
            out = added.content;
            changes += 1;
        }
    }
    (out, changes)
}

pub fn convert_vault_format(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &FormatConvertParams,
) -> Result<FormatConvertResult, RpcError> {
    let paths_list: Vec<String> = index.paths().iter().map(|p| p.to_string()).collect();
    let mut modified_pages = 0usize;
    let mut total_changes = 0usize;
    let mut sample_paths = Vec::new();

    for path in paths_list {
        // A note that cannot be read or is not UTF-8 is passed by (see `note_for_edit`), also in
        // a dry run, so that its plan is what a real run writes.
        let Some(orig) = note_for_edit(vault, &path) else {
            continue;
        };
        let mut current = orig.clone();
        let mut file_changes = 0usize;

        if params.normalize_yaml_properties {
            let (next, c) = normalize_legacy_yaml_keys(&current);
            current = next;
            file_changes += c;
        }
        if params.links_to_wikilinks {
            let (next, c) = convert_markdown_links_to_wikilinks(&current);
            current = next;
            file_changes += c;
        } else if params.wikilinks_to_markdown {
            let (next, c) = convert_wikilinks_to_markdown(&current);
            current = next;
            file_changes += c;
        }

        if file_changes > 0 && current != orig {
            modified_pages += 1;
            total_changes += file_changes;
            if sample_paths.len() < 12 {
                sample_paths.push(path.clone());
            }
            if !params.dry_run && !vault.write_text(&path, &current, ChangeSource::User) {
                return Err(RpcError::io(vault.error_string().to_string()));
            }
        }
    }

    if !params.dry_run && modified_pages > 0 {
        sync_vault_events(vault, index);
    }

    Ok(FormatConvertResult {
        modified_pages,
        changes: total_changes,
        dry_run: params.dry_run,
        sample_paths,
    })
}

// ---- VaultFs-compatible ZIP Backup Restore (`backups.restore` & `backups.restoreFromFile`) ------

struct RestoreBytesOptions<'a> {
    label: &'a str,
    dry_run: bool,
    allow_foreign_vault: bool,
    safety_backup_name: Option<String>,
}

fn execute_restore_bytes(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    bytes: &[u8],
    opts_in: RestoreBytesOptions<'_>,
) -> Result<BackupsRestoreResult, RpcError> {
    let RestoreBytesOptions {
        label,
        dry_run,
        allow_foreign_vault,
        safety_backup_name,
    } = opts_in;
    let tail_start = bytes.len().saturating_sub(65_558);
    let manifest = manifest_of_tail(&bytes[tail_start..]);
    if !manifest.valid {
        return Err(RpcError::invalid_params(
            "Archive does not contain a valid Brulion backup manifest",
        ));
    }

    let foreign_vault = !manifest.notebook_id.is_empty()
        && !vault.id().is_empty()
        && manifest.notebook_id != vault.id();
    if foreign_vault && !dry_run && !allow_foreign_vault {
        return Err(RpcError::invalid_params(
            "Backup archive belongs to a different notebook; confirm allowForeignVault to restore",
        ));
    }

    let opts = ZipReadOptions {
        expand_nested: false,
        ..ZipReadOptions::default()
    };
    let mut warnings: Vec<String> = Vec::new();
    let entries = read_zip(bytes, &mut warnings, &opts);
    if entries.is_empty() && !warnings.is_empty() {
        return Err(RpcError::io(format!(
            "Backup archive is damaged: {}",
            warnings.join("; ")
        )));
    }

    let mut valid_entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut restored_paths: HashSet<String> = HashSet::new();
    for entry in entries {
        if entry.path.ends_with('/') {
            continue;
        }
        let norm = paths::normalize(&entry.path);
        if norm.is_empty() || check_entry_path(&norm) != EntryPath::Ok {
            continue;
        }
        restored_paths.insert(norm.clone());
        valid_entries.push((norm, entry.data));
    }

    if valid_entries.is_empty() {
        return Err(RpcError::invalid_params(
            "Backup archive contains no restorable files",
        ));
    }

    let current_files: Vec<String> = vault.files().into_iter().map(|f| f.path).collect();
    let current_set: HashSet<&str> = current_files.iter().map(String::as_str).collect();
    let added_files = valid_entries
        .iter()
        .filter(|(p, _)| !current_set.contains(p.as_str()))
        .count();
    let overwritten_files = valid_entries.len().saturating_sub(added_files);
    let to_trash: Vec<String> = if manifest.complete {
        current_files
            .into_iter()
            .filter(|p| !restored_paths.contains(p))
            .collect()
    } else {
        Vec::new()
    };

    if dry_run {
        return Ok(BackupsRestoreResult {
            ok: true,
            dry_run: true,
            restored_files: valid_entries.len(),
            trashed_files: to_trash.len(),
            added_files,
            overwritten_files,
            foreign_vault,
            safety_backup_name: None,
            message: format!(
                "Verified backup '{label}': {} files to restore ({added_files} new, {overwritten_files} overwritten), {} files to move to trash",
                valid_entries.len(),
                to_trash.len()
            ),
        });
    }

    let mut restored_count = 0usize;
    for (rel_path, data) in valid_entries {
        if rel_path == ".brulion/config.json" {
            let abs_cfg = join_abs(vault.root_path(), &rel_path);
            if write_fs_bytes(fs, &abs_cfg, &data) {
                restored_count += 1;
            }
        } else if let Ok(text) = std::str::from_utf8(&data) {
            if vault.write_text(&rel_path, text, ChangeSource::Import) {
                restored_count += 1;
            }
        } else {
            let abs_f = join_abs(vault.root_path(), &rel_path);
            if write_fs_bytes(fs, &abs_f, &data) {
                restored_count += 1;
            }
        }
    }

    let mut trashed_count = 0usize;
    for extra in to_trash {
        if delete_path(vault, &extra, ChangeSource::Import)
            .problem
            .is_ok()
        {
            trashed_count += 1;
        }
    }

    sync_vault_events(vault, index);
    Ok(BackupsRestoreResult {
        ok: true,
        dry_run: false,
        restored_files: restored_count,
        trashed_files: trashed_count,
        added_files,
        overwritten_files,
        foreign_vault,
        safety_backup_name,
        message: format!(
            "Restored {restored_count} files from '{label}' ({trashed_count} moved to trash)"
        ),
    })
}

pub fn restore_vault_backup(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    backups_folder: &str,
    params: &BackupsRestoreParams,
) -> Result<BackupsRestoreResult, RpcError> {
    let name = params.backup_name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(RpcError::invalid_params("Invalid backup archive name"));
    }
    let abs = join_abs(backups_folder, name);
    let bytes = read_fs_bytes(fs, &abs, MAX_RESTORE_ARCHIVE_BYTES)
        .ok_or_else(|| RpcError::not_found(format!("Backup archive not found: {name}")))?;

    execute_restore_bytes(
        fs,
        vault,
        index,
        &bytes,
        RestoreBytesOptions {
            label: name,
            dry_run: params.dry_run.unwrap_or(false),
            allow_foreign_vault: true,
            safety_backup_name: None,
        },
    )
}

pub fn restore_vault_backup_from_file(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &BackupsRestoreFromFileParams,
    safety_backup_name: Option<String>,
) -> Result<BackupsRestoreResult, RpcError> {
    let raw_path = params.file_path.trim();
    if raw_path.is_empty() {
        return Err(RpcError::invalid_params("filePath cannot be empty"));
    }
    if !raw_path.to_ascii_lowercase().ends_with(".zip") {
        return Err(RpcError::invalid_params(
            "Backup file must be a .zip archive",
        ));
    }
    let bytes = read_fs_bytes(fs, raw_path, MAX_RESTORE_ARCHIVE_BYTES)
        .ok_or_else(|| RpcError::not_found(format!("Backup file not found: {raw_path}")))?;
    let label = raw_path
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(raw_path);

    execute_restore_bytes(
        fs,
        vault,
        index,
        &bytes,
        RestoreBytesOptions {
            label,
            dry_run: params.dry_run.unwrap_or(false),
            allow_foreign_vault: params.allow_foreign_vault.unwrap_or(false),
            safety_backup_name,
        },
    )
}
